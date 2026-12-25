"""Real Chromium React component test; Tauri runtime/OS deliberately mocked."""
import mimetypes
import os
from pathlib import Path
from playwright.sync_api import sync_playwright, expect

dist = Path(__file__).with_name("dist")
scenario = r"""
(() => {
  const f = window.fixture = {callbacks:new Map(), seq:0, calls:[], listeners:new Map(), delay:null, stale:null, closed:false};
  f.result = {sequence:1,result:{status:"matched",matches:[{id:"alpha",name:"工程试验台"}]}};
  f.push = (sequence, result) => {
    f.result = {sequence, result};
    f.listeners.forEach((cb,id) => f.callbacks.get(cb)?.({event:"pandian-location-ready",id,payload:null}));
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(_event,id){f.listeners.delete(id)}};
  window.__TAURI_INTERNALS__ = {
    transformCallback(cb){const id=++f.seq;f.callbacks.set(id,cb);return id},
    async invoke(cmd,args){
      f.calls.push([cmd,args]);
      if(cmd==="plugin:event|listen"){const id=++f.seq;f.listeners.set(id,args.handler);return id}
      if(cmd==="plugin:event|unlisten"){f.listeners.delete(args.eventId);return null}
      if(cmd==="navigation_status"){
        if(f.delay){
          const ms=f.delay;f.delay=null;
          const old=structuredClone(f.result);
          await new Promise(ok=>f.stale=ok);
          return old;
        }
        return structuredClone(f.result);
      }
      if(cmd==="rpc"){
        const r=args.request;
        const result=r.method==="system.health"?{quick_check:"ok",native:true,global_revision:1}:
          r.method==="assets.get"?{id:r.params.asset_id,display_name:r.params.asset_id==="alpha"?"工程试验台":"课程资料"}:null;
        if(result===null)throw Error("unexpected "+r.method);
        return {jsonrpc:"2.0",id:r.id,result};
      }
      throw Error("unexpected "+cmd);
    }
  };
})();
"""

with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"), args=[])
    page = browser.new_page(viewport={"width":1280,"height":810})
    def bundle(route):
        rel=route.request.url.removeprefix("https://pandian-ui.invalid/").split("?",1)[0]
        dst=dist/(rel or "index.html")
        if ".." in Path(rel).parts or not dst.is_file():
            return route.abort()
        route.fulfill(status=200,content_type=mimetypes.guess_type(dst)[0] or "application/octet-stream",body=dst.read_bytes())
    page.route("**/*",lambda route: bundle(route) if route.request.url.startswith("https://pandian-ui.invalid/") else route.abort())
    page.add_init_script(scenario)
    page.goto("https://pandian-ui.invalid/")
    banner = page.locator("section.location")
    expect(banner).to_contain_text("已定位到登记条目")
    expect(page.locator("aside").filter(has_text="条目详情")).to_contain_text("工程试验台")
    page.evaluate("""fixture.push(2,{status:'ambiguous',matches:[{id:'alpha',name:'工程试验台'},{id:'beta',name:'课程资料'}]})""")
    expect(banner).to_contain_text("对应多个登记条目")
    banner.get_by_role("button",name="查看 课程资料").click()
    expect(page.locator("aside").filter(has_text="条目详情")).to_contain_text("课程资料")
    # Capture a delayed old response, then let a newer wake finish first.
    page.evaluate("""fixture.delay=1;fixture.push(3,{status:'ambiguous',matches:[{id:'old',name:'不应覆盖的新旧顺序'}]})""")
    page.wait_for_function("typeof fixture.stale==='function'")
    page.evaluate("""fixture.push(4,{status:'not_registered',matches:[]})""")
    expect(banner).to_contain_text("没有登记在当前台账")
    page.evaluate("fixture.stale()")
    expect(banner).not_to_contain_text("不应覆盖")
    banner.get_by_role("button",name="关闭此提示").click()
    expect(banner).to_have_count(0)
    page.evaluate("""fixture.push(5,{status:'matched',matches:[{id:'alpha',name:'工程试验台'}]})""")
    expect(banner).to_contain_text("已定位到登记条目")
    expect(page.locator("aside").filter(has_text="条目详情")).to_contain_text("工程试验台")
    page.evaluate("""fixture.push(6,{status:'not_registered',matches:[],hint:'spelling_unverified'})""")
    expect(banner).to_contain_text("可能只是大小写拼写不同")
    expect(banner).to_contain_text("请使用原登记路径或按名称搜索")
    expect(banner.get_by_role("button",name="查看",exact=False)).to_have_count(0)
    actual=page.evaluate("fixture.calls.filter(x=>x[0]==='rpc').map(x=>[x[1].request.method,x[1].request.params])")
    assert [x[0] for x in actual if x[0] != "system.health"] == ["assets.get"]*3, actual
    assert [x[1]["asset_id"] for x in actual if x[0]=="assets.get"]==["alpha","beta","alpha"],actual
    if target:=os.environ.get("PANDIAN_LOCATE_SCREENSHOT"):
        page.screenshot(path=target)
    page.close()
    browser.close()
print("PASS: Chromium React + mocked in-process Tauri bridge (startup hit, ambiguous select, no match, dismiss, re-wake, stale response protection); not Windows native.")

"""Actual built UI in Chromium and production CLI. No candidate execution."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("test",Path(__file__).parents[1]/"qa/check-v91-cache-references.py");at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v91-ui-") as tmp:
 n,paths,rids,sids,links,ds=at.fixture(exe,Path(tmp),layout);before=at.rows(n);rev=n.rev();calls=[];remote=[];errors=[]
 def handle(_s,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",at.j(p))
  elif m=="views.list":v=n.invoke("views","list")
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m.startswith("discovery."):v=n.invoke("discovery","query",at.j({"method":m,"params":p}))
  else:raise AssertionError("Unexpected "+m)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  chrome=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=chrome.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle);page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/");page.get_by_role("button",name="发现",exact=True).click()
  panel=page.locator('details[aria-label="标准缓存引用线索"]');expect(panel).to_be_visible();panel.locator("summary").first.click()
  query=panel.get_by_role("button",name="核对勾选范围的缓存引用");expect(query).to_be_disabled()
  for k in ("a","b","cache"):panel.get_by_label("核对 "+str(paths[k]).replace("\\","/"),exact=True).check()
  query.click();expect(panel).to_contain_text("声明引用 2 条，独立物理缓存 1 个");expect(panel).to_contain_text("不完整或未知证据 1 项")
  panel.get_by_label("核对 "+str(paths["c"]).replace("\\","/"),exact=True).check();query.click()
  expect(panel).to_contain_text("声明引用 3 条，独立物理缓存 2 个")
  expect(panel).to_contain_text("只展示线索，不自动新增资产");expect(panel.get_by_role("button",name="选择已登记两端并人工确认")).to_have_count(0)
  panel.get_by_text("查看声明及物理身份依据",exact=True).first.click();expect(panel).to_contain_text("SHA1 路径索引");expect(panel).to_contain_text("安装完成空标记")
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert n.rev()==rev and at.rows(n)==before and not remote and not errors,(remote,errors)
  assert calls.count("discovery.cache_refs")==2 and not any(m in calls for m in ("discovery.scan","discovery.prepare","discovery.run","assets.adjust_relation"))
  print(at.j({"layout":layout,"actual_browser":True,"actual_cli":True,"explicit_checkboxes":True,"initial_no_query":True,"two_ref_one_physical":True,"three_ref_two_physical":True,"unknown_label":True,"evidence_explain":True,"unregistered_read_only":True,"zero_writes":True,"zero_remote_requests":True}));chrome.close()

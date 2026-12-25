"""Real Chromium and actual CLI/SQLite, two real cloud mount volume IDs.
Only hypothetical advice, no cleanup token or file mutation."""
import asyncio,os,tempfile,contextlib,json,mimetypes,importlib.util
from pathlib import Path
from playwright.async_api import async_playwright,expect
spec=importlib.util.spec_from_file_location("q",Path(__file__).parents[1]/"qa/check-v106-advice.py");q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)
pt=q.pt;sp=q.sp;exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
async def main(base,other_root):
 n,d,aid,did,path,one,copy=sp.fixture(exe,base,layout,full=False)
 oa,od,op,ov,other,of,osid,orid=q.add_project(n,other_root,layout,"work",60)
 source=n.sql("select volume_id from deployments where id=?",(did,))[0][0];assert source!=ov
 t=pt.analyze(n,did,path,"payload-a");req=pt.req(n,t,["payload-a.data"]);mark=pt.apply(n,req,pt.preview(n,req));assert mark["changed_path_rows"]==2
 calls=[];remote=[];errors=[]
 async def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append((method,p))
  if method=="system.health":a=("health",)
  elif method=="assets.search":a=("search","--json-filter",q.j(p))
  elif method=="assets.get":a=("asset","show",p["asset_id"])
  elif method=="assets.size_status":a=("size","status",p["asset_id"])
  elif method=="views.list":a=("views","list")
  elif method in ("scope.view","scope.plan"):a=("scope",method.split(".")[1])
  elif method=="roots.list":a=("root","list")
  elif method=="discovery.pending_segments":a=("discovery","pending-segments")
  elif method=="space.analyze":a=("space","analyze",q.j(p))
  elif method=="space.run":a=("space","run",p["task_id"])
  elif method in ("tasks.get","tasks.cancel"):a=("tasks",method.split(".")[1],p["task_id"])
  elif method=="space.cleanup_volumes":a=("cleanup","volumes")
  elif method=="space.cleanup_advice":a=("cleanup","advice",q.j(p))
  else:
   assert method in ("assets.locations","assets.tag_view","assets.location_tree","assets.browse_locations","assets.registered_browse"),method
   a=("discovery","query",q.j({"method":method,"params":p}))
  v=await asyncio.to_thread(n.invoke,*a)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 async with async_playwright() as api:
  browser=await api.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
  page=await browser.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  async def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return await r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return await r.abort()
   await r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  await page.route("**/*",route);await page.expose_binding("nativeCall",handle)
  await page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  await page.goto("https://pandian-ui.invalid/")
  lib=page.get_by_role("region",name="项目库");card=lib.get_by_role("complementary",name="项目详情")
  await expect(lib).to_contain_text("已登记 2 个主项",timeout=20000)
  name=n.sql("select display_name from assets where id=?",(aid,))[0][0]
  await lib.locator(".pl-list .pl-row").filter(has_text=name).click()
  await expect(card.locator(".pl-space-preview")).to_be_attached();await card.locator(".pl-space-preview").evaluate("(el)=>el.closest('details').open=true")
  await card.get_by_role("button",name="打开空间统计预览",exact=True).click();dlg=card.get_by_role("dialog",name="空间统计预览")
  await expect(dlg).to_contain_text("个人成果保护",timeout=15000)
  protect=dlg.get_by_role("region",name="个人成果保护")
  await protect.get_by_role("checkbox",name="payload-a.data").check()
  await protect.get_by_text("所选文件的清理影响（只读，不执行）",exact=True).click()
  advice=protect.get_by_role("region",name="只读清理建议")
  button=advice.get_by_role("button",name="核对所选文件的净收益（1）",exact=True);await expect(button).to_be_enabled(timeout=10000)
  before=q.all_tables(n);rev=n.rev()
  await button.click();out=advice.locator('[aria-label="净收益与保护原因"]')
  await expect(out).to_contain_text("目标卷净收益：0 B（仅结构条件）")
  await expect(out).to_contain_text("历史个人成果保护键：不可清理")
  assert q.all_tables(n)==before and n.rev()==rev
  await advice.get_by_label("目标卷",exact=True).select_option(ov);await button.click()
  await expect(out).to_contain_text("目标卷关联逻辑大小（不是净收益）：0 B")
  await expect(out).to_contain_text("其他卷关联大小（不计入目标）：20 B")
  await advice.get_by_label("假设处理方式").select_option("quarantine")
  await advice.get_by_label("假设隔离目标卷").select_option(ov);await button.click()
  await expect(out).to_contain_text("目标卷净收益：未知")
  await expect(out).to_contain_text("当前可执行项目：0")
  assert q.all_tables(n)==before and n.rev()==rev and one.exists() and of.exists()
  await page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert not errors and not remote and len([m for m,p in calls if m=="space.cleanup_advice"])==3
  print(json.dumps({"layout":layout,"actual_distinct_mounts":[source,ov],"same_volume_zero":True,"other_volume_separated":True,"cross_into_target_unknown":True,"output_protected":True,"no_db_changes":True,"no_file_changes":True,"no_execution_controls":True}),flush=True)
  await browser.close()
with tempfile.TemporaryDirectory(prefix="pd-v106-ui-") as base,tempfile.TemporaryDirectory(prefix="pd-v106-other-ui-",dir="/dev/shm") as other:asyncio.run(main(Path(base),Path(other)))

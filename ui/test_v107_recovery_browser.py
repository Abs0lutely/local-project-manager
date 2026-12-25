"""Actual Chromium via production CLI and original R19 SQLite, no extracted
files written or executed by the product."""
import asyncio,os,tempfile,json,mimetypes,importlib.util
from pathlib import Path
from playwright.async_api import async_playwright,expect
spec=importlib.util.spec_from_file_location("q",Path(__file__).parents[1]/"qa/check-v107-recovery-source.py");q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en");root=Path(os.environ["PANDIAN_REPLAY"])
async def main(base):
 n,r,rid,sid,did,aid,path,resources,z,other,rar,project,chosen=q.setup(exe,root,base,layout)
 calls=[];remote=[];errors=[]
 async def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];method=req["method"];p=req["params"];calls.append((method,p))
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
  elif method in ("space.recovery_sources","space.recovery_verify"):a=("space",method.split(".")[1].replace("_","-"),q.j(p))
  else:
   assert method in ("assets.locations","assets.tag_view","assets.location_tree","assets.browse_locations","assets.registered_browse"),method
   a=("discovery","query",q.j({"method":method,"params":p}))
  v=await asyncio.to_thread(q.invoke,n,*a)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 async with async_playwright() as api:
  browser=await api.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=await browser.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  async def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return await r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return await r.abort()
   await r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  await page.route("**/*",route);await page.expose_binding("nativeCall",handle)
  await page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  await page.goto("https://pandian-ui.invalid/")
  lib=page.get_by_role("region",name="项目库");card=lib.get_by_role("complementary",name="项目详情");await expect(lib).to_contain_text("已登记 1 个主项",timeout=20000)
  name=n.query("select display_name from assets where id=?",(aid,))[0][0];await lib.locator(".pl-list .pl-row").filter(has_text=name).click()
  await expect(card.locator(".pl-space-preview")).to_be_attached();await card.locator(".pl-space-preview").evaluate("(el)=>el.closest('details').open=true")
  await card.get_by_role("button",name="打开空间统计预览",exact=True).click();dlg=card.get_by_role("dialog",name="空间统计预览")
  await expect(dlg).to_contain_text("个人成果保护",timeout=15000);protect=dlg.get_by_role("region",name="个人成果保护")
  await protect.get_by_role("checkbox",name=chosen,exact=True).check()
  ui=protect.get_by_role("region",name="本地恢复来源核对");await ui.get_by_role("button",name="查询所选文件的已登记归档来源").click()
  await expect(ui).to_contain_text("尚未核对当前字节",timeout=10000);await ui.get_by_label("归档来源",exact=True).select_option(resources[z])
  before=q.all_tables(n);original=[(p.read_bytes(),p.stat().st_ino,p.stat().st_mtime_ns) for p in [r/z,r/project/chosen]]
  button=ui.get_by_role("button",name="明确核对归档和选定文件（只读取字节计算哈希）",exact=True)
  await expect(button).to_be_enabled();assert not any(m=="space.recovery_verify" for m,p in calls)
  page.once("dialog",lambda d:d.dismiss());await button.click();assert not any(m=="space.recovery_verify" for m,p in calls)
  page.once("dialog",lambda d:d.accept());await button.click();result=ui.locator('[aria-label="恢复来源核对结果"]')
  await expect(result).to_contain_text("已核对本地归档成员与目标字节完全一致",timeout=15000);await expect(result).to_contain_text("同卷不同物理对象");await expect(result).to_contain_text("仍不能清理任一对象")
  assert q.all_tables(n)==before and [(p.read_bytes(),p.stat().st_ino,p.stat().st_mtime_ns) for p in [r/z,r/project/chosen]]==original
  assert len([m for m,p in calls if m=="space.recovery_verify"])==1 and not errors and not remote
  await page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  await protect.get_by_role("checkbox",name=chosen,exact=True).uncheck();await expect(result).not_to_be_visible();await expect(button).to_be_disabled()
  print(q.j({"layout":layout,"actual_formal_source":True,"real_explicit_confirm_and_cancel":True,"exact_match_result":True,"not_backup_restore_or_cleanup":True,"no_db_or_file_changes":True,"old_result_cleared_on_deselect":True,"actual_verify_rpc_once":True}),flush=True)
  await browser.close()
with tempfile.TemporaryDirectory(prefix="pd-v107-ui-") as base:asyncio.run(main(Path(base)))

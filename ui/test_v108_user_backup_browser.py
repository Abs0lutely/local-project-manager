"""Actual Chromium with formal CLI/SQLite. Native picker result is an
explicit synthetic directory bridge, not real Windows picker execution."""
import asyncio,os,tempfile,json,mimetypes,importlib.util
from pathlib import Path
from playwright.async_api import async_playwright,expect
spec=importlib.util.spec_from_file_location("q",Path(__file__).parents[1]/"qa/check-v108-user-backup.py");q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)
exe=Path(os.environ["PANDIAN_LPM"]);layout=os.environ.get("PANDIAN_AT_LAYOUT","en");dist=Path(__file__).with_name("dist")
async def main(base):
 n,d,aid,did,path,one,dst,args=q.setup(exe,base,layout);source=one.read_bytes();original=(source,one.stat().st_ino,one.stat().st_mtime_ns);before=q.snap(n);calls=[];errors=[];remote=[]
 async def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd=="choose_backup_parent":calls.append((cmd,{}));return {"path":dst.as_posix(),"canceled":False}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];method=req["method"];p=req["params"];calls.append((method,{k:v for k,v in p.items() if k!="confirm_token"}))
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
  elif method in ("space.user_backup_preview","space.user_backup_apply","space.user_backup_discard","space.user_backup_recover"):a=("space",method.split(".")[1].replace("_","-"),q.j(p))
  elif method=="space.user_backup_run":a=("space","user-backup-run",p["task_id"])
  elif method=="space.user_backup_active":a=("space","user-backup-active")
  else:
   assert method in ("assets.locations","assets.tag_view","assets.location_tree","assets.browse_locations","assets.registered_browse"),method
   a=("discovery","query",q.j({"method":method,"params":p}))
  v=await asyncio.to_thread(n.invoke,*a);return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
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
  name=n.sql("select display_name from assets where id=?",(aid,))[0][0];await lib.locator(".pl-list .pl-row").filter(has_text=name).click()
  await expect(card.locator(".pl-space-preview")).to_be_attached();await card.locator(".pl-space-preview").evaluate("(el)=>el.closest('details').open=true")
  await card.get_by_role("button",name="打开空间统计预览",exact=True).click();dlg=card.get_by_role("dialog",name="空间统计预览")
  await expect(dlg).to_contain_text("个人成果保护",timeout=15000);protect=dlg.get_by_role("region",name="个人成果保护")
  await protect.get_by_role("checkbox",name="independent.data",exact=True).check()
  ui=protect.get_by_role("region",name="个人成果真实文件备份");pick=ui.get_by_role("button",name="选择已有独立备份目录");await expect(pick).to_be_disabled()
  await protect.get_by_role("checkbox",name="independent.data",exact=True).uncheck();await protect.get_by_role("checkbox",name="payload-a.data",exact=True).check()
  await expect(pick).to_be_enabled();await pick.click();await expect(ui).to_contain_text(dst.as_posix())
  await ui.get_by_label("新备份文件名").fill("verified.data");target=dst/"verified.data";button=ui.get_by_role("button",name="核对本次文件备份前提")
  page.once("dialog",lambda d:d.dismiss());await button.click();assert not any(m=="space.user_backup_preview" for m,p in calls)
  page.once("dialog",lambda d:d.accept());await button.click();pre=ui.locator('[aria-label="文件备份确认预览"]');await expect(pre).to_contain_text("同卷",timeout=15000);assert not target.exists()
  await pre.get_by_role("button",name="取消本次备份预览").click();await expect(pre).not_to_be_visible();assert not target.exists()
  page.once("dialog",lambda d:d.accept());await button.click();await expect(pre).to_contain_text("BLAKE3",timeout=15000);await pre.get_by_role("button",name="确认创建新备份文件").click()
  result=ui.locator('[aria-label="成果备份任务结果"]');await expect(result).to_contain_text("本次已实际写入并读回核验成功",timeout=20000)
  await expect(result).to_contain_text("不是整个项目备份、异物理盘容灾或清理授权");assert target.read_bytes()==source and target.stat().st_ino!=one.stat().st_ino
  assert (one.read_bytes(),one.stat().st_ino,one.stat().st_mtime_ns)==original and q.snap(n)==before
  assert len([m for m,p in calls if m=="space.user_backup_apply"])==1 and len([m for m,p in calls if m=="space.user_backup_run"])==1 and not remote and not errors
  await page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  print(q.j({"layout":layout,"explicit_native_picker_bridge":True,"unprotected_disabled":True,"preview_cancel_zero_target":True,"real_apply_and_run":True,"readback_and_original_intact":True,"no_cleanup":True,"business_tables_unchanged":True,"actual_browser":True}),flush=True)
  await browser.close()
root=Path(os.environ["PANDIAN_TEST_ROOT"]);root.mkdir(exist_ok=True);base=Path(tempfile.mkdtemp(prefix="v108-ui-"+layout+"-",dir=root));asyncio.run(main(base))

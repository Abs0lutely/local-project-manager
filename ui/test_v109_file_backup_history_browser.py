"""Actual Chromium with formal CLI/SQLite. Native picker result is an
explicit synthetic directory bridge, not real Windows picker execution."""
import asyncio,os,tempfile,json,mimetypes,importlib.util
from pathlib import Path
from playwright.async_api import async_playwright,expect
spec=importlib.util.spec_from_file_location("q",Path(__file__).parents[1]/"qa/check-v109-file-backup-history.py");q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)
exe=Path(os.environ["PANDIAN_LPM"]);layout=os.environ.get("PANDIAN_AT_LAYOUT","en");dist=Path(__file__).with_name("dist")
async def main(base):
 n,one,target,_args,item,manifest=q.complete(exe,base,layout);source=one.read_bytes();original=one.rename(one.with_name("retained-original.data"));before=q.all_tables(n);calls=[];errors=[];remote=[]
 async def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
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
  elif method=="backup.project_files_list":a=("backup","list-project-files",q.j(p))
  elif method=="backup.project_file_verify":a=("backup","verify-project-file",p["backup_id"],"--receipt",p["receipt_digest"],"--confirm-read")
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
  await page.get_by_role("button",name="备份与恢复",exact=True).click()
  ui=page.get_by_role("region",name="正式成果文件备份历史")
  load=ui.get_by_role("button",name="查看正式成果备份记录")
  await expect(load).to_be_enabled(timeout=20000);await load.click()
  await expect(ui).to_contain_text("历史写入核验成功；当前未核验")
  await expect(ui).to_contain_text(target.as_posix())
  assert not any(m=="backup.project_file_verify" for m,p in calls)
  button=ui.get_by_role("button",name="重新核验此文件副本")
  page.once("dialog",lambda d:d.dismiss());await button.click()
  assert not any(m=="backup.project_file_verify" for m,p in calls)
  page.once("dialog",lambda d:d.accept());await button.click()
  await expect(ui).to_contain_text("当前副本内容校验一致",timeout=20000)
  await expect(ui).to_contain_text(manifest["target"]["proof"]["blake3"])
  assert len([m for m,p in calls if m=="backup.project_file_verify"])==1 and q.all_tables(n)==before and original.read_bytes()==source
  await page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  target.write_bytes(b"changed synthetic backup")
  page.once("dialog",lambda d:d.accept());await button.click()
  await expect(ui).to_contain_text("当前副本与历史身份或内容不符",timeout=20000)
  await expect(ui).not_to_contain_text("当前副本内容校验一致")
  await load.click();await expect(ui).to_contain_text("当前未核验")
  await expect(ui).not_to_contain_text("当前副本与历史身份或内容不符")
  assert q.all_tables(n)==before and original.read_bytes()==source and not remote and not errors
  print(q.j({"layout":layout,"formal_project_files_list":True,"load_no_content_read":True,"cancel_no_content_read":True,"explicit_reverify_target_only_original_absent":True,"actual_changed_target_invalid":True,"refresh_never_reuses_old_current_status":True,"all_database_rows_unchanged":True,"actual_browser":True}),flush=True)
  await browser.close()
root=Path(os.environ["PANDIAN_TEST_ROOT"]);root.mkdir(exist_ok=True);base=Path(tempfile.mkdtemp(prefix="v109-ui-"+layout+"-",dir=root));asyncio.run(main(base))

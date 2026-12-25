"""Actual Chromium UI and real concurrent production CLI/SQLite.
No mocked data or worker; async IPC bridge only."""
import asyncio,importlib.util,json,mimetypes,os,tempfile,time
from pathlib import Path
from playwright.async_api import async_playwright,expect
spec=importlib.util.spec_from_file_location("at",Path(__file__).parents[1]/"qa/check-v104-space.py");at=importlib.util.module_from_spec(spec);spec.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
async def main(base):
 n,d,aid,did,path,one,copy=at.fixture(exe,base,layout);before=at.snapshot(n);rev=n.rev()
 calls=[];remote=[];errors=[];run_started=asyncio.Event();run_finished=asyncio.Event();cancel_answer=asyncio.Event();run_results=[];cancel_results=[];run_time=[]
 async def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append((method,p,time.monotonic()))
  if method=="system.health":a=("health",)
  elif method=="assets.search":a=("search","--json-filter",at.j(p))
  elif method=="assets.get":a=("asset","show",p["asset_id"])
  elif method=="assets.size_status":a=("size","status",p["asset_id"])
  elif method=="views.list":a=("views","list")
  elif method in ("scope.view","scope.plan"):a=("scope",method.split(".")[1])
  elif method=="roots.list":a=("root","list")
  elif method=="discovery.pending_segments":a=("discovery","pending-segments")
  elif method=="assets.locations":a=("discovery","query",at.j({"method":method,"params":p}))
  elif method=="space.analyze":a=("space","analyze",at.j(p))
  elif method=="space.active":a=("space","active")
  elif method=="space.recover":a=("space","recover",at.j(p))
  elif method in ("tasks.get","tasks.cancel"):a=("tasks",method.split(".")[1],p["task_id"])
  elif method=="space.run":
   child=at.worker(n,p["task_id"]);run_time.append(time.monotonic());run_started.set()
   v=await asyncio.to_thread(at.collect,child);run_results.append(v);run_finished.set()
   return {"jsonrpc":"2.0","id":req["id"],"result":v}
  else:
   assert method in ("assets.tag_view","assets.location_tree","assets.browse_locations","assets.registered_browse"),method
   a=("discovery","query",at.j({"method":method,"params":p}))
  v=await asyncio.to_thread(n.invoke,*a)
  if method=="tasks.cancel":
   assert v["ok"],v;cancel_results.append(v["data"]);cancel_answer.set()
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
  await expect(lib).to_contain_text("已登记 1 个主项",timeout=20000)
  await lib.locator(".pl-list .pl-row").first.click()
  await expect(card.locator(".pl-space-preview")).to_be_attached(timeout=10000)
  await card.locator(".pl-space-preview").evaluate("(el) => el.closest('details').open=true")
  button=card.get_by_role("button",name="打开空间统计预览",exact=True);await expect(button).to_be_enabled()
  opened=time.monotonic();await button.evaluate("(el)=>el.click()");await asyncio.wait_for(run_started.wait(),10)
  await asyncio.sleep(max(0,.1-(time.monotonic()-opened)))
  await page.get_by_role("button",name="关闭空间统计预览",exact=True).evaluate("(el)=>el.click()")
  await asyncio.wait_for(cancel_answer.wait(),10);await asyncio.wait_for(run_finished.wait(),15)
  first=run_results[-1];cancel=cancel_results[-1];when=next(t for method,p,t in calls if method=="tasks.cancel")
  assert first["status"]=="canceled" and first["result"] is None and 0<=first["entries_enumerated"]-cancel["cancel_checkpoint"]<=64,(first,cancel)
  assert first["entries_enumerated"]>0
  await expect(button).to_be_enabled();assert not await page.get_by_role("dialog",name="空间统计预览").is_visible()
  assert at.snapshot(n)==before and n.rev()==rev
  print(json.dumps({"layout":layout,"actual_ui_close_ms_since_worker":round((when-run_time[-1])*1000,2),"actual_ui_close_ms_since_open":round((when-opened)*1000,2),"checkpoint":cancel["cancel_checkpoint"],"terminal_entries":first["entries_enumerated"],"additional":first["entries_enumerated"]-cancel["cancel_checkpoint"],"cancel_rpc_actual":"tasks.cancel","result_null":True}),flush=True)
  run_started.clear();run_finished.clear();await button.click();await asyncio.wait_for(run_started.wait(),10);await asyncio.wait_for(run_finished.wait(),35)
  dialog=page.get_by_role("dialog",name="空间统计预览");await expect(dialog).to_contain_text("其可释放贡献 0 B",timeout=10000);await expect(dialog).to_contain_text("未知：尚未核验用户成果保护")
  second=run_results[-1];assert second["status"]=="completed" and second["result"]["external_link_physical_files"]==1 and second["result"]["reclaimable_bytes"] is None
  await page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert at.snapshot(n)==before and n.rev()==rev and not errors and not remote,(errors,remote)
  print(json.dumps({"layout":layout,"complete_entries":second["entries_enumerated"],"external":second["result"]["external_link_examples"][0],"actual_ui_result":True,"no_remote_or_page_errors":True,"tables_unchanged":True}),flush=True)
  # A controlled self-created CLI worker dies. The actual UI must surface
  # pending state, ask explicitly, and call the real recovery route.
  orphan=at.prep(n,did,path);child=at.worker(n,orphan);deadline=time.monotonic()+10
  while time.monotonic()<deadline:
   q=await asyncio.to_thread(n.call,"tasks","get",orphan)
   if q["status"]=="running" and q["entries_enumerated"]>0:break
   await asyncio.sleep(.003)
  else:raise AssertionError("no actual worker active")
  child.kill();await asyncio.to_thread(child.wait,10)
  assert n.call("tasks","cancel",orphan)["status"]=="canceling"
  await card.get_by_role("button",name="检查未结束的空间任务",exact=True).click()
  fix=card.get_by_role("button",name="尝试标记失联（不终止进程）",exact=True);await expect(fix).to_be_visible()
  page.once("dialog",lambda q:q.accept());await fix.click()
  await expect(card).to_contain_text("已标记失联、结果未知；未核实进程终态",timeout=10000)
  repaired=n.call("tasks","get",orphan);assert repaired["status"]=="failed" and repaired["recovery"]["process_termination_verified"] is False and repaired["result"] is None
  assert any(method=="space.recover" and pp["task_id"]==orphan for method,pp,_ in calls)
  assert at.snapshot(n)==before and n.rev()==rev
  shot=Path(os.environ["PANDIAN_SCREENSHOT"]);await page.screenshot(path=shot.with_name(shot.stem+"-recovery"+shot.suffix),full_page=True)
  print(json.dumps({"layout":layout,"actual_own_worker_abnormal_exit":child.returncode,"real_recovery_rpc_from_ui":True,"recovery_outcome_unknown":True,"business_tables_unchanged":True}),flush=True)
  await browser.close()
with tempfile.TemporaryDirectory(prefix="pd-v104-spc-ui-") as b:asyncio.run(main(Path(b)))

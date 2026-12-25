"""Real Chromium and real CLI/SQLite async transport. No mocked ledger data."""
import asyncio,sys,os,time,json,mimetypes,tempfile,importlib.util
from pathlib import Path
from playwright.async_api import async_playwright,expect
spec=importlib.util.spec_from_file_location("pt",Path(__file__).parents[1]/"qa/check-v105-protection.py");pt=importlib.util.module_from_spec(spec);spec.loader.exec_module(pt)
sp=pt.sp
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
async def main(base):
 n,d,aid,did,path,one,copy=sp.fixture(exe,base,layout,full=False)
 before=pt.stable_tables(n);rev=n.rev();calls=[];remote=[];errors=[]
 async def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append((method,p))
  if method=="system.health":a=("health",)
  elif method=="assets.search":a=("search","--json-filter",sp.j(p))
  elif method=="assets.get":a=("asset","show",p["asset_id"])
  elif method=="assets.size_status":a=("size","status",p["asset_id"])
  elif method=="views.list":a=("views","list")
  elif method in ("scope.view","scope.plan"):a=("scope",method.split(".")[1])
  elif method=="roots.list":a=("root","list")
  elif method=="discovery.pending_segments":a=("discovery","pending-segments")
  elif method in ("space.analyze","space.protection_preview","space.protection_apply","space.protection_undo","space.protection_history","space.recover"):
   a=("space",method.split(".")[1].replace("_","-"),sp.j(p))
  elif method=="space.active":a=("space","active")
  elif method in ("tasks.get","tasks.cancel"):a=("tasks",method.split(".")[1],p["task_id"])
  elif method=="space.run":a=("space","run",p["task_id"])
  else:
   assert method in ("assets.locations","assets.tag_view","assets.location_tree","assets.browse_locations","assets.registered_browse"),method
   a=("discovery","query",sp.j({"method":method,"params":p}))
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
  await expect(lib).to_contain_text("已登记 1 个主项",timeout=20000);await lib.locator(".pl-list .pl-row").first.click()
  await expect(card.locator(".pl-space-preview")).to_be_attached();await card.locator(".pl-space-preview").evaluate("(el)=>el.closest('details').open=true")
  await card.get_by_role("button",name="打开空间统计预览",exact=True).click()
  dlg=card.get_by_role("dialog",name="空间统计预览");await expect(dlg).to_contain_text("个人成果保护",timeout=15000)
  await dlg.get_by_label("筛选相对文件路径").fill("payload-a");await dlg.get_by_role("button",name="重新核验并筛选文件",exact=True).click()
  protect=dlg.get_by_role("region",name="个人成果保护")
  await expect(protect).to_contain_text("当前筛选 1 个路径",timeout=15000)
  await protect.get_by_role("checkbox",name="payload-a.data").check()
  await protect.get_by_role("button",name="预览保护所选文件（1）",exact=True).click()
  preview=protect.get_by_role("article",name="保护确认预览")
  # article aria label may not be exposed as role name by Chromium; locator fallback.
  preview=protect.locator('[aria-label="保护确认预览"]')
  await expect(preview).to_contain_text("变更 2 条路径台账记录",timeout=12000)
  await expect(preview).to_contain_text("payload-b.data");await expect(preview).to_contain_text("范围之外仍有硬链接")
  assert pt.files(n)==[] and n.rev()==rev
  await preview.get_by_role("button",name="取消保护预览").click();assert pt.files(n)==[]
  await protect.get_by_role("button",name="预览保护所选文件（1）",exact=True).click()
  await expect(preview).to_contain_text("变更 2 条路径台账记录",timeout=12000)
  await preview.get_by_role("button",name="确认标记为个人成果",exact=True).click()
  await expect(protect).to_contain_text("已处理个人成果保护：2 条台账记录",timeout=15000)
  rows=pt.files(n);assert len(rows)==2 and n.rev()==rev+1 and pt.stable_tables(n)==before
  await page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  # Close then reopen via history: persistent batch real route, not ephemeral React state.
  await dlg.get_by_role("button",name="关闭空间统计预览",exact=True).click()
  await card.get_by_role("button",name="查看个人成果保护历史",exact=True).click()
  attempt=card.get_by_role("button",name="尝试撤回此批保护",exact=True);await expect(attempt).to_be_enabled()
  page.once("dialog",lambda d:d.accept());await attempt.click()
  await expect(card).to_contain_text("已撤回本批台账保护",timeout=15000)
  assert pt.files(n)==[] and pt.stable_tables(n)==before and n.rev()==rev+2
  assert one.exists() and copy.exists() and one.stat().st_nlink==3
  assert len([1 for m,p in calls if m=="space.protection_apply"])==1 and len([1 for m,p in calls if m=="space.protection_undo"])==1 and not errors and not remote,(calls,errors,remote)
  print(json.dumps({"layout":layout,"actual_page_filter":True,"cancel_preview_zero":True,"two_aliases_confirmation":True,"actual_rows":2,"history_after_close":True,"real_undo":True,"files_retained":True,"no_page_errors_or_network":True}),flush=True)
  await browser.close()
with tempfile.TemporaryDirectory(prefix="pd-v105-protect-ui-") as temp:asyncio.run(main(Path(temp)))

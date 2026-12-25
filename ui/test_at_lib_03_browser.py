"""Actual Chromium + production V83 CLI/SQLite, IPC transport only mocked.
Actual repack recognition/registry and sparse measurements; only original
Given runtime history and existing multi-deployment grouping are fixture data."""
import importlib.util,json,mimetypes,os,sqlite3,contextlib,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("lib03",Path(__file__).parents[1]/"qa/check-at-lib-03.py")
at=importlib.util.module_from_spec(spec);spec.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
replay=Path(os.environ["PANDIAN_REPLAY"])
with tempfile.TemporaryDirectory(prefix="pd-v83-atlib03-ui-") as tmp:
 base=Path(tmp);n,ids,dirs,names,bypath=at.seed(exe,base,layout,replay)
 before_usage=n.sql("select id,last_verified_run_at from deployments order by id")
 # All other samples have actual measurements, leave original 25GB+NULL for
 # the UI to explicitly measure. Given exact boundary independently tested CLI.
 for k in names:
  if k not in ("null-big","mixed-b","unmeasured-big"):at.measure(n,ids[k])
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update deployments set last_verified_run_at=datetime('now','-179 days') where id=?",(bypath[names["equal-time"]][1],));c.execute("update catalog_meta set global_revision=global_revision+1");c.commit()
 before_usage=n.sql("select id,last_verified_run_at from deployments order by id")
 calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append((method,p))
  if method=="system.health":v=n.invoke("health")
  elif method=="assets.search":v=n.invoke("search","--json-filter",at.j(p))
  elif method=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif method=="assets.size_status":v=n.invoke("size","status",p["asset_id"])
  elif method=="assets.measure_size":v=n.invoke("size","measure",at.j(p))
  elif method=="views.list":v=n.invoke("views","list")
  elif method=="views.save":v=n.invoke("views","save",at.j(p))
  elif method=="scope.view":v=n.invoke("scope","view")
  elif method=="scope.plan":v=n.invoke("scope","plan")
  elif method=="roots.list":v=n.invoke("root","list")
  elif method=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  else:raise AssertionError("unexpected method "+method)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
  page=browser.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/")
  lib=page.get_by_role("region",name="项目库");card=lib.get_by_role("complementary",name="项目详情")
  expect(lib).to_contain_text("已登记 13 个主项",timeout=20000)
  # Explicit GUI measurement, cancellation first proves zero write/scan.
  lib.locator(".pl-list .pl-row").filter(has_text=names["null-big"]).click()
  expect(card.get_by_role("heading",name=names["null-big"],exact=True)).to_be_visible()
  card.get_by_text("已登记部署的体积核验",exact=True).click()
  measure=card.get_by_role("button",name="核验此项目的体积",exact=True)
  expect(measure).to_be_enabled(timeout=15000)
  old=n.rev();page.once("dialog",lambda d:d.dismiss());measure.click()
  assert n.rev()==old and not any(m=="assets.measure_size" for m,_ in calls)
  page.once("dialog",lambda d:d.accept());measure.click()
  expect(card.get_by_role("region",name="已登记部署体积")).to_contain_text("25 GB",timeout=25000)
  assert n.call("size","status",ids["null-big"])["logical_bytes"]==25*at.GB
  # Real saved view creation and execution through actual core. Group items are
  # separate from .pl-list main rows and never masquerade as matching idle.
  lib.get_by_text("动态集合：按大小和成功使用时间筛选",exact=True).click()
  filt=lib.get_by_role("region",name="动态集合筛选")
  filt.get_by_label("逻辑体积大于（GB）").fill("10")
  filt.get_by_label("闲置超过（天）").fill("180")
  filt.get_by_label("动态集合名称").fill("Original AT-LIB-03")
  save=filt.get_by_role("button",name="保存新动态集合",exact=True);expect(save).to_be_enabled(timeout=15000);save.click()
  def exact_results():
   expect(lib).to_contain_text("匹配 2 个主项",timeout=20000)
   expect(lib.locator(".pl-list > li")).to_have_count(2)
   assert names["old-big"] in lib.locator(".pl-list").inner_text() and names["copies-big"] in lib.locator(".pl-list").inner_text()
   unknown=lib.get_by_role("region",name="使用时间未知")
   expect(unknown).to_contain_text("使用时间未知（4）")
   expect(unknown).to_contain_text(names["null-big"]);expect(unknown).to_contain_text("25 GB")
   assert names["null-big"] not in lib.locator(".pl-list").inner_text()
   size_unknown=lib.get_by_role("region",name="大小未知")
   expect(size_unknown).to_contain_text("大小未知（3）")
   for k in ("partial-big","offline-big","unmeasured-big"):expect(size_unknown).to_contain_text(names[k])
  exact_results()
  saved=n.call("views","list")["items"];assert len(saved)==1
  assert saved[0]["filter"]=={"min_size_bytes":10000000001,"idle_days":180}
  page.reload();lib=page.get_by_role("region",name="项目库");expect(lib).to_contain_text("已登记 13 个主项",timeout=20000)
  lib.get_by_text("动态集合：按大小和成功使用时间筛选",exact=True).click();filt=lib.get_by_role("region",name="动态集合筛选")
  select=filt.get_by_label("已保存动态集合");expect(select.locator("option")).to_have_count(2)
  select.select_option(saved[0]["id"]);filt.get_by_role("button",name="打开已保存集合").click();exact_results()
  assert n.sql("select id,last_verified_run_at from deployments order by id")==before_usage
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert not remote and not errors,(remote,errors)
  print(at.j({"layout":layout,"actual_chromium_cli_sqlite":True,"actual_gui_metadata_measurement_cancel_and_confirm":True,"25GB_null_excluded_and_visible_unknown":True,"saved_combination_reopen":True,"main_results_exactly_two":True,"unknown_size_group_three":True,"unknown_usage_group_four":True,"usage_timestamps_unchanged":True,"zero_external_requests":True}))
  browser.close()

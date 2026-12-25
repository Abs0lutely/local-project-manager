"""Actual Chromium + real measured single-file sizes in native SQLite."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("size",Path(__file__).parents[1]/"qa/check-v86-size-fixture.py");at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v86-size-ui-") as tmp:
 n,paths,ids,rid=at.fixture(exe,Path(tmp),layout)
 for k,i in ids.items():
  if k not in ("unknown","tiny-ntfs"):at.measure(n,i)
 calls=[];remote=[];errors=[]
 def handle(_s,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",at.m.j(p))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m=="assets.size_status":v=n.invoke("size","status",p["asset_id"])
  elif m=="assets.measure_size":v=n.invoke("size","measure",at.m.j(p))
  elif m=="views.list":v=n.invoke("views","list")
  elif m=="views.save":v=n.invoke("views","save",at.m.j(p))
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  else:raise AssertionError("unexpected "+m)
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
  page.goto("https://pandian-ui.invalid/");lib=page.get_by_role("region",name="项目库");expect(lib).to_contain_text("已登记 7 个主项",timeout=20000)
  detail=lib.get_by_role("complementary",name="项目详情")
  def item(k):
   lib.locator(".pl-list .pl-row").filter(has_text=paths[k].name).click()
   expect(detail.get_by_role("heading",name=paths[k].name,exact=True)).to_be_visible()
   detail.get_by_text("已登记部署的体积核验",exact=True).click()
   return detail.get_by_role("region",name="已登记部署体积")
  wanted={"zero":"0 B","one":"1 B","last-b":"1,023 B","kib":"1 KiB","mib":"1 MiB"}
  for k,val in wanted.items():
   receipt=item(k);expect(receipt.locator("strong")).to_have_text(val);expect(receipt.locator("strong")).to_have_attribute("title",f"{at.SIZES[k]:,} 字节（逻辑大小）")
  receipt=item("tiny-ntfs");expect(receipt.locator("strong")).to_have_text("未知")
  measure=receipt.get_by_role("button",name="核验此项目的体积")
  expect(measure).to_be_enabled(timeout=10000);rev=n.rev();page.once("dialog",lambda d:d.dismiss());measure.click();assert n.rev()==rev and "assets.measure_size" not in calls
  page.once("dialog",lambda d:d.accept());measure.click();expect(measure).not_to_be_visible(timeout=12000)
  # A confirmed measurement refreshes the selected asset detail, collapsing its disclosure.
  detail.get_by_text("已登记部署的体积核验",exact=True).click();expect(receipt.locator("strong")).to_have_text("32.702 KiB",timeout=12000)
  expect(receipt.locator("strong")).to_have_attribute("title","33,487 字节（逻辑大小）")
  assert n.call("size","status",ids["tiny-ntfs"])["logical_bytes"]==33487
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  receipt=item("unknown");expect(receipt.locator("strong")).to_have_text("未知")
  lib.get_by_text("动态集合：按大小和成功使用时间筛选",exact=True).click();f=lib.get_by_role("region",name="动态集合筛选")
  f.get_by_label("逻辑体积大于（GB）").fill("0");f.get_by_label("闲置超过（天）").fill("");f.get_by_label("动态集合名称").fill("V86 positive size")
  save=f.get_by_role("button",name="保存新动态集合",exact=True);expect(save).to_be_enabled();save.click()
  expect(lib).to_contain_text("匹配 5 个主项");expect(lib.locator(".pl-list .pl-row").filter(has_text=paths["tiny-ntfs"].name)).to_contain_text("32.702 KiB")
  unknown=lib.get_by_role("region",name="大小未知");expect(unknown).to_contain_text(paths["unknown"].name);expect(unknown).to_contain_text("未知")
  assert paths["zero"].name not in lib.locator(".pl-list").inner_text()
  assert n.call("views","list")["items"][0]["filter"]=={"min_size_bytes":1}
  assert not errors and not remote,(errors,remote);print(at.m.j({"layout":layout,"actual_browser_units_B_KiB_MiB":True,"actual_0_only":True,"actual_33487B_32_702KiB":True,"unknown_separate":True,"decimal_threshold_exact":True,"cancel_no_measure":True,"zero_external_requests":True}));chrome.close()

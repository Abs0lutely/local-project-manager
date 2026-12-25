"""Actual built UI in Chromium talking to actual production CLI on inert
portable engineering fixtures; never runs launcher or Java libraries."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("test",Path(__file__).parents[1]/"qa/check-v121-config-probe.py");at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v92-ui-") as tmp:
 n,root,paths,rid,sid,items,oracle,secret=at.setup(exe,Path(tmp),layout);before=at.snapshot(n);calls=[];remote=[];errors=[]
 def handle(_s,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",at.a.j(p))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m=="views.list":v=n.invoke("views","list")
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m.startswith("discovery."):v=n.invoke("discovery","query",at.a.j({"method":m,"params":p}))
  elif m.startswith("java_runtime."):v=n.invoke("java-runtime",m.split(".")[1].replace("_","-"),at.a.j(p))
  elif m=="review.undo_batch":v=n.invoke("review","undo",at.a.j(p))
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
  region=page.locator('details[aria-label="随附Java运行时线索"]');
  if region.get_attribute("open") is None:region.locator("summary").first.click()
  query=region.get_by_role("button",name="核对随附 Java 运行时")
  expect(query).to_be_disabled();region.get_by_label("随附Java核对范围",exact=True).select_option(rid);query.click()
  expect(region).to_contain_text("标准结构线索 18 条")
  assert calls.count("java_runtime.config_probe")==0
  card=region.locator("article").filter(has_text=str(paths["same_root"]["root"]).replace("\\","/")+" → ");expect(card).to_have_count(1)
  button=card.get_by_role("button",name="仅核对该配置运行时声明",exact=False);expect(button).to_have_count(1);button.click()
  expect(card.get_by_role("status")).to_contain_text("明确引用同一镜像内的运行时")
  expect(card.get_by_role("status")).to_contain_text("仅静态声明")
  assert calls.count("java_runtime.config_probe")==1 and at.snapshot(n)==before
  card2=region.locator("article").filter(has_text=str(paths["external"]["root"]).replace("\\","/")+" → ");card2.get_by_role("button",name="仅核对该配置运行时声明",exact=False).click()
  expect(card2.get_by_role("status")).to_contain_text("未解析或访问目标")
  assert at.snapshot(n)==before and calls.count("java_runtime.config_probe")==2 and not remote and not errors
  assert at.SENTINEL not in page.content() and "unknown-runtime.txt" not in page.content()
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  print(at.a.j({"layout":layout,"real_chromium_production_ui":True,"actual_cli_sqlite":True,"native_ipc_simulated":True,"no_probe_before_user_click":True,"positive_and_external_unknown":True,"no_raw_or_outside_path":True,"no_catalog_changes":True,"zero_external_requests":True}));chrome.close()

"""Chromium actual shipped UI and production CLI/SQLite; transport mocked only."""
import importlib.util,json,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("at",Path(__file__).parents[1]/"qa/check-at-dis-05.py");at=importlib.util.module_from_spec(spec);spec.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v84-ui-") as tmp:
 n,rid,marker,sentinel=at.seed(exe,Path(tmp),layout)
 before=at.snapshot(n);calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append(method)
  if method=="rules.import_preview":v=at.request(n,"import-preview",p)[0]
  elif method=="rules.import_pack":v=at.request(n,"import-pack",p)[0]
  elif method=="rules.personal_list":v=n.invoke("rules","personal-list")
  elif method=="rules.list":v=n.invoke("rules","list")
  elif method=="system.health":v=n.invoke("health")
  elif method=="assets.search":v=n.invoke("search","--json-filter",at.j(p))
  elif method=="scope.view":v=n.invoke("scope","view")
  elif method=="scope.plan":v=n.invoke("scope","plan")
  elif method=="roots.list":v=n.invoke("root","list")
  elif method=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif method.startswith("discovery."):v=n.invoke("discovery","query",at.j({"method":method,"params":p}))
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
  page.get_by_role("button",name="识别规则",exact=True).click()
  region=page.get_by_role("region",name="规则包管理")
  field=region.get_by_label("规则包内容（也可直接粘贴）")
  bad=at.bad_cases()
  for k in ("condition_depth_15","unknown_raw_backtracking_regex","relative_traversal"):
   field.fill(bad[k]);region.get_by_role("button",name="安全预检").click()
   expect(region.get_by_role("alert")).to_contain_text("ERR_VALIDATION")
   expect(region.get_by_role("button",name="确认导入为禁用")).to_be_disabled()
   assert at.snapshot(n)==before
  file=Path(tmp)/"valid.yaml";file.write_text(at.yaml_pack(),encoding="utf-8")
  region.locator("input[type=file]").set_input_files(file)
  expect(field).to_have_value(at.yaml_pack())
  region.get_by_role("button",name="安全预检").click()
  preview=region.get_by_role("region",name="规则导入预览")
  expect(preview).to_contain_text("example.yaml")
  expect(preview).to_contain_text("外部规则包")
  expect(preview).to_contain_text("禁用")
  assert at.snapshot(n)==before
  confirm=region.get_by_role("button",name="确认导入为禁用")
  page.once("dialog",lambda a:a.dismiss());confirm.click()
  assert "rules.import_pack" not in calls and at.snapshot(n)==before
  page.once("dialog",lambda a:a.accept());confirm.click()
  expect(region.get_by_role("status")).to_contain_text("已导入为禁用规则包")
  expect(region).to_contain_text("YAML 合成规则 · example.yaml · 1.0.0 · 禁用 · imported")
  assert len(n.rows("recognition_rule_packs"))==1
  assert all(at.snapshot(n)[k]==before[k] for k in before if k not in ("recognition_rule_packs","operation_journal","catalog_meta"))
  page.reload();page.get_by_role("button",name="识别规则",exact=True).click()
  region=page.get_by_role("region",name="规则包管理")
  expect(region).to_contain_text("YAML 合成规则 · example.yaml · 1.0.0 · 禁用 · imported")
  assert not marker.exists() and not remote and not errors,(remote,errors)
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  print(at.j({"layout":layout,"actual_chromium_cli_sqlite":True,"bad_preview_rejects_3":True,"actual_file_selection_preview":True,"cancel_no_write":True,"confirmed_disabled_import":True,"persistent_list_reload":True,"no_target_execution":True,"no_external_requests":True}))
  browser.close()

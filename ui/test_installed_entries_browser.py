"""Real Chromium + actual core and SQLite; frozen Windows provider sidecars via test-only Rust seam, not live Windows evidence. Production CLI for reads/undo. Only synthetic paths."""
import json, mimetypes, os, sqlite3, subprocess, tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
calls=[]
case=Path(os.environ["PANDIAN_R01_BROWSER_CASE"])
test_cargo=os.environ["PANDIAN_R01_TEST_CARGO"]
def fixture_rpc(op,params):
    cp=subprocess.run([test_cargo,"test","--locked","-p","lpm-core","--lib","--","product_ledger::r11_contract_tests::r11_browser_fixture_rpc","--exact","--nocapture"],cwd=str(Path(__file__).resolve().parent.parent),env={**os.environ,"PANDIAN_R11_BROWSER_CASE":str(case),"PANDIAN_R11_BROWSER_OP":op,"PANDIAN_R11_BROWSER_PARAMS":json.dumps(params)},capture_output=True,text=True,check=True)
    return json.loads(next(x.split("=",1)[1] for x in cp.stdout.splitlines() if x.startswith("R11_FIXTURE_RPC=")))
if True:
  catalog=case/"browser-catalog";root=case/"tree"
  boot=fixture_rpc("bootstrap",{})["data"]
  remote=[]
  def cli(*args):
    cp=subprocess.run([str(exe),"--json","--data-dir",str(catalog),*args],capture_output=True,text=True,timeout=45)
    v=json.loads(cp.stdout)
    return v
  def count(table):
    with sqlite3.connect(catalog/"catalog.sqlite3") as c:return c.execute("SELECT count(*) FROM "+table).fetchone()[0]
  chooser=[None,str(root)]
  def handle(_source,cmd,args):
    calls.append(cmd if cmd!="rpc" else args["request"]["method"])
    if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
    if cmd.startswith("plugin:event|"):return 1
    if cmd=="choose_scan_root":
      chosen=chooser.pop(0)
      if chosen is None:return {"canceled":True}
      v=cli("root","add",chosen,"--depth",str(args["depth"]))
      if not v["ok"]:raise Exception(str(v["error"]))
      return v["data"]
    r=args["request"];m=r["method"];p=r["params"]
    if m=="discovery.pending_segments":v=cli("discovery","pending-segments")
    elif m=="system.health":v=cli("health")
    elif m=="catalog.initialize":v=cli("init")
    elif m=="roots.list":v=cli("root","list")
    elif m=="scope.view":v=cli("scope","view")
    elif m=="scope.plan":v=cli("scope","plan")
    elif m=="discovery.prepare":v=cli("discovery","prepare",*p["root_ids"],*(["--single-root",json.dumps(p["single_root"])] if "single_root" in p else []),*(["--expected-revision",str(p["expected_revision"])] if "expected_revision" in p else []),"--confirm")
    elif m in ("discovery.run","discovery.status","discovery.cancel"):v=cli("discovery",m.split(".")[1],p["task_id"])
    elif m in ("review.preview","review.apply","review.undo_batch"):v=cli("review",{"review.preview":"preview","review.apply":"apply","review.undo_batch":"undo"}[m],json.dumps(p))
    elif m.startswith("git."):v=cli("git",{"git.scope":"scope","git.inspect":"inspect","git.workspace_preview":"workspace-preview","git.workspace_apply":"workspace-apply"}[m],json.dumps(p))
    elif m in ("product.preview","product.apply"):v=fixture_rpc(m.split(".")[1],p)
    elif m.startswith("archive."):v=cli("archive",m.split(".")[1],json.dumps(p))
    elif m.startswith("product."):v=cli("product",m.split(".")[1],json.dumps(p))
    elif m.startswith("resource."):v=cli("resource",m.split(".")[1],json.dumps(p))
    elif m.startswith("environment."):v=cli("environment",m.split(".")[1],json.dumps(p))
    elif m in ("assets.manual_preview","assets.create_manual"):v=cli("asset","manual-preview" if m=="assets.manual_preview" else "create-manual",json.dumps(p))
    elif m=="review.pin_targets":v=cli("review","pin-targets",json.dumps(p))
    elif m=="assets.search":v=cli("search",p.get("query",""),"--page",str(p.get("page",1)),"--page-size",str(p.get("page_size",25)))
    elif m=="assets.get":v=cli("asset","show",p["asset_id"])
    elif m=="discovery.scan":v=cli("discovery","scan",p["root_id"],"--confirm")
    elif m in ("discovery.overview","discovery.list","discovery.relations","discovery.selection_preview","discovery.environments","discovery.exclusions"):v=cli("discovery","query",json.dumps({"method":m,"params":p}))
    else:raise Exception("Unexpected method "+m)
    return {"jsonrpc":"2.0","id":r["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
  with sync_playwright() as p:
    browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
    page=browser.new_page(viewport={"width":1280,"height":900})
    def route(r):
      u=r.request.url
      if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
      rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
      if ".." in Path(rel).parts or not f.is_file():return r.abort()
      r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
    page.route("**/*",route)
    page.expose_binding("nativeCall",handle)
    page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
    page.on("dialog",lambda dialog:dialog.accept())
    page.goto("https://pandian-ui.invalid/")
    discover=page.locator('section.discovery')
    expect(discover.get_by_label("选择已保存扫描范围")).to_be_enabled()
    discover.get_by_label("选择已保存扫描范围").select_option(boot["root_id"])
    discover.get_by_label("扫描记录").select_option(boot["session_id"])
    product=discover.get_by_role("region",name="软件版本与发布方")
    expect(product).to_contain_text("Map Studio")
    expect(product).to_contain_text("Example Fixture Works")
    product.locator("details summary").first.click()
    expect(product.get_by_role("region",name="维护入口")).to_contain_text("Updater.exe")
    expect(product.get_by_role("region",name="维护入口")).to_contain_text("unins000.exe")
    expect(product.get_by_role("region",name="维护入口")).to_contain_text("CrashReporter.exe")
    expect(product.get_by_role("region",name="快捷方式证据")).to_contain_text("start-app.lnk")
    expect(product.get_by_role("region",name="快捷方式证据")).to_contain_text("remove-app.lnk")
    assert product.get_by_label("设为首选位置：Map Studio 1.0 · Example Fixture Works").count()==1
    product.get_by_role("button",name="预览软件版本登记").click()
    expect(product.get_by_role("region",name="软件版本登记确认")).to_contain_text("将登记 1 个软件主项、1 个独立版本位置")
    assert count("assets")==0
    product.get_by_role("button",name="确认软件版本台账").click()
    expect(product).to_contain_text("已确认 1 个软件主项、1 个独立版本位置")
    assert [count(t) for t in ("assets","deployments","entrypoints")]==[1,1,4]
    product.get_by_role("button",name="撤销软件版本台账").click()
    expect(product).to_contain_text("已撤销软件版本台账登记")
    assert count("assets")==0
    product.get_by_role("button",name="预览软件版本登记").click()
    product.get_by_role("button",name="确认软件版本台账").click()
    expect(product).to_contain_text("已确认 1 个软件主项、1 个独立版本位置")
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    library=page.get_by_role("region",name="项目库")
    library.locator(".pl-list button").filter(has_text="Map Studio · Example Fixture Works").click()
    expect(library.locator(".pl-preview details")).to_have_count(1)
    library.locator(".pl-preview details summary").first.click()
    expect(library.get_by_role("region",name="已记录入口")).to_contain_text("维护入口（不作为首选）")
    expect(library.get_by_role("region",name="已记录入口")).to_contain_text("CrashReporter.exe")
    expect(library.get_by_role("region",name="已记录入口")).to_contain_text("remove-app.lnk")
    assert count("assets")==1 and not remote
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    print(json.dumps({"chromium":True,"fixture_source_only":True,"real_sqlite":True,"native_preview_apply_test_only":True,"one_asset_four_roles":True,"two_shortcut_receipts":True,"undo":True,"library_separate_maintenance":True,"external_requests":remote},ensure_ascii=False))
    browser.close()

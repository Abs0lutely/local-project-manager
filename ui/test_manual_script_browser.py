"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import json, mimetypes, os, sqlite3, subprocess, tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
calls=[]
with tempfile.TemporaryDirectory(prefix="pandian-discovery-e2e-") as d:
  base=Path(d); catalog=base/"catalog"; catalog.mkdir(); root=base/"synthetic-root";root.mkdir()
  import sys
  sys.path.insert(0,os.environ["PANDIAN_FROZEN_CORPUS"])
  import generate as frozen
  frozen.case(12,frozen.Fixture(root,False,'fresh',root))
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
    expect(discover.get_by_role("button",name="开始只读扫描")).to_be_disabled()
    page.get_by_role("button",name="创建我的项目库").click()
    expect(discover.get_by_role("button",name="选择要扫描的目录")).to_be_enabled()
    assert count("scan_sessions")==0 and count("scan_roots")==0
    discover.get_by_role("button",name="选择要扫描的目录").click()
    expect(discover).to_contain_text("已取消目录选择")
    assert count("scan_sessions")==0 and count("scan_roots")==0
    discover.get_by_role("button",name="选择要扫描的目录").click()
    expect(discover).to_contain_text("已保存目录")
    assert count("scan_roots")==1 and count("scan_sessions")==0
    discover.get_by_role("button",name="开始只读扫描").click()
    expect(discover).to_contain_text("所选范围已完成扫描",timeout=30000)
    expect(discover.locator(".candidate-list button").filter(has_text="NodeServer")).to_have_count(1)
    expect(discover.locator(".candidate-list button").filter(has_text="PyServer")).to_have_count(1)
    discover.get_by_text("为什么没有列出某些目录？",exact=True).click()
    expect(discover.get_by_role("region",name="排除与未读取依据")).to_contain_text("ScratchConfigs")
    discover.get_by_text("找不到要纠正的工具？在本轮已观察文件中找",exact=True).click()
    discover.get_by_role("textbox",name="查找本轮已观察的文件").fill("registered-single.py")
    discover.get_by_role("button",name="查找已观察文件").click()
    discover.get_by_role("button",name="registered-single.py",exact=True).click()
    manual=discover.get_by_role("region",name="人工登记单文件脚本")
    expect(manual.get_by_role("button",name="登记为独立单文件脚本")).to_be_enabled()
    assert count("assets")==0
    manual.get_by_role("button",name="登记为独立单文件脚本").click()
    expect(manual).to_contain_text("已登记独立脚本")
    assert count("assets")==1 and count("deployments")==1 and count("entrypoints")==1
    with sqlite3.connect(catalog/"catalog.sqlite3") as c:
      assert c.execute("SELECT a.kind,d.delivery_form,e.kind,e.requires_review FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id").fetchone()==("cli_tool","single_file","script",1)
    manual.get_by_role("button",name="撤销脚本登记").click()
    expect(manual.get_by_role("button",name="登记为独立单文件脚本")).to_be_enabled()
    assert count("assets")==0 and (root/"registered-single.py").is_file()
    manual.get_by_role("button",name="登记为独立单文件脚本").click()
    expect(manual).to_contain_text("已登记独立脚本")
    assert count("assets")==1 and count("entrypoints")==1 and not remote
    if os.environ.get("PANDIAN_SCREENSHOT"):page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    browser.close()
  print("PASS real Chromium/Rust/SQLite: scanned R12 frozen synthetic corpus; two projects, low-confidence config, explicit script register/undo/re-register, actual locked script entry and no auto-asset creation; zero external requests.")

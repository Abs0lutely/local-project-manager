"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import json, mimetypes, os, sqlite3, subprocess, tempfile, time
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(__file__).with_name("dist")
calls=[]
with tempfile.TemporaryDirectory(prefix="pandian-discovery-e2e-") as d:
  base=Path(d); catalog=base/"catalog"; catalog.mkdir(); root=base/"synthetic-root";root.mkdir()
  for i in range(25):
    p=root/f"Sample-project-{i:02d}";p.mkdir();(p/"package.json").write_text('{"name":"synthetic","scripts":{"start":"node index.js"}}')
    (p/"index.js").write_text('// inert synthetic file. never run')
  deep=root/"one/two/three/four/five/six/seven/eight/nine";deep.mkdir(parents=True);(deep/"pyproject.toml").write_text("[project]\nname='deep'");(deep/"server.py").write_text("# inert")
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
    elif m=="discovery.step":v=cli("discovery","step",p["task_id"])
    elif m=="discovery.deepen":v=cli("discovery","deepen",p["task_id"],"--confirm")
    elif m=="discovery.scoped_preview":v=cli("discovery","scoped-preview",p["task_id"])
    elif m=="system.health":v=cli("health")
    elif m=="catalog.initialize":v=cli("init")
    elif m=="roots.list":v=cli("root","list")
    elif m=="scope.view":v=cli("scope","view")
    elif m=="scope.plan":v=cli("scope","plan")
    elif m=="discovery.prepare":
      assert p["segmented"] is True and len(p["root_ids"])==1
      budget=["--revalidation-max-ms",str(p["revalidation_max_ms"])] if "revalidation_max_ms" in p else []
      v=cli("discovery","prepare",*p["root_ids"],*(["--single-root",json.dumps(p["single_root"])] if "single_root" in p else []),*(["--expected-revision",str(p["expected_revision"])] if "expected_revision" in p else []),"--segmented","--confirm",*budget)
    elif m in ("discovery.run","discovery.status","discovery.cancel"):v=cli("discovery",m.split(".")[1],p["task_id"])
    elif m in ("review.preview","review.apply","review.undo_batch"):v=cli("review",{"review.preview":"preview","review.apply":"apply","review.undo_batch":"undo"}[m],json.dumps(p))
    elif m=="assets.search":v=cli("search",p.get("query",""),"--page",str(p.get("page",1)),"--page-size",str(p.get("page_size",25)))
    elif m=="assets.get":v=cli("asset","show",p["asset_id"])
    elif m=="discovery.scan":v=cli("discovery","scan",p["root_id"],"--confirm")
    elif m in ("discovery.overview","discovery.list","discovery.relations","discovery.selection_preview"):v=cli("discovery","query",json.dumps({"method":m,"params":p}))
    else:raise Exception("Unexpected method "+m)
    return {"jsonrpc":"2.0","id":r["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
  with sync_playwright() as p:
    browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
    page=browser.new_page(viewport={"width":1280,"height":900})
    def route(r):
      u=r.request.url
      if not u.startswith("https://pandian-ui.invalid/"):return r.abort()
      rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
      if ".." in Path(rel).parts or not f.is_file():return r.abort()
      r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
    page.route("**/*",route)
    page.expose_binding("nativeCall",handle)
    page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
    page.on("dialog",lambda dialog:dialog.accept())
    def open_app():
      page.goto("https://pandian-ui.invalid/")
      page.get_by_role("button",name="发现",exact=True).click()
    def box():return page.get_by_role("region",name="可恢复分段扫描")
    def open_panel():box().locator("summary").first.click()
    # Seed only a registered root, no scans; model the user relaunching the desktop.
    assert cli("init")["ok"];rid=cli("root","add",str(root),"--depth","5")["data"]["root_id"]
    open_app();page.get_by_label("选择已保存扫描范围").select_option(rid);open_panel()
    expect(box()).to_contain_text("没有待续扫的任务")
    expect(box().get_by_text(str(root),exact=True)).to_be_visible()
    box().get_by_text("高级：复核时间上限",exact=True).click()
    box().get_by_label("复核时间上限").select_option("30000")
    box().get_by_role("button",name="读取第一段").click()
    expect(box().get_by_label("分段预算")).to_contain_text("每片读取最多 15 秒")
    expect(box().get_by_label("分段预算")).to_contain_text("复核最多 30 秒")
    expect(box().get_by_role("button",name="只读下一段")).to_be_enabled(timeout=30000)
    assert count("scan_sessions")==0 and count("assets")==0
    # Deliberately navigate away/reload. No task ID or path supplied from the previous page.
    open_app();open_panel()
    expect(box().get_by_role("button",name="只读下一段")).to_be_enabled(timeout=30000)
    box().get_by_role("button",name="连续读取至结束").click()
    extend=box().get_by_role("button",name="扫描更深层级（仅本次，最多32层）")
    expect(extend).to_be_enabled(timeout=90000)
    box().get_by_role("button",name="查看本轮已核实对象（不登记）").click()
    expect(box().get_by_label("本轮范围预览")).to_contain_text("不是正式登记结果")
    assert count("scan_sessions")==0 and count("assets")==0
    if os.getenv("PANDIAN_SCREENSHOT"):page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"])
    open_app();open_panel()
    expect(extend).to_be_enabled(timeout=15000);extend.click()
    if box().get_by_role("button",name="连续读取至结束").count():
      box().get_by_role("button",name="连续读取至结束").click()
    expect(box()).to_contain_text("任务已结束",timeout=90000)
    assert count("scan_sessions")==1 and count("assets")==0
    assert count("discovery_candidates")>=26
    for api in ("discovery.scoped_preview","discovery.deepen"):assert api in calls
    with sqlite3.connect(catalog/"catalog.sqlite3") as con:assert con.execute("SELECT max_depth FROM scan_roots WHERE id=?",(rid,)).fetchone()[0]==5
    browser.close()
  print("PASS Chromium 1280x900, real CLI+SQLite through mocked native IPC: 25 wide branches and nested 9 levels, first entry to safe preview, reopen page, one confirmed depth extension to 32, saved 26+ candidates in exactly one new session, original depth 5 preserved, zero automatically registered.")

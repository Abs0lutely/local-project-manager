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
    assert cli("init")["ok"];rid=cli("root","add",str(root),"--depth","8")["data"]["root_id"]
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
    expect(box()).to_contain_text("任务已结束",timeout=180000)
    expect(box().get_by_label("复核计数")).to_have_count(2)
    expect(box().get_by_label("复核计数").first).to_contain_text("合并后复核：完成")
    expect(box().get_by_label("复核计数").last).to_contain_text("获取来源后复核：完成")
    if os.getenv("PANDIAN_SUCCESS_SCREENSHOT"):
      box().get_by_label("复核计数").first.scroll_into_view_if_needed()
      page.screenshot(path=os.environ["PANDIAN_SUCCESS_SCREENSHOT"])

    assert count("scan_sessions")==1 and count("assets")==0
    done=box().get_by_role("button",name="查看本根扫描结果");expect(done).to_be_visible();done.click()
    expect(page.locator("section.discovery")).to_contain_text("匹配 25 条",timeout=10000)
    expect(page.get_by_label("读取和判断分别计量")).to_contain_text("所选目录已读完")
    expect(page.get_by_label("读取和判断分别计量")).to_contain_text("规则未报告超限")
    # New generation; cancel after the first complete step. An earlier baseline stays put.
    with sqlite3.connect(catalog/"catalog.sqlite3") as c: prior=c.execute("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?",(rid,)).fetchone()[0]
    assert prior
    box().get_by_role("button",name="读取第一段").click()
    cancel=box().get_by_role("button",name="取消这次分段扫描").first
    expect(cancel).to_be_visible(timeout=30000);cancel.click()
    expect(box()).to_contain_text("已取消",timeout=30000)
    with sqlite3.connect(catalog/"catalog.sqlite3") as c: assert c.execute("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?",(rid,)).fetchone()[0]==prior
    # A symlink was never followed: precise persistent boundary, not claims object mutation.
    safe=base/"out-of-scope";safe.mkdir();(safe/"do-not-read.txt").write_text("harmless planted text outside the elected scope")
    (root/"local-link").symlink_to(safe,target_is_directory=True)
    box().get_by_role("button",name="读取第一段").click()
    next_all=box().get_by_role("button",name="连续读取至结束")
    expect(next_all).to_be_enabled(timeout=30000);next_all.click()
    expect(box().get_by_label("未覆盖边界")).to_contain_text("链接或重解析点未跟随：1 处",timeout=30000)
    expect(box()).to_contain_text("没有据此判定对象变化")
    assert count("scan_sessions")==1 and count("assets")==0
    from_native=cli("discovery","pending-segments")["data"]
    failure=next(v for v in from_native["recent_terminal"] if v["status"]=="failed")
    assert failure["segmented_progress"]["revalidation"]["coverage_boundaries"]["link_not_followed"]==1
    assert "local-link" not in json.dumps(failure)
    # Open a fresh page with the same native SQLite. The reason is restored.
    open_app();page.get_by_label("选择已保存扫描范围").select_option(rid);open_panel()
    expect(box()).to_contain_text("上次未完成")
    expect(box().get_by_label("未覆盖边界")).to_contain_text("链接或重解析点未跟随")
    with sqlite3.connect(catalog/"catalog.sqlite3") as c: assert c.execute("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?",(rid,)).fetchone()[0]==prior
    box().get_by_label("未覆盖边界").scroll_into_view_if_needed()
    page.screenshot(path=os.environ.get("PANDIAN_SCREENSHOT",str(__import__("pathlib").Path(__import__("tempfile").gettempdir())/"pandian-segmented-e2e.png")),full_page=False);browser.close()
  print("PASS real Chromium + Rust CLI + SQLite: explicit first step / reload finds durable task without typing ID / continue across processes to one session with 25 candidates / cancel later generation retains original baseline / persistent anonymous symlink boundary / 15s per segment and explicit 30s each revalidation / two measured checks. No target executed.")

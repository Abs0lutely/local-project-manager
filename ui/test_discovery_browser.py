"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import json, mimetypes, os, sqlite3, subprocess, tempfile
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
    elif m=="system.health":v=cli("health")
    elif m=="catalog.initialize":v=cli("init")
    elif m=="roots.list":v=cli("root","list")
    elif m=="scope.view":v=cli("scope","view")
    elif m=="scope.plan":v=cli("scope","plan")
    elif m=="discovery.prepare":
      assert p.get("root_budgets")==[{"root_id":key,"max_entries":2500,"max_ms":4000} for key in p["root_ids"]], "old-budget preset must reach real native preparation"
      v=cli("discovery","prepare",*p["root_ids"],*(["--single-root",json.dumps(p["single_root"])] if "single_root" in p else []),*(["--expected-revision",str(p["expected_revision"])] if "expected_revision" in p else []),"--root-budgets",json.dumps(p["root_budgets"]),"--confirm")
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
    discover.get_by_text("高级：本次扫描预算",exact=True).click()
    expect(discover.get_by_label("扫描预算模式")).to_have_value("default")
    discover.get_by_label("扫描预算模式").select_option("historical")
    assert count("scan_sessions")==0
    discover.get_by_role("button",name="开始只读扫描").click()
    expect(discover).to_contain_text("所选范围已完成扫描",timeout=30000)
    expect(discover).to_contain_text("匹配 25 条",timeout=10000)
    assert count("discovery_candidates")==25 and count("assets")==0
    discover.get_by_label("类型筛选").select_option("project")
    expect(discover).to_contain_text("匹配 25 条")
    discover.locator(".candidate-list input").first.check()
    discover.get_by_role("button",name="高级：查看选择范围").click()
    expect(discover).to_contain_text("仅预览：1 条")
    discover.get_by_role("button",name="选中本页可审项目").click()
    discover.get_by_role("button",name="高级：查看选择范围").click()
    expect(discover).to_contain_text("仅预览：10 条")
    discover.get_by_role("button",name="清空选择").click()
    expect(discover.locator(".candidate-list input:checked")).to_have_count(0)
    discover.get_by_role("button",name="选择当前筛选的全部可审项目").click()
    discover.get_by_role("button",name="下一页").click()
    expect(discover).to_contain_text("第 2 页")
    expect(discover.locator(".candidate-list input:checked")).to_have_count(10)
    discover.locator(".candidate-list input").first.uncheck()
    discover.get_by_role("button",name="高级：查看选择范围").click()
    expect(discover).to_contain_text("仅预览：24 条")
    discover.locator(".candidate-list button").first.click()
    expect(discover.locator(".candidate-detail")).to_contain_text("规则依据")
    assert count("assets")==0 and count("scan_sessions")==1
    assert calls.count("discovery.prepare")==1 and calls.count("discovery.run")==1
    page.get_by_role("button",name="项目库",exact=True).click()
    expect(discover).not_to_be_visible()
    page.get_by_role("button",name="备份与恢复",exact=True).click()
    expect(discover).not_to_be_visible()
    page.get_by_role("button",name="发现",exact=True).click()
    expect(discover).to_be_visible();expect(discover).to_contain_text("仅预览：24 条")
    discover.get_by_role("button",name="清空选择").click()
    discover.locator(".candidate-list input").first.check()
    discover.get_by_role("button",name="登记所选（1）").click()
    expect(discover).to_contain_text("符合登记条件 1 条")
    assert count("assets")==0
    discover.get_by_role("button",name="确认登记",exact=True).click()
    expect(discover).to_contain_text("成功 1 条，失败 0 条",timeout=15000)
    assert count("assets")==1 and count("backup_records")==1
    discover.get_by_role("button",name="打开项目库搜索").click()
    expect(discover).not_to_be_visible()
    page.get_by_role("button",name="发现",exact=True).click()
    expect(discover).to_be_visible()
    # Undo uses the exact batch revision; ordinary library browsing did not mutate.
    discover.get_by_role("button",name="撤销该批次").click()
    expect(discover).to_contain_text("已撤销本次审阅")
    assert count("assets")==0
    page.screenshot(path=os.environ.get("PANDIAN_SCREENSHOT",str(__import__("pathlib").Path(__import__("tempfile").gettempdir())/"pandian-discovery-synthetic.png")),full_page=True)
    browser.close()
  print("PASS: native picker transport simulated; actual CLI/SQLite, 25 candidates, explicit single=1/page=10/cross-page=24, registration 1 then rollback 0, no startup scan")

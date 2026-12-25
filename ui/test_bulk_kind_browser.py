"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import json, mimetypes, os, sqlite3, subprocess, tempfile, time, zipfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(__file__).with_name("dist")
calls=[]
pending=os.environ.get("PANDIAN_BULK_FIXTURE","pending")=="pending"
original_kind="archive" if pending else "project"
new_kind="resource" if pending else "archive"
with tempfile.TemporaryDirectory(prefix="pandian-discovery-e2e-") as d:
  base=Path(d); catalog=base/"catalog"; catalog.mkdir(); root=base/"synthetic-root";root.mkdir()
  for i in range(25):
    if pending:
      (root/f"Sample-incomplete-{i:02d}.part1.rar").write_bytes(b"Rar!\x1a\x07\x01\x00synthetic truncated multipart marker")
    else:
      p=root/f"Sample-project-{i:02d}";p.mkdir();(p/"package.json").write_text('{"name":"synthetic","scripts":{"start":"node index.js"}}')
      (p/"index.js").write_text('// inert synthetic file. never run')
  with zipfile.ZipFile(root/"Out-of-filter.zip","w") as z:
    z.writestr("README.txt","unrelated synthetic archive")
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
    elif m.startswith("review.classify_"):v=cli("review",m.split(".")[1].replace("_","-"),json.dumps(p))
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
    expect(discover).to_contain_text("匹配 26 条",timeout=10000)
    assert count("discovery_candidates")==26 and count("assets")==0
    total_start=time.monotonic()
    discover.get_by_label("类型筛选").select_option(original_kind)
    if pending: discover.get_by_label("判断等级").select_option("pending_review")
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
    def physical_records():
      with sqlite3.connect(catalog/"catalog.sqlite3") as c:
        return {path:(kind,manual,state) for path,kind,manual,state in c.execute(
          "SELECT json_extract(proposed_asset_json,'$.path'),json_extract(proposed_asset_json,'$.kind'),json_extract(proposed_asset_json,'$.manual_bulk_kind'),review_state FROM discovery_candidates")}
    baseline=physical_records()
    assert baseline["Out-of-filter.zip"][1] is None
    with sqlite3.connect(catalog/"catalog.sqlite3") as c:
      sid=c.execute("SELECT id FROM scan_sessions").fetchone()[0]
      rid=c.execute("SELECT id FROM scan_roots").fetchone()[0]
      rev=c.execute("SELECT global_revision FROM catalog_meta WHERE id=1").fetchone()[0]
    nop_filter={"kind":original_kind,**({"tier":"pending_review"} if pending else {})}
    nop={"selection":{"session_id":sid,"root_id":rid,"filter":nop_filter,"expected_revision":rev},"kind":original_kind}
    no_preview=cli("review","classify-preview",json.dumps(nop))["data"]
    assert no_preview["changed_count"]==0 and no_preview["unchanged_count"]==25
    no_apply=cli("review","classify-apply",json.dumps({**nop,"digest":no_preview["digest"],"confirm":True}))["data"]
    assert no_apply["changed_count"]==0 and no_apply["global_revision"]==rev and no_apply["restore_point_id"] is None
    assert count("backup_records")==0 and physical_records()==baseline
    timing={}
    discover.get_by_text("批量修改候选分类",exact=True).click()
    discover.get_by_label("批量目标类别").select_option(new_kind)
    start=time.monotonic()
    discover.get_by_role("button",name="预览分类（24）").click()
    prompt=discover.get_by_label("批量分类确认")
    expect(prompt).to_contain_text("确认分类：24 条")
    timing["preview_clicked_to_visible_s"]=round(time.monotonic()-start,3)
    assert physical_records()==baseline and count("backup_records")==0
    prompt.get_by_role("button",name="取消分类").click()
    expect(prompt).not_to_be_visible()
    assert physical_records()==baseline and count("backup_records")==0
    discover.get_by_role("button",name="预览分类（24）").click()
    expect(prompt).to_contain_text("确认分类：24 条")
    start=time.monotonic()
    prompt.get_by_role("button",name="确认批量分类").click()
    expect(discover.get_by_label("批量分类结果")).to_contain_text("本轮已修改 24 条")
    timing["apply_clicked_to_visible_s"]=round(time.monotonic()-start,3)
    timing["fixture_filter_through_confirmation_including_cancel_s"]=round(time.monotonic()-total_start,3)
    changed=physical_records()
    assert changed["Out-of-filter.zip"]==baseline["Out-of-filter.zip"]
    assert sum(x[1]==new_kind and x[0]==original_kind for x in changed.values())==24
    assert all(x[0]==baseline[path][0] and x[2]==baseline[path][2] for path,x in changed.items())
    assert count("assets")==0 and count("backup_records")==1 and count("restore_points")==1
    with sqlite3.connect(catalog/"catalog.sqlite3") as c:
      restore,snapshot=c.execute("SELECT r.id,r.snapshot_path FROM restore_points r JOIN operation_journal j ON j.restore_point_id=r.id WHERE j.operation_type='review.classify_apply'").fetchone()
      with sqlite3.connect(snapshot) as restore_conn:
        assert restore_conn.execute("PRAGMA quick_check").fetchone()[0]=="ok"
        assert restore_conn.execute("SELECT count(*) FROM discovery_candidates WHERE json_extract(proposed_asset_json,'$.manual_bulk_kind') IS NOT NULL").fetchone()[0]==0
    expect(discover).to_contain_text("匹配 1 条")
    start=time.monotonic()
    discover.get_by_role("button",name="撤销本次分类").click()
    expect(discover).to_contain_text("分类已撤销：24条")
    timing["undo_clicked_to_visible_s"]=round(time.monotonic()-start,3)
    assert physical_records()==baseline and count("assets")==0 and count("scan_sessions")==1
    expect(discover).to_contain_text("匹配 25 条")
    page.screenshot(path=os.environ.get("PANDIAN_SCREENSHOT",str(__import__("pathlib").Path(__import__("tempfile").gettempdir())/"pandian-bulk-classification.png")),full_page=False)
    browser.close()
  print(json.dumps({"status":"PASS","actual_browser":"Chromium","actual_storage":"Native CLI and SQLite",
  "selected":24,"same_filter_deselected":1,"out_of_filter_unchanged":1,"pagination_size":10,
  "elapsed":timing,"filter":("pending_review" if pending else "auto_recommended_project"),"transport_simulated":"dialog and renderer IPC only"},ensure_ascii=False))

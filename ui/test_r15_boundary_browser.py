"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import base64,json,mimetypes,os,sqlite3,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
calls=[]
with tempfile.TemporaryDirectory(prefix="pandian-discovery-e2e-") as d:
  base=Path(d);catalog=base/"catalog";catalog.mkdir();root=base/"synthetic-root";root.mkdir()
  layout=os.environ.get("PANDIAN_R15_LAYOUT","en")
  record=json.loads(Path(os.environ["PANDIAN_R15_MANIFEST"]).read_text())[layout]["before"]
  cov=record["expect"]["checks"]["coverage"];ordinary=record["expect"]["main"][0]["path"]
  for f in record["files"]:
    path=root/f["relative"];path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(base64.b64decode(f["base64"]))
  for l in record["links"]:
    path=root/l["relative"];path.parent.mkdir(parents=True,exist_ok=True);path.symlink_to(root/l["target_relative"],target_is_directory=True)
  canceled_catalog=os.environ.get("PANDIAN_R15_CANCELED_CATALOG")
  if canceled_catalog:
    catalog=Path(canceled_catalog)
    with sqlite3.connect(catalog/"catalog.sqlite3") as c:
      rid,old=c.execute("SELECT id,last_baseline_scan_id FROM scan_roots").fetchone()
      canceled=c.execute("SELECT id FROM scan_sessions WHERE status='canceled' ORDER BY rowid DESC LIMIT 1").fetchone()[0]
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
    elif m=="roots.exclusions":v=cli("root","exclusions",p["root_id"])
    elif m=="roots.set_exclusions":v=cli("root","set-exclusions",json.dumps(p))
    elif m=="review.pin_targets":v=cli("review","pin-targets",json.dumps(p))
    elif m in ("review.pin_preview","review.pin_apply"):v=cli("review",{"review.pin_preview":"pin-preview","review.pin_apply":"pin-apply"}[m],json.dumps(p))
    elif m=="scope.view":v=cli("scope","view")
    elif m=="scope.plan":v=cli("scope","plan")
    elif m=="discovery.prepare":v=cli("discovery","prepare",*p["root_ids"],*(["--single-root",json.dumps(p["single_root"])] if "single_root" in p else []),*(["--expected-revision",str(p["expected_revision"])] if "expected_revision" in p else []),"--confirm")
    elif m in ("discovery.run","discovery.status","discovery.cancel"):v=cli("discovery",m.split(".")[1],p["task_id"])
    elif m in ("review.preview","review.apply","review.undo_batch"):v=cli("review",{"review.preview":"preview","review.apply":"apply","review.undo_batch":"undo"}[m],json.dumps(p))
    elif m=="assets.search":v=cli("search",p.get("query",""),"--page",str(p.get("page",1)),"--page-size",str(p.get("page_size",25)))
    elif m=="assets.get":v=cli("asset","show",p["asset_id"])
    elif m=="discovery.scan":v=cli("discovery","scan",p["root_id"],"--confirm")
    elif m in ("discovery.overview","discovery.list","discovery.relations","discovery.selection_preview","discovery.exclusions"):v=cli("discovery","query",json.dumps({"method":m,"params":p}))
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
    if canceled_catalog:
      page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
      discover.get_by_label("选择已保存扫描范围").select_option(rid)
      discover.get_by_label("扫描记录").select_option(canceled)
      expect(discover).to_contain_text("已取消")
      expect(discover).to_contain_text("不替换之前完整结果")
      assert count("assets")==1
      with sqlite3.connect(catalog/"catalog.sqlite3") as c:assert c.execute("SELECT last_baseline_scan_id FROM scan_roots").fetchone()[0]==old
    else:
      expect(discover.get_by_role("button",name="开始只读扫描")).to_be_disabled()
      page.get_by_role("button",name="创建我的项目库").click()
      discover.get_by_label("新目录深度").fill("32")
      discover.get_by_role("button",name="选择要扫描的目录").click()
      expect(discover).to_contain_text("已取消目录选择")
      discover.get_by_role("button",name="选择要扫描的目录").click()
      expect(discover).to_contain_text("已保存目录")
      discover.get_by_text("指定下次扫描要跳过的目录",exact=True).click()
      discover.get_by_role("textbox",name="要跳过的相对目录").fill(cov["excluded"][0])
      discover.get_by_role("button",name="保存本范围的排除设置").click()
      expect(discover).to_contain_text("已保存。原文件和既有扫描记录没有改变")
      discover.get_by_role("button",name="开始只读扫描").click()
      expect(discover.locator(".candidate-list button").filter(has_text=Path(ordinary).name)).to_be_visible(timeout=30000)
      expect(discover).to_contain_text("不替换之前完整结果")
      total=discover.get_by_label("本轮实际枚举")
      expect(total).to_be_visible()
      with sqlite3.connect(catalog/"catalog.sqlite3") as c:
        done,raw=c.execute("SELECT progress_done,checkpoint_json FROM tasks WHERE json_extract(checkpoint_json,'$.phase')='finished' ORDER BY rowid DESC LIMIT 1").fetchone()
        receipt=json.loads(raw);assert done==receipt["batch_entries_enumerated"]
      expect(total).to_contain_text(str(done))
      discover.get_by_text("为什么没有列出某些目录？",exact=True).click()
      log=discover.get_by_role("region",name="排除与未读取依据")
      expect(log).to_contain_text(cov["excluded"][0])
      expect(log).to_contain_text(cov["cycle_not_followed"])
      assert count("assets")==0
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    assert not remote
    browser.close()
  print(json.dumps({"layout":layout,"canceled_history":bool(canceled_catalog),"actual_chromium_cli_sqlite":True,"actual_coverage_and_history_visible":True,"actual_final_count_receipt":not bool(canceled_catalog),"old_baseline_preserved":True,"zero_external_requests":True},ensure_ascii=False))

"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import base64,importlib.util,json,mimetypes,os,sqlite3,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
calls=[]
with tempfile.TemporaryDirectory(prefix="pandian-discovery-e2e-") as d:
  base=Path(d);catalog=base/"catalog";root=base/"synthetic-root"
  layout=os.environ.get("PANDIAN_R14_LAYOUT","en");record=json.loads(Path(os.environ["PANDIAN_R14_MANIFEST"]).read_text())[layout]["before"]
  target=record["expect"]["checks"]["manual_decision_retained"]
  legacy=os.environ.get("PANDIAN_R14_LEGACY_CLI")
  spec=importlib.util.spec_from_file_location("qa_r14",Path(__file__).resolve().parent.parent/"qa/check-r14-locked-exe.py")
  q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)
  q.h.create_tree(root,record)
  if legacy:
    n=q.h.Native(Path(legacy),catalog);rid=n.call("root","add",str(root),"--depth","32")["root_id"];sid=q.scan(n,rid);q.same_pin(n,sid,target);sid=q.scan(n,rid)
    i=q.intent(n,sid,rid);res=q.apply(n,i,q.preview(n,i));aid=res["succeeded"][0]["asset_id"];a=q.ledger(n)[0];n.call("asset","edit",aid,str(a[4]),json.dumps({"quick_note":"Synthetic existing note"}))
    assert q.counts(n)==[1,1,0,1]
  else:catalog.mkdir()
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
    elif m in ("review.pin_preview","review.pin_apply"):v=cli("review",{"review.pin_preview":"pin-preview","review.pin_apply":"pin-apply"}[m],json.dumps(p))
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
    def scan():
      before=count("scan_sessions")
      discover.get_by_role("button",name="开始只读扫描").click()
      for _ in range(150):
        if count("scan_sessions")==before+1:break
        page.wait_for_timeout(150)
      assert count("scan_sessions")==before+1
      expect(discover).to_contain_text("所选范围已完成扫描",timeout=30000)
    if not legacy:
      expect(discover.get_by_role("button",name="开始只读扫描")).to_be_disabled()
      page.get_by_role("button",name="创建我的项目库").click()
      discover.get_by_label("新目录深度").fill("32")
      discover.get_by_role("button",name="选择要扫描的目录").click()
      expect(discover).to_contain_text("已取消目录选择")
      discover.get_by_role("button",name="选择要扫描的目录").click()
      expect(discover).to_contain_text("已保存目录")
      scan()
      discover.get_by_text("找不到要纠正的工具？在本轮已观察文件中找",exact=True).click()
      discover.get_by_role("textbox",name="查找本轮已观察的文件").fill("ffmpeg")
      discover.get_by_role("button",name="查找已观察文件").click()
      target_button=discover.get_by_role("button",name=target)
      expect(target_button).to_be_visible();target_button.click()
      target_area=target_button.locator("xpath=ancestor::details[1]")
      target_area.get_by_text("纠正这个对象的分类",exact=True).click()
      target_area.get_by_role("checkbox",name="独立管理",exact=False).check()
      target_area.get_by_role("button",name="预览人工决定").click()
      target_area.get_by_role("button",name="确认保存人工决定").click()
      expect(target_area).to_contain_text("已保存当前身份的决定")
      assert count("assets")==0 and count("user_overrides")==1
    else:
      page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
      expect(discover.get_by_label("选择已保存扫描范围")).to_be_visible()
      discover.get_by_label("选择已保存扫描范围").select_option(rid)
    scan()
    discover.get_by_label("类型筛选").select_option("cli_tool")
    def register():
      button=discover.locator(".candidate-list button").filter(has_text="ffmpeg.exe")
      expect(button).to_have_count(1)
      button.locator("xpath=..").locator("input[type=checkbox]").check()
      discover.get_by_role("button",name="登记所选（1）",exact=True).click()
      box=discover.locator('[aria-label="实际登记确认"]')
      expect(box).to_contain_text("仅补录 1 个" if legacy else "登记 1 个已人工钉选")
      assert count("entrypoints")==0
      box.get_by_role("button",name="确认登记",exact=True).click()
      expect(discover.locator('[aria-label="审阅结果"]')).to_contain_text("成功 1 条")
      assert count("assets")==1 and count("entrypoints")==1
    register()
    discover.get_by_role("button",name="撤销该批次").click()
    expect(discover).to_contain_text("已撤销本次审阅")
    assert count("assets")==int(bool(legacy)) and count("entrypoints")==0 and count("user_overrides")==1
    scan()
    discover.get_by_label("类型筛选").select_option("cli_tool")
    register()
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    page.locator(".pl-list button").filter(has_text="ffmpeg.exe").click()
    pane=page.get_by_role("complementary",name="项目详情")
    pane.locator("details summary").first.click()
    expect(pane).to_contain_text("记录了 1 个入口，其中 1 个需核对")
    expect(pane.get_by_role("region",name="已记录入口")).to_contain_text("ffmpeg.exe")
    assert count("assets")==1 and count("entrypoints")==1 and not remote
    if legacy:
      with sqlite3.connect(catalog/"catalog.sqlite3") as c:assert c.execute("SELECT quick_note FROM assets").fetchone()[0]=="Synthetic existing note"
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    browser.close()
  print(json.dumps({"layout":layout,"legacy_explicit_repair":bool(legacy),"actual_chromium_sqlite":True,"explicit_pin_register_or_repair":True,"locked_entry":True,"undo_reregister":True,"no_remote":not remote},ensure_ascii=False))

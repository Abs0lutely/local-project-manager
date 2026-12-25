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
  frozen.case(9,frozen.Fixture(root,False,"fresh",root))
  frozen.case(13,frozen.Fixture(root,False,"before",root))
  frozen.case(14,frozen.Fixture(root,False,"before",root))
  (root/"IgnoreMe").mkdir()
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
    discover.get_by_text("指定下次扫描要跳过的目录",exact=True).click()
    discover.get_by_role("textbox",name="要跳过的相对目录").fill("IgnoreMe")
    discover.get_by_role("button",name="保存本范围的排除设置").click()
    expect(discover).to_contain_text("已保存。原文件和既有扫描记录没有改变")
    assert count("scan_sessions")==0
    def scan():
      discover.get_by_role("button",name="开始只读扫描").click()
      expect(discover.locator(".candidate-list")).to_be_visible(timeout=30000)
      expect(discover.locator(".candidate-list button").filter(has_text="EventViewer")).to_be_visible(timeout=30000)
    scan()
    discover.get_by_text("为什么没有列出某些目录？",exact=True).click()
    log=discover.get_by_role("region",name="排除与未读取依据")
    expect(log).to_contain_text("builtin.npm_temporary_execution_directory")
    expect(log).to_contain_text("IgnoreMe")
    expect(discover.locator(".candidate-list button").filter(has_text="solver")).to_be_visible()
    # The explicit skip intentionally prevents a new complete baseline. Verify it cannot silently authorize a manual pin.
    expect(discover).to_contain_text("不替换之前完整结果")
    settings=discover.get_by_text("指定下次扫描要跳过的目录",exact=True)
    settings.click();settings.click()
    box=discover.get_by_role("textbox",name="要跳过的相对目录")
    expect(box).to_be_enabled();box.fill("")
    discover.get_by_role("button",name="保存本范围的排除设置").click()
    expect(discover).to_contain_text("已保存。原文件和既有扫描记录没有改变")
    scan()
    expect(discover).to_contain_text("保留本次完整结果")
    discover.locator(".candidate-list button").filter(has_text="EventViewer").click()
    discover.get_by_text("纠正这个对象的分类",exact=True).click()
    discover.get_by_role("combobox",name="人工类别").select_option("project")
    discover.get_by_role("button",name="预览人工决定").click()
    discover.get_by_role("button",name="确认保存人工决定").click()
    expect(discover).to_contain_text("已保存当前身份的决定")
    assert count("user_overrides")==1 and count("assets")==0
    # Only change the synthetic launch target as prescribed by R13; no launch.
    (root/"EventViewer"/"start.bat").write_text("@echo off\n"+r"runtime\python.exe server.py"+"\n")
    scan()
    discover.locator(".candidate-list button").filter(has_text="EventViewer").click()
    pin=discover.get_by_role("region",name="人工分类与身份复核")
    expect(pin).to_contain_text("本轮信号变化")
    expect(pin).to_contain_text("身份已有人工决定：源码项目")
    assert count("user_overrides")==1 and count("assets")==0 and count("scan_sessions")==3 and not remote
    if os.environ.get("PANDIAN_SCREENSHOT"):page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"])
    discover.get_by_text("找不到要纠正的工具？在本轮已观察文件中找",exact=True).click()
    discover.get_by_role("textbox",name="查找本轮已观察的文件").fill("ffmpeg")
    discover.get_by_role("button",name="查找已观察文件").click()
    target_button=discover.get_by_role("button",name="VisionWorkbench/tools/ffmpeg.exe")
    expect(target_button).to_be_visible();target_button.click()
    target_area=target_button.locator("xpath=ancestor::details[1]")
    target_area.get_by_text("纠正这个对象的分类",exact=True).click()
    target_area.get_by_role("checkbox",name="独立管理",exact=False).check()
    target_area.get_by_role("button",name="预览人工决定").click()
    target_area.get_by_role("button",name="确认保存人工决定").click()
    expect(target_area).to_contain_text("已保存当前身份的决定")
    assert count("user_overrides")==2 and count("assets")==0
    old=root/"VisionWorkbench/tools/ffmpeg.exe"
    old.rename(base/"preserved-old-still-exists.exe")
    old.write_bytes(b"MZ-inert-new-object-for-same-path-test")
    scan()
    newrow=discover.locator(".candidate-list button").filter(has_text="ffmpeg.exe");expect(newrow).to_be_visible();newrow.click()
    expect(discover.get_by_role("region",name="人工分类与身份复核")).to_contain_text("旧决定没有套用")
    assert count("assets")==0 and count("user_overrides")==2 and not remote
    browser.close()
  print("PASS Chromium+actual Rust CLI/SQLite: explicit skip edit -> cache & user exclusions shown -> real project present -> identity pin preview/apply -> script target changed -> reclassified, original project decision kept; found omitted tool, previewed independent pin, same path new inode flagged conflict; no registration or remote requests.")

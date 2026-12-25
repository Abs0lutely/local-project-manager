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
  frozen.case(19,frozen.Fixture(root,False,'fresh',root))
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
    expect(discover.locator(".candidate-list button").filter(has_text="ExtractedProject")).to_have_count(1)
    archive=discover.get_by_role("region",name="原始归档与已解压部署")
    expect(archive).to_contain_text("fixture-kit.zip")
    expect(archive).to_contain_text("fixture-extra.7z")
    expect(archive).to_contain_text("疑似缺卷或分卷不可核实（保护）")
    expect(archive.get_by_role("button",name="预览保留归档登记")).to_be_disabled()
    assert count("assets")==0 and count("archive_package_details")==0
    discover.get_by_label("类型筛选").select_option("project")
    discover.get_by_role("button",name="本页推荐",exact=True).click()
    discover.get_by_role("button",name="登记所选（1）",exact=True).click()
    discover.locator('[aria-label="实际登记确认"]').get_by_role("button",name="确认登记",exact=True).click()
    expect(discover.locator('[aria-label="审阅结果"]')).to_contain_text("成功 1 条")
    expect(archive.get_by_role("button",name="预览保留归档登记")).to_be_enabled()
    assert count("assets")==1 and count("archive_package_details")==0
    ziprow=archive.locator("details").filter(has_text="fixture-kit.zip")
    ziprow.locator("summary").click()
    expect(ziprow).to_contain_text("ExtractedProject（本轮逐成员字节匹配）")
    sev=archive.locator("details").filter(has_text="fixture-extra.7z")
    sev.locator("summary").click()
    expect(sev).to_contain_text("未验证全部解压内容")
    archive.get_by_role("button",name="预览保留归档登记").click()
    expect(archive.get_by_role("region",name="归档登记确认")).to_contain_text("保护登记 3 个物理归档、1 条部署关联")
    assert count("archive_package_details")==0
    archive.get_by_role("button",name="取消",exact=True).click()
    archive.get_by_role("button",name="预览保留归档登记").click()
    archive.get_by_role("button",name="确认登记归档",exact=True).click()
    expect(archive).to_contain_text("已保护登记 3 个原始归档、1 条已核实部署关联")
    assert [count(t) for t in ("assets","deployments","archive_package_details","asset_relations")]==[1,1,3,1]
    archive.get_by_role("button",name="撤销归档登记").click()
    expect(archive).to_contain_text("原文件保留")
    assert count("archive_package_details")==0 and count("assets")==1 and (root/"Archives/fixture-kit.zip").exists()
    archive.get_by_role("button",name="预览保留归档登记").click()
    archive.get_by_role("button",name="确认登记归档",exact=True).click()
    expect(archive).to_contain_text("已保护登记 3 个原始归档")
    if os.environ.get("PANDIAN_SCREENSHOT"):page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    page.locator(".pl-list button").filter(has_text="ExtractedProject").click()
    related=page.get_by_role("region",name="保留的原始归档")
    expect(related).to_contain_text("fixture-kit.zip")
    related.locator("summary").click()
    expect(related).to_contain_text("原始归档受保护")
    expect(related).not_to_contain_text("fixture-extra.7z")
    if os.environ.get("PANDIAN_LIBRARY_SCREENSHOT"):page.screenshot(path=os.environ["PANDIAN_LIBRARY_SCREENSHOT"],full_page=True)
    assert count("assets")==1 and count("archive_package_details")==3 and count("asset_relations")==1 and not remote
    browser.close()
  print("PASS actual Chromium/compiled Rust/SQLite R19: register actual project before zip link; 3 protected archive resources, exact linked deployment, explicit preview/cancel/undo/re-register, structural vs payload disclosure and project library related archive; zero external requests.")

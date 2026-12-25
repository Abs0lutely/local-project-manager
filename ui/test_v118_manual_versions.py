"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import base64,importlib.util,json,mimetypes,os,sqlite3,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
calls=[]
base=Path(tempfile.mkdtemp(prefix="pd-v111-ui-",dir=os.environ["PANDIAN_TEST_ROOT"]))
if True:
  import sys
  q=Path(os.environ["PANDIAN_REPLAY"]);sys.path[:0]=[str(q/"pandian-m1-v53-qa/fixture-tests/helpers"),str(q/"pandian-m1-dev/corpus")]
  import audit
  catalog=base/"catalog";layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
  root=base/"root";root.mkdir()
  gen=Path(__file__).parents[1]/"qa/check-v117-local-pe.py";src=gen.read_text();import struct
  scope={"struct":struct};exec(src[src.index("def w("):src.index("for lay in")],scope)
  make=scope["pe"]
  for ver in ("1.2","2.1"):
    (root/ver).mkdir();(root/ver/"Demo.exe").write_bytes(make("Demo Product","Demo Company",ver))
  n=audit.Native(exe,catalog);rid=n.call("root","add",str(root),"--depth","32")["root_id"];sc,_,_,_=n.cycle(rid);sid=sc["session_id"]
  assert n.call("search")["total_assets"]==0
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
    elif m.startswith("suite."):v=cli("suite",m.split(".")[1],json.dumps(p))
    elif m.startswith("archive."):v=cli("archive",m.split(".")[1],json.dumps(p))
    elif m.startswith("product."):v=cli("product",m.split(".")[1].replace("_","-"),json.dumps(p))
    elif m.startswith("resource."):v=cli("resource",m.split(".")[1],json.dumps(p))
    elif m.startswith("environment."):v=cli("environment",m.split(".")[1],json.dumps(p))
    elif m in ("assets.manual_preview","assets.create_manual"):v=cli("asset","manual-preview" if m=="assets.manual_preview" else "create-manual",json.dumps(p))
    elif m=="review.pin_targets":v=cli("review","pin-targets",json.dumps(p))
    elif m in ("review.pin_preview","review.pin_apply"):v=cli("review",{"review.pin_preview":"pin-preview","review.pin_apply":"pin-apply"}[m],json.dumps(p))
    elif m=="assets.search":v=cli("search",p.get("query",""),"--page",str(p.get("page",1)),"--page-size",str(p.get("page_size",25)))
    elif m=="assets.get":v=cli("asset","show",p["asset_id"])
    elif m in ("assets.component_choices","assets.relation_preview","assets.adjust_relation"):v=cli("asset",{"assets.component_choices":"component-choices","assets.relation_preview":"relation-preview","assets.adjust_relation":"adjust-relation"}[m],json.dumps(p))
    elif m=="discovery.scan":v=cli("discovery","scan",p["root_id"],"--confirm")
    elif m.startswith("discovery."):v=cli("discovery","query",json.dumps({"method":m,"params":p}))
    elif m=="roots.exclusions":v=cli("root","exclusions",p["root_id"])
    elif m=="rules.list":v=cli("rules","list")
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
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
    discover.get_by_label("选择已保存扫描范围").select_option(rid)
    discover.get_by_label("扫描记录").select_option(sid)
    panel=discover.get_by_label("待辨认入口线索")
    panel.get_by_role("button",name="1.2（查看 1 条文件线索）").click(timeout=30000)
    panel.get_by_text("文件内声明的产品及版本：Demo Product 1.2",exact=True).click()
    expect(panel.get_by_text("2.1/Demo.exe · 2.1",exact=True)).to_be_visible()
    panel.get_by_role("button",name="人工确认多个版本属于同一软件").click()
    group=panel.get_by_label("人工确认同产品多部署")
    expect(group.get_by_role("button",name="预览同产品版本登记")).to_be_disabled()
    group.get_by_label("确认版本入口 1.2/Demo.exe").check()
    group.get_by_label("确认版本入口 2.1/Demo.exe").check()
    group.get_by_role("radio",name="设为首选位置（不运行）").first.check()
    group.get_by_role("button",name="预览同产品版本登记").click()
    conf=group.get_by_label("同产品多部署确认")
    expect(conf).to_be_visible(timeout=15000)
    assert count("assets")==0 and count("deployments")==0
    conf.get_by_role("button",name="取消预览").click()
    assert count("assets")==0
    group.get_by_role("button",name="预览同产品版本登记").click()
    conf.get_by_role("button",name="确认这些是同一软件的版本").click()
    expect(group.get_by_role("status")).to_contain_text("已登记一个软件主项",timeout=15000)
    assert count("assets")==1 and count("deployments")==2 and count("entrypoints")==2
    expect(group.get_by_role("button",name="撤销本次版本登记")).to_be_enabled(timeout=15000)
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    group.get_by_role("button",name="撤销本次版本登记").click()
    expect(group.get_by_role("button",name="预览同产品版本登记")).to_be_disabled(timeout=15000)
    assert count("assets")==0 and count("deployments")==0 and count("entrypoints")==0 and not remote
    group.get_by_label("确认版本入口 1.2/Demo.exe").check()
    group.get_by_label("确认版本入口 2.1/Demo.exe").check()
    group.get_by_role("radio",name="设为首选位置（不运行）").first.check()
    group.get_by_role("button",name="预览同产品版本登记").click()
    group.get_by_label("同产品多部署确认").get_by_role("button",name="确认这些是同一软件的版本").click()
    expect(group.get_by_role("status")).to_contain_text("已登记一个软件主项",timeout=15000)
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    library=page.get_by_role("region",name="项目库")
    library.locator(".pl-list button").filter(has_text="Demo Product").click()
    locations=library.locator("details[data-location-id]")
    expect(locations).to_have_count(2)
    for location in locations.all():
      location.locator("summary").click()
      expect(location.get_by_text("此版本位置属于用户明确确认的软件组。",exact=False)).to_be_visible(timeout=15000)
      expect(location.get_by_text("文件声明公司：Demo Company",exact=False)).to_be_visible()
      expect(location.get_by_text("未进行签名认证",exact=False)).to_be_visible()
    assert count("assets")==1 and count("deployments")==2
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-library.png"),full_page=True)
    # Deliberate corruption in this test-only SQLite ledger: renderer must
    # withhold source language, even if displayed company/version are null.
    with sqlite3.connect(catalog/"catalog.sqlite3") as db:
      did,raw=db.execute("select id,source_origin_json from deployments where version='1.2'").fetchone()
      bad=json.loads(raw);bad["metadata"]["product"]="";bad["metadata"]["publisher"]=None;bad["metadata"]["version"]=None
      db.execute("update deployments set publisher=NULL,version=NULL,source_origin_json=? where id=?",(json.dumps(bad),did))
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    library=page.get_by_role("region",name="项目库")
    library.locator(".pl-list button").filter(has_text="Demo Product").click()
    broken=library.locator('details[data-location-id="'+did+'"]')
    broken.locator("summary").click()
    expect(broken.get_by_text("本次软件组来源记录不完整",exact=False)).to_be_visible(timeout=15000)
    expect(broken.get_by_text("来自本机程序文件内的声明",exact=False)).to_have_count(0)
    expect(broken.get_by_text("此版本位置属于用户明确确认",exact=False)).to_have_count(0)
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-unknown.png"),full_page=True)
    print(json.dumps({"production_bundle_cli_sqlite":True,"native_ipc_simulated":True,"explicit_selection_preview_cancel_zero":True,"actual_group":True,"actual_undo":True,"actual_library_provenance":True,"corrupted_metadata_unknown_no_source_claim":True,"external_requests":len(remote)}))
    browser.close()

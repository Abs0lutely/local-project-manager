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
  for name in ("Older.bat","Current.bat"):(root/name).write_text("REM inert fixture; never execute")
  n=audit.Native(exe,catalog);rid=n.call("root","add",str(root),"--depth","32")["root_id"];sc,_,_,_=n.cycle(rid);sid=sc["session_id"]
  ids={}
  for name in ("Older.bat","Current.bat"):
    path=str(root/name);a=dict(display_name=name,kind="cli_tool",delivery_form="single_file",root_path=path,entrypoint=path)
    pre=n.call("asset","manual-preview",json.dumps(a));res=n.call("asset","create-manual",json.dumps(a|dict(expected_revision=pre["expected_revision"],digest=pre["digest"],confirm=True)));ids[name]=res["asset_id"]
  assert n.call("search")["total_assets"]==2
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
    elif m in ("assets.split_choices","assets.merge_choices","assets.component_choices","assets.relation_preview","assets.adjust_relation"):v=cli("asset",{"assets.split_choices":"split-choices","assets.merge_choices":"merge-choices","assets.component_choices":"component-choices","assets.relation_preview":"relation-preview","assets.adjust_relation":"adjust-relation"}[m],json.dumps(p))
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
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    library=page.get_by_role("region",name="项目库")
    library.locator(".pl-list button").filter(has_text="Older.bat").click()
    library.get_by_role("button",name="合并已登记的重复软件").click(timeout=30000)
    panel=library.get_by_label("合并已登记重复软件")
    expect(panel.get_by_role("button",name="预览合并主项")).to_have_count(0)
    panel.get_by_label("保留哪个软件主项").select_option(ids["Current.bat"])
    expect(panel.get_by_role("button",name="预览合并主项")).to_be_disabled()
    panel.get_by_role("radio",name="首选 Current.bat").check()
    panel.get_by_role("button",name="预览合并主项").click()
    conf=panel.get_by_label("正式合并预览");expect(conf).to_be_visible(timeout=15000);assert count("assets")==2 and count("deployments")==2
    conf.get_by_role("button",name="取消预览").click();assert count("assets")==2
    panel.get_by_role("button",name="预览合并主项").click()
    conf.get_by_role("button",name="确认合并为一个软件").click()
    expect(panel.get_by_role("status")).to_contain_text("已合并为一个主项",timeout=15000)
    assert count("assets")==1 and count("deployments")==2 and count("entrypoints")==2
    expect(library.locator(".pl-list button")).to_have_count(1,timeout=15000)
    expect(library.locator("details[data-location-id]")).to_have_count(2,timeout=15000)
    panel.get_by_role("button",name="关闭合并面板").click()
    library.get_by_role("button",name="拆分一个已登记位置").click()
    panel=library.get_by_label("拆分已登记部署")
    selected=n.query("select id from deployments where label='Current.bat'")[0][0]
    expect(panel.get_by_label("要拆出的部署")).to_be_visible()
    panel.get_by_label("要拆出的部署").select_option(selected)
    expect(panel.get_by_role("button",name="预览位置拆分")).to_be_disabled()
    panel.get_by_label("新软件名称").fill("Independent CLI")
    panel.get_by_role("radio",name="原软件首选 Older.bat").check()
    expect(panel.get_by_role("button",name="预览位置拆分")).to_be_disabled()
    panel.get_by_role("checkbox",name="我确认所有原软件资料保留在原主项，不复制到新主项").check()
    panel.get_by_role("button",name="预览位置拆分").click()
    conf=panel.get_by_label("正式拆分预览");expect(conf).to_be_visible(timeout=15000);assert count("assets")==1 and count("deployments")==2
    conf.get_by_role("button",name="取消拆分预览").click();assert count("assets")==1
    panel.get_by_role("button",name="预览位置拆分").click()
    conf.get_by_role("button",name="确认拆分为新软件").click()
    expect(panel.get_by_role("status")).to_contain_text("已建立一个新主项",timeout=15000)
    assert count("assets")==2 and count("deployments")==2 and count("entrypoints")==2
    expect(library.locator(".pl-list button")).to_have_count(2,timeout=15000)
    expect(library.locator("details[data-location-id]")).to_have_count(1,timeout=15000)
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    panel.get_by_role("button",name="撤销本次位置拆分").click()
    expect(library.locator(".pl-list button")).to_have_count(1,timeout=15000)
    assert count("assets")==1 and count("deployments")==2 and count("entrypoints")==2 and not remote
    print(json.dumps({"actual_chromium_cli_sqlite":True,"native_ipc_simulated":True,"selected_deployment_new_name_remaining_preferred_and_metadata_confirmation_required":True,"preview_cancel_unchanged":True,"split_2_assets_2_locations":True,"explicit_undo_1_asset_2_locations":True,"external_requests":0}))
    browser.close()

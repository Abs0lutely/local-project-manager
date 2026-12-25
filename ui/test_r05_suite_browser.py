"""Real Chromium React bundle + real compiled CLI/core/SQLite. ONLY native dialog/window IPC transport simulated.
Test never accesses real user roots. Every observed path is created below TemporaryDirectory."""
import base64,importlib.util,json,mimetypes,os,sqlite3,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
calls=[]
with tempfile.TemporaryDirectory(prefix="pandian-discovery-e2e-") as d:
  import sys
  q=Path(os.environ["PANDIAN_REPLAY"]);sys.path[:0]=[str(q/"pandian-m1-v53-qa/fixture-tests/helpers"),str(q/"pandian-m1-dev/corpus")]
  import audit,generate,v52_endpoints as b
  base=Path(d);catalog=base/"catalog";layout=os.environ.get("PANDIAN_R05_LAYOUT","en")
  root,fixture=b.exact_case(None,generate,base,layout,5,"fresh")
  n=audit.Native(exe,catalog);rid=n.call("root","add",str(root),"--depth","32")["root_id"];sc,_,_,_=n.cycle(rid);sid=sc["session_id"]
  parent=Path(fixture.expect["main"][0]["path"]).name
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
    elif m.startswith("product."):v=cli("product",m.split(".")[1],json.dumps(p))
    elif m.startswith("resource."):v=cli("resource",m.split(".")[1],json.dumps(p))
    elif m.startswith("environment."):v=cli("environment",m.split(".")[1],json.dumps(p))
    elif m in ("assets.manual_preview","assets.create_manual"):v=cli("asset","manual-preview" if m=="assets.manual_preview" else "create-manual",json.dumps(p))
    elif m=="review.pin_targets":v=cli("review","pin-targets",json.dumps(p))
    elif m in ("review.pin_preview","review.pin_apply"):v=cli("review",{"review.pin_preview":"pin-preview","review.pin_apply":"pin-apply"}[m],json.dumps(p))
    elif m=="assets.search":v=cli("search",p.get("query",""),"--page",str(p.get("page",1)),"--page-size",str(p.get("page_size",25)))
    elif m=="assets.get":v=cli("asset","show",p["asset_id"])
    elif m in ("assets.component_choices","assets.relation_preview","assets.adjust_relation"):v=cli("asset",{"assets.component_choices":"component-choices","assets.relation_preview":"relation-preview","assets.adjust_relation":"adjust-relation"}[m],json.dumps(p))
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
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
    discover.get_by_label("选择已保存扫描范围").select_option(rid)
    discover.get_by_label("扫描记录").select_option(sid)
    pane=discover.get_by_role("region",name="合集正式登记")
    pane.get_by_role("button",name="预览登记合集").click()
    confirm=pane.get_by_role("region",name="合集登记确认")
    expect(confirm).to_contain_text("4 个子项目",timeout=30000)
    confirm.get_by_role("button",name="确认登记合集和共享关系").click()
    expect(pane).to_contain_text("登记成功",timeout=30000)
    assert count("assets")==5 and count("shared_resources")==1 and count("environments")==1 and count("asset_relations")==12
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    expect(page.get_by_role("region",name="项目库")).to_contain_text("已登记 1 个主项")
    page.locator(".pl-list button").filter(has_text=parent).click()
    card=page.get_by_role("complementary",name="项目详情")
    details=card.get_by_role("region",name="正式合集和共享关系")
    expect(details).to_contain_text("utility-4")
    details.get_by_text("共享模型 shared.gguf · 4 个已确认引用",exact=True).click()
    expect(details).to_contain_text("反向查看使用项目")
    assert details.get_by_role("button",name="utility-1",exact=True).count()==1
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    details.get_by_role("button",name="utility-1",exact=True).click()
    expect(card).to_contain_text("所属合集")
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
    expect(pane).to_contain_text("登记成功")
    pane.get_by_role("button",name="撤销合集登记").click()
    expect(pane.get_by_role("button",name="预览登记合集")).to_be_enabled()
    assert count("assets")==0 and count("shared_resources")==0 and count("environments")==0 and count("asset_relations")==0 and not remote
    browser.close()
  print(json.dumps({"layout":layout,"actual_chromium_cli_sqlite":True,"one_main_four_children":True,"four_reverse_consumers":True,"atomic_undo":True,"zero_external_requests":not remote},ensure_ascii=False))

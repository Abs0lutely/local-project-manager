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
  base=Path(d);catalog=base/"catalog";layout=os.environ.get("PANDIAN_R02_LAYOUT","en")
  root,fixture=b.exact_case(None,generate,base,layout,2,"fresh")
  n=audit.Native(exe,catalog);rid=n.call("root","add",str(root),"--depth","32")["root_id"];sc,_,_,_=n.cycle(rid);sid=sc["session_id"]
  for kind in ("project","cli_tool"):
    args={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":kind,"include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
    plan=n.call("review","preview",json.dumps(args));n.call("review","apply",json.dumps(args|{"digest":plan["digest"],"confirm":True}))
  target=fixture.expect["relations"][0]["source"]
  parent=Path(fixture.expect["relations"][0]["target"]).name
  assert n.call("search")["total_assets"]==3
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
    discover.get_by_text("找不到要纠正的工具？在本轮已观察文件中找",exact=True).click()
    discover.get_by_role("textbox",name="查找本轮已观察的文件").fill("ffmpeg")
    discover.get_by_role("button",name="查找已观察文件").click()
    discover.get_by_role("button",name=target,exact=True).click()
    pane=discover.get_by_role("region",name="人工选择随附归属")
    pane.get_by_role("button",name="选择所属项目").click()
    select=pane.get_by_label("所属项目")
    expect(select.locator("option")).to_have_count(2)
    select.select_option(index=1)
    pane.get_by_role("button",name="预览随附归属").click()
    expect(pane.get_by_role("region",name="归属确认")).to_be_visible()
    pane.get_by_role("button",name="确认归入随附组件").click()
    try:expect(pane).to_contain_text("已保存人工归属",timeout=30000)
    except Exception:
      print("component_browser_failure",calls[-15:],count("assets"),count("asset_relations"),pane.all_inner_texts(),flush=True);raise
    assert count("assets")==4 and count("asset_relations")==1
    page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=False).click()
    page.locator(".pl-list button").filter(has_text=parent).click()
    card=page.get_by_role("complementary",name="项目详情")
    rel=card.get_by_role("region",name="正式随附关系")
    expect(rel).to_contain_text("ffmpeg.exe")
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    rel.get_by_role("button",name="解除随附归属").click()
    rel.get_by_role("button",name="确认解除归属").click()
    expect(rel).to_contain_text("归属已解除")
    assert count("assets")==4 and count("asset_relations")==0
    rel.get_by_role("button",name="撤销解除").click()
    expect(rel).to_contain_text("ffmpeg.exe")
    assert count("asset_relations")==1 and not remote
    browser.close()
  print(json.dumps({"layout":layout,"actual_chromium_cli_sqlite":True,"selection_explicit":True,"parent_child_display":True,"detach_undo":True,"zero_external_requests":not remote},ensure_ascii=False))

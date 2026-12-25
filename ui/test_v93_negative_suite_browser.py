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
  suite=root/fixture.expect["main"][0]["path"]
  bounded=os.environ.get("PANDIAN_V93_RELATION_BOUND")=="1"
  if bounded:
    import shutil
    resource=root/"00-shared-models";resource.mkdir()
    src=root/next(e["target"] for e in fixture.expect["relations"] if e["kind"]=="uses_resource")
    shutil.copyfile(src,resource/"extra.gguf")
    for i in range(520):
      d=root/f"00-project-{i:04d}";d.mkdir();(d/"pyproject.toml").write_text('[project]\nname="inert"');(d/"server.py").write_text("# inert never execute")
      (d/"settings.json").write_text('{"model":"../00-shared-models/extra.gguf"}')
  else:
    (suite/"README.md").write_text("These tools are not a suite distributed together. Shared purpose only. launch-all.cmd belongs to an individual tool." if layout=="en" else "这不是共同分发的合集，也没有总启动器。launch-all.cmd 是一个独立工具的入口。",encoding="utf-8")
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
    # Wait until the actual backend status is rendered, not merely initial loading.
    import time
    for _ in range(60):
      if "suite.status" in calls:break
      page.wait_for_timeout(100)
    assert "suite.status" in calls
    expect(discover.get_by_role("button",name="预览登记合集")).to_have_count(0)
    if bounded:
      discover.get_by_label("类型筛选").select_option("unknown")
      import re
      detail=discover.get_by_role("button",name=re.compile(re.escape(parent)+r".*合集关系未核实"))
      expect(detail).to_be_visible(timeout=30000)
      expect(discover.get_by_role("checkbox",name="选择 "+parent,exact=True)).to_be_disabled()
      detail.click()
      expect(discover.get_by_text("共同分发或成员关系的核验范围不完整。",exact=False)).to_be_visible()
      snap=json.loads(n.query("select summary_json from scan_sessions where id=?",(sid,))[0][0])
      assert snap["relation_evidence_v1"]["state"]=="partial" and snap["relation_evidence_v1"]["withheld"]>0
    else:
      for e in fixture.expect["relations"]:
        if e["kind"]=="parent_child":
          name=Path(e["source"]).name
          expect(discover.get_by_role("button",name=name+" 项目 · 建议项 · 独立候选（非已确认） · 待审",exact=True)).to_be_visible(timeout=30000)
    rows=n.query("select proposed_asset_json from discovery_candidates where scan_id=?",(sid,))
    assert len(rows)>=4 and all(json.loads(v[0]).get("owner") is None for v in rows)
    assert count("assets")==0 and count("asset_relations")==0 and not remote
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True);browser.close()
  print(json.dumps({"layout":layout,"actual_chromium_cli_sqlite":True,"no_false_suite_button":True,"four_independent_projects_visible":not bounded,"partial_relation_explanation_and_checkbox_disabled":bounded,"formal_assets":0,"relations":0,"zero_external_requests":not remote},ensure_ascii=False))

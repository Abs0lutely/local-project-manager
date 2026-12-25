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
  positive="便携 正控制" if layout=="zh" else "Portable positive"
  negative="来源 待判断" if layout=="zh" else "Ambiguous source"
  for name,doc in [(positive,"官方便携版，由发布方直接分发；解压后运行 Main.exe。" if layout=="zh" else "Official portable edition distributed directly by the publisher; unzip and run Main.exe."),(negative,"这不是官方便携版，发布方未确认；不要运行 Main.exe。" if layout=="zh" else "This is not an official portable edition from the publisher; do not run Main.exe.")]:
    p=root/name;p.mkdir();(p/"README.md").write_text(doc,encoding="utf8");(p/"Main.exe").write_bytes(b"MZ inert never execute")
  # Disclosure labels must distinguish unverified text from explicit disagreement.
  p=root/negative
  (p/"README.md").write_text("官方便携版，由发布方直接分发；解压后运行 Main.exe。" if layout=="zh" else "Official portable edition distributed directly by the publisher; unzip and run Main.exe.",encoding="utf8")
  (p/"README.side.md").write_text("这里记录了印刷日期。" if layout=="zh" else "Illustrations were printed last autumn.",encoding="utf8")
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
    import re
    expect(discover.get_by_role("button",name=re.compile(re.escape(negative)+r".*待审"))).to_be_visible(timeout=30000)
    discover.get_by_role("button",name=re.compile(re.escape(negative)+r".*待审")).click()
    expect(discover.get_by_text("来源说明存在歧义",exact=False)).to_be_visible(timeout=15000)
    discover.get_by_text("为什么保留待判断？查看本轮说明文件",exact=True).click()
    expect(discover.get_by_text("这并不等于两份文档互相矛盾",exact=False)).to_be_visible()
    expect(discover.get_by_text("README.side.md：其他文字，未用作来源证据",exact=True)).to_be_visible()
    expect(discover.get_by_text("README.md：文档声明为便携发行",exact=True)).to_be_visible()
    print(json.dumps({"verified_withheld_reason":True,"both_observed_labels":True,"layout":layout}),flush=True)
    assert count("assets")==0 and count("deployments")==0
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-unknown.png"),full_page=True)
    discover.get_by_role("button",name=re.compile(re.escape(positive)+r".*待审")).click()
    expect(discover.get_by_text("这里只确认这一条本地声明",exact=False)).to_be_visible(timeout=15000)
    expect(discover.get_by_text("本地说明：README.md",exact=False)).to_be_visible()
    expect(discover.get_by_text("对应入口：Main.exe",exact=False)).to_be_visible()
    page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
    discover.get_by_role("checkbox",name="选择 "+positive,exact=True).check()
    discover.get_by_role("button",name="登记所选（1）").click(timeout=15000)
    conf=discover.get_by_label("实际登记确认");expect(conf).to_contain_text("符合登记条件 1 条",timeout=15000)
    conf.get_by_role("button",name="取消",exact=True).click();assert count("assets")==0
    discover.get_by_role("button",name="登记所选（1）").click(timeout=15000)
    conf.get_by_role("button",name="确认登记",exact=True).click();expect(discover.get_by_label("审阅结果")).to_contain_text("成功 1 条",timeout=15000)
    assert count("assets")==1 and n.query("select delivery_form from deployments")==[("portable",)]
    assert n.query("select requires_review,is_preferred from entrypoints")==[(1,0)]
    assert count("asset_relations")==0 and not remote
    print(json.dumps({"layout":layout,"actual_chromium_cli_sqlite":True,"ambiguous_visible_and_unknown":True,"local_named_evidence_visible":True,"preview_cancel_zero_asset":True,"explicit_confirm_one_locked_entry":True,"zero_external_requests":not remote},ensure_ascii=False));browser.close()

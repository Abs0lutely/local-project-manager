"""Actual Chromium control flow with production CLI/SQLite; IPC only adapted."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("at03",Path(__file__).parents[1]/"qa/check-at-dis-03.py");a=importlib.util.module_from_spec(sp);sp.loader.exec_module(a)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v85-ui-") as tmp:
 n,root,folder,rid,marker=a.fixture(exe,Path(tmp),layout);ids={}
 for k,p in [("a",a.pack("a")),("b",a.pack("b","project","self_deployed",.90))]:ids[k]=a.import_pack(n,p)
 calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append((m,p))
  if m=="rules.personal_list":v=n.invoke("rules","personal-list")
  elif m=="rules.list":v=n.invoke("rules","list")
  elif m=="rules.activation_preview":v=n.invoke("rules","activation-preview",a.j(p))
  elif m=="rules.set_enabled":v=n.invoke("rules","set-enabled",a.j(p))
  elif m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",a.j(p))
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m=="discovery.prepare":
   assert p["root_ids"]==[rid]
   v=n.invoke("discovery","prepare",rid,"--confirm","--expected-revision",p["expected_revision"],"--single-root",a.j(p["single_root"]))
  elif m in ("discovery.run","discovery.status","discovery.cancel"):v=n.invoke("discovery",m.split(".")[1],p["task_id"])
  elif m.startswith("discovery."):v=n.invoke("discovery","query",a.j({"method":m,"params":p}))
  elif m=="roots.exclusions":v=n.invoke("root","exclusions",p["root_id"])
  elif m.startswith(("suite.","archive.","product.","resource.","environment.")):v=n.invoke(m.split(".")[0],m.split(".")[1],a.j(p))
  elif m=="git.scope":v=n.invoke("git","scope",a.j(p))
  else:raise AssertionError("unexpected "+m)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=browser.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/")
  page.get_by_role("button",name="识别规则",exact=True).click()
  rules=page.get_by_role("region",name="规则包管理")
  def row(k):return rules.locator("li").filter(has_text="fixture."+k)
  expect(row("a")).to_contain_text("禁用")
  row("a").get_by_role("button",name="预览启用").click()
  plan=rules.get_by_role("region",name="规则启停预览");expect(plan).to_contain_text("fixture.a")
  plan.get_by_role("button",name="取消启停").click()
  assert n.sql("select count(*) from recognition_rule_packs where is_enabled=1")==[(0,)]
  for k in ("a","b"):
   row(k).get_by_role("button",name="预览启用").click();expect(plan).to_contain_text("fixture."+k)
   plan.get_by_role("button",name="确认启用").click();expect(row(k)).to_contain_text("已启用")
  assert n.sql("select count(*) from recognition_rule_packs where is_enabled=1")==[(2,)] and not n.rows("scan_sessions")
  page.get_by_role("button",name="发现",exact=True).click()
  dis=page.get_by_role("region",name="发现中心");sel=dis.get_by_label("选择已保存扫描范围");expect(sel).to_be_enabled(timeout=15000);sel.select_option(rid)
  start=dis.get_by_role("button",name="开始只读扫描",exact=True);expect(start).to_be_enabled();start.click()
  expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
  dis.locator(".candidate-list button").filter(has_text=folder.name).click()
  conflict=dis.get_by_role("region",name="规则包冲突");expect(conflict).to_contain_text("fixture.a · 1.0.0");expect(conflict).to_contain_text("fixture.b · 1.0.0")
  expect(conflict).to_contain_text("未按导入顺序选择赢家")
  expect(dis.get_by_role("region",name="人工分类与身份复核")).to_contain_text("这不代表文件身份发生变化")
  expect(dis.get_by_role("region",name="人工分类与身份复核")).not_to_contain_text("原位置现在是不同对象")
  sid=n.sql("select id from scan_sessions")[0][0];a.check_conflict(n,sid,folder,rid)
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  page.get_by_role("button",name="识别规则",exact=True).click()
  row("b").get_by_role("button",name="预览禁用").click();expect(plan).to_contain_text("fixture.a")
  plan.get_by_role("button",name="确认禁用").click();expect(row("b")).to_contain_text("禁用")
  assert n.sql("select count(*) from recognition_rule_packs where is_enabled=1")==[(1,)]
  assert len(n.rows("scan_sessions"))==1 and not n.rows("assets") and not marker.exists() and not errors and not remote,(errors,remote)
  print(a.j({"layout":layout,"actual_browser_enable_cancel":True,"both_formally_enabled":True,"real_selected_scope_conflict":True,"both_evidence_visible":True,"disable_no_automatic_scan":True,"zero_external_requests":True,"no_execution":True}))
  browser.close()

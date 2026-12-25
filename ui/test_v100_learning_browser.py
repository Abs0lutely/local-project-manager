"""Actual Chrome + real local CLI/SQLite read-only learning card, original R02."""
import importlib.util,json,mimetypes,os,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("learning",Path(__file__).parents[1]/"qa/check-v100-learning.py")
v=importlib.util.module_from_spec(sp);sp.loader.exec_module(v)
exe=Path(os.environ["PANDIAN_LPM"]).absolute();replay=Path(os.environ["PANDIAN_REPLAY"]).absolute();v.load_helpers(replay)
layout=os.environ.get("PANDIAN_AT_LAYOUT","en");dist=Path(__file__).with_name("dist")
with tempfile.TemporaryDirectory(prefix="pd-v100-browser-") as temp:
 n,root,f,rid,sid,ids=v.setup(exe,replay,Path(temp),layout)
 a,b=(v.args(sid,ids,e) for e in f.expect["relations"]);one=v.confirmed(n,a)
 calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append((m,p))
  if m=="system.health":cli=["health"]
  elif m=="assets.search":cli=["search","--json-filter",v.j(p)]
  elif m=="scope.view":cli=["scope","view"]
  elif m=="scope.plan":cli=["scope","plan"]
  elif m=="roots.list":cli=["root","list"]
  elif m=="discovery.pending_segments":cli=["discovery","pending-segments"]
  elif m.startswith("discovery."):cli=["discovery","query",v.j({"method":m,"params":p})]
  elif m=="roots.exclusions":cli=["root","exclusions",p["root_id"]]
  elif m.startswith(("suite.","archive.","product.","resource.","environment.")):cli=[m.split(".")[0],m.split(".")[1],v.j(p)]
  elif m=="git.scope":cli=["git","scope",v.j(p)]
  else:raise AssertionError("unexpected call "+m)
  r=subprocess.run([exe,"--json","--data-dir",n.d,*cli],capture_output=True,text=True,timeout=30);result=json.loads(r.stdout)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":result["data"]} if result["ok"] else {"error":{"code":-32000,"message":result["error"]["message"],"data":{"internal_code":result["error"]["code"]}}})}
 with sync_playwright() as pw:
  browser=pw.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
  page=browser.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  def open_card():
   page.goto("https://pandian-ui.invalid/")
   page.get_by_role("button",name="发现",exact=True).click()
   dis=page.get_by_role("region",name="发现中心");sel=dis.get_by_label("选择已保存扫描范围");expect(sel).to_be_enabled(timeout=15000);sel.select_option(rid)
   sessions=dis.get_by_label("扫描记录");expect(sessions.locator(f'option[value="{sid}"]')).to_have_count(1,timeout=15000);sessions.select_option(sid)
   area=dis.get_by_role("region",name="待判断优先问题");expect(area).to_be_visible(timeout=15000);area.get_by_role("button",name="查看优先问题").click()
   card=area.get_by_role("region",name="人工纠正学习建议");card.get_by_role("button",name="查看学习建议").click()
   return card
  before=v.snap(n);card=open_card();expect(card).to_contain_text("当前连续同类有效纠正为 1 次",timeout=15000);assert v.snap(n)==before
  two=v.confirmed(n,b);before=v.snap(n);card=open_card()
  rule=card.get_by_role("article",name="可审核的学习建议");expect(rule).to_contain_text("本次有 2 次不同父项目、不同子工具",timeout=15000)
  expect(rule).to_contain_text("tools/ffmpeg.exe");expect(rule).to_contain_text("server.py")
  for edge in f.expect["relations"]:expect(rule).to_contain_text(edge["source"])
  expect(rule).to_contain_text("另一个同名工具仍可能独立使用")
  expect(rule).to_contain_text("当前没有生成可执行规则")
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  card.get_by_role("button",name="暂时忽略这条建议").click();expect(rule).to_have_count(0);expect(card).to_contain_text("未保存任何设置或规则")
  card.get_by_role("button",name="恢复本次学习建议").click();expect(rule).to_be_visible();assert v.snap(n)==before
  v.undo(n,two);before=v.snap(n);card=open_card();expect(card).to_contain_text("尚不足两次");assert v.snap(n)==before
  assert not errors and not remote and not any(m in ("rules.set_enabled","rules.import_pack","assets.adjust_relation","review.apply") for m,p in calls)
  assert n.query("select count(*) from recognition_rule_packs")==[(0,)]
  print(v.j({"layout":layout,"true_chromium_and_production_cli":True,"one_not_sufficient":True,"two_distinct_confirmed_details":True,"local_ignore_restore_zero_writes":True,"actual_undo_disappears":True,"no_rule_or_owner_write_by_ui":True}));browser.close()

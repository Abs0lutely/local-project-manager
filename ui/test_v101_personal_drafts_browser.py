"""Actual Chrome + production CLI/SQLite V101 personal disabled draft."""
import importlib.util,json,mimetypes,os,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("learning",Path(__file__).parents[1]/"qa/check-v101-personal-drafts.py")
v=importlib.util.module_from_spec(sp);sp.loader.exec_module(v)
exe=Path(os.environ["PANDIAN_LPM"]).absolute();replay=Path(os.environ["PANDIAN_REPLAY"]).absolute();v.load_helpers(replay)
layout=os.environ.get("PANDIAN_AT_LAYOUT","en");dist=Path(__file__).with_name("dist")
with tempfile.TemporaryDirectory(prefix="pd-v100-browser-") as temp:
 n,root,f,rid,sid,ids,names,suggestion=v.setup(exe,replay,Path(temp),layout)
 calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append((m,p))
  if m=="system.health":cli=["health"]
  elif m=="rules.list":cli=["rules","list"]
  elif m=="rules.personal_list":cli=["rules","personal-list"]
  elif m.startswith("rules.personal_"):cli=["rules",m.split(".")[1].replace("_","-"),v.j(p)]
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
  before=v.v.snap(n);card=open_card()
  rule=card.get_by_role("article",name="可审核的学习建议");expect(rule).to_contain_text("本次有 2 次不同父项目、不同子工具",timeout=15000)
  draft=rule.get_by_role("region",name="创建个人禁用草案");draft.get_by_role("button",name="预览个人规则草案").click()
  simulation=draft.get_by_role("region",name="个人草案只读模拟");expect(simulation).to_contain_text("已人工确认的样本：2",timeout=15000)
  expect(simulation).to_contain_text("结构匹配，归属未知：1");expect(simulation).to_contain_text("人工决定保护：1");expect(simulation).to_contain_text("存在冲突，不能推定归属：1")
  expect(simulation).to_contain_text("结构不同，不适用：1");expect(simulation).to_contain_text(names[0]);expect(simulation).to_contain_text(names[1])
  assert v.v.snap(n)==before
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-preview.png"),full_page=True)
  draft.get_by_role("button",name="取消草案预览").click();expect(simulation).to_have_count(0);assert v.v.snap(n)==before
  draft.get_by_role("button",name="预览个人规则草案").click();expect(simulation).to_be_visible(timeout=15000)
  draft.get_by_role("button",name="确认保存为禁用草案").click()
  page.wait_for_function("true")
  # Core write was real; wait until the next screen can read saved draft.
  page.get_by_role("button",name="识别规则",exact=True).click()
  area=page.get_by_role("region",name="个人禁用草案");expect(area).to_contain_text("已保存 · 禁用",timeout=15000)
  assert n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",0)]
  after=v.v.snap(n);v.assert_only(before,after,{"recognition_rule_packs","operation_journal","catalog_meta"})
  expect(area.get_by_role("button",name="暂不支持自动归属")).to_be_disabled()
  area.get_by_role("button",name="重新查看只读模拟").click()
  sim=area.get_by_role("region",name="个人草案只读模拟");expect(sim).to_contain_text("结构匹配，归属未知：1",timeout=15000);assert v.v.snap(n)==after
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-saved.png"),full_page=True)
  area.get_by_role("button",name="预览撤回草案").click();wp=area.get_by_role("region",name="撤回个人草案确认");expect(wp).to_be_visible(timeout=15000)
  wp.get_by_role("button",name="取消撤回").click();expect(wp).to_have_count(0);assert v.v.snap(n)==after
  area.get_by_role("button",name="预览撤回草案").click();expect(wp).to_be_visible(timeout=15000)
  wp.get_by_role("button",name="确认撤回个人草案").click();expect(area).to_contain_text("已撤回（保留历史）",timeout=15000)
  v.assert_only(after,v.v.snap(n),{"operation_journal","catalog_meta"})
  expect(area.get_by_role("button",name="重新查看只读模拟")).to_be_disabled()
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert not errors and not remote and not any(m in ("rules.set_enabled","rules.import_pack","assets.adjust_relation","review.apply") for m,p in calls),(errors,remote)
  assert n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",0)]
  print(v.j({"layout":layout,"true_chromium_and_production_cli":True,"dry_simulation_unknown_lock_conflict_display":True,"cancel_preview_zero_writes":True,"explicit_disabled_save":True,"saved_view_and_recheck":True,"cancel_withdraw_zero_writes":True,"actual_withdraw_preserves_disabled_record":True,"actual_t3_execution":False}));browser.close()

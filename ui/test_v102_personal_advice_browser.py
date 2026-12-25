"""Actual Chrome + production CLI/SQLite V102 active personal advice."""
import importlib.util,json,mimetypes,os,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("learning",Path(__file__).parents[1]/"qa/check-v102-personal-advice.py")
v=importlib.util.module_from_spec(sp);sp.loader.exec_module(v)
exe=Path(os.environ["PANDIAN_LPM"]).absolute();replay=Path(os.environ["PANDIAN_REPLAY"]).absolute();v.v.load_helpers(replay)
layout=os.environ.get("PANDIAN_AT_LAYOUT","en");dist=Path(__file__).with_name("dist")
with tempfile.TemporaryDirectory(prefix="pd-v100-browser-") as temp:
 n,root,f,rid,sid,ids,names,aid=v.setup(exe,replay,Path(temp),layout)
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
  elif m=="discovery.prepare":
   assert p["root_ids"]==[rid] and p["confirm"] is True
   cli=["discovery","prepare",rid,"--confirm","--expected-revision",str(p["expected_revision"]),"--single-root",v.j(p["single_root"])]
  elif m in ("discovery.run","discovery.status","discovery.cancel"):cli=["discovery",m.split(".")[1],p["task_id"]]
  elif m=="assets.component_choices":cli=["asset","component-choices",v.j(p)]
  elif m=="assets.relation_preview":cli=["asset","relation-preview",v.j(p)]
  elif m=="assets.adjust_relation":cli=["asset","adjust-relation",v.j(p)]
  elif m=="review.undo_batch":cli=["review","undo",v.j(p)]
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
  page.goto("https://pandian-ui.invalid/")
  page.get_by_role("button",name="识别规则",exact=True).click()
  area=page.get_by_role("region",name="个人禁用草案");expect(area).to_contain_text("已保存 · 禁用",timeout=15000)
  before=v.u.snap(n);area.get_by_role("button",name="预览启用待审建议").click()
  plan=area.get_by_role("region",name="个人待审建议启停确认");expect(plan).to_contain_text("结构匹配，归属未知：1",timeout=15000)
  plan.get_by_role("button",name="取消启停个人建议").click();expect(plan).to_have_count(0);assert v.u.snap(n)==before
  area.get_by_role("button",name="预览启用待审建议").click();expect(plan).to_be_visible(timeout=15000)
  plan.get_by_role("button",name="确认启用待审建议").click();expect(area).to_contain_text("已启用 · 仅待审建议",timeout=15000)
  assert n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",1)]
  v.v.assert_only(before,v.u.snap(n),{"recognition_rule_packs","operation_journal","catalog_meta"})
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-enabled.png"),full_page=True)
  def scan_ui():
   page.get_by_role("button",name="发现",exact=True).click()
   dis=page.get_by_role("region",name="发现中心");sel=dis.get_by_label("选择已保存扫描范围");expect(sel).to_be_enabled(timeout=15000);sel.select_option(rid)
   start=dis.get_by_role("button",name="开始只读扫描",exact=True);expect(start).to_be_enabled(timeout=15000);start.click()
   expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
   latest=n.query("select last_baseline_scan_id from scan_roots where id=?",(rid,))[0][0]
   sessions=dis.get_by_label("扫描记录");expect(sessions.locator(f'option[value="{latest}"]')).to_have_count(1,timeout=15000);sessions.select_option(latest)
   side=dis.get_by_role("region",name="本轮个人归属建议");expect(side).to_be_visible(timeout=15000)
   if side.get_by_role("button",name="查看本轮个人建议").is_visible():side.get_by_role("button",name="查看本轮个人建议").click()
   return side
  before=v.protected(n);side=scan_ui()
  expect(side).to_contain_text("原确认样本 2 例 · 待审 1 项",timeout=30000)
  expect(side).to_contain_text("人工决定保护：1");expect(side).to_contain_text("已有证据冲突，不推定归属：1")
  expect(side).to_contain_text("不同结构，不适用：1");assert v.protected(n)==before
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-advice.png"),full_page=True)
  row=side.locator("article").filter(has_text=names[0]+"/tools/ffmpeg.exe");expect(row).to_contain_text("实际归属仍未知")
  row.get_by_role("button",name="核对这个配套归属建议").click()
  choice=row.get_by_role("region",name="人工选择随附归属");expect(choice).to_be_visible()
  choice.get_by_role("button",name="选择所属项目").click();sel=choice.get_by_label("所属项目");expect(sel).to_be_enabled(timeout=15000)
  expect(sel).to_have_value("");sel.select_option(ids[names[0]][1])
  choice.get_by_role("button",name="预览随附归属").click()
  confirm=choice.get_by_role("region",name="归属确认");expect(confirm).to_contain_text(names[0]);assert v.protected(n)==before
  confirm.get_by_role("button",name="取消",exact=True).click();expect(confirm).to_have_count(0);assert v.protected(n)==before
  choice.get_by_role("button",name="预览随附归属").click();expect(confirm).to_be_visible(timeout=15000)
  confirm.get_by_role("button",name="确认归入随附组件").click();expect(choice).to_contain_text("已保存人工归属",timeout=15000)
  assert n.query("select count(*) from asset_relations")==[(3,)]
  after=v.protected(n)
  page.get_by_role("button",name="识别规则",exact=True).click();expect(area).to_contain_text("已启用 · 仅待审建议",timeout=15000)
  area.get_by_role("button",name="预览禁用待审建议").click();expect(plan).to_be_visible(timeout=15000)
  plan.get_by_role("button",name="确认禁用待审建议").click();expect(area).to_contain_text("已保存 · 禁用",timeout=15000)
  assert v.protected(n)==after and n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",0)]
  side=scan_ui();expect(side).to_contain_text("没有启用个人待审建议",timeout=30000);assert v.protected(n)==after
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert not errors and not remote and not any(m in ("rules.set_enabled","rules.import_pack","review.apply") for m,p in calls),(errors,remote)
  assert sum(m=="assets.adjust_relation" for m,p in calls)==1 and sum(m=="discovery.run" for m,p in calls)==2
  print(v.j({"layout":layout,"true_chromium_and_production_cli":True,"enable_preview_cancel_zero_writes":True,"actual_enabled_then_explicit_selected_scan":True,"one_pending_with_locks_conflict":True,"explicit_parent_selection_and_cancel":True,"actual_v76_manual_confirmation_only":True,"disabled_rescan_zero_advice_preserves_ledger":True}));browser.close()

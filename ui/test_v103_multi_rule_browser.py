"""Actual Chrome + production CLI/SQLite V103 multiple independent rules and T2 coexist."""
import importlib.util,json,mimetypes,os,subprocess,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("learning",Path(__file__).parents[1]/"qa/check-v103-multi-rule.py")
m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m);v=m.v
exe=Path(os.environ["PANDIAN_LPM"]).absolute();replay=Path(os.environ["PANDIAN_REPLAY"]).absolute();v.v.load_helpers(replay)
layout=os.environ.get("PANDIAN_AT_LAYOUT","en");dist=Path(__file__).with_name("dist")
with tempfile.TemporaryDirectory(prefix="pd-v100-browser-") as temp:
 base=Path(temp);n,root,f,rid,sid,ids,names,aid=v.setup(exe,replay,base,layout)
 v.toggle(n,aid,rid,sid,True);root2,f2,rid2,sid2,ids2,name2,aid2=m.second(n,replay,base/'second-real-scope',layout)
 xid=m.external(n,base,'browser-external')
 for folder in (root,root2):
  workshop=folder/('BrowserExternal' if layout=='en' else '外部识别测试');workshop.mkdir();(workshop/'Marker.fixture').write_text('inert');(workshop/'pyproject.toml').write_text('[project]\nname="fixture"\nversion="1.0"\n');(workshop/'server.py').write_text('# inert\n');(workshop/'Launch.exe').write_bytes((root/f.expect['relations'][0]['source']).read_bytes())
 target=[rid2]
 calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append((m,p))
  if m=="system.health":cli=["health"]
  elif m=="rules.list":cli=["rules","list"]
  elif m=="rules.personal_list":cli=["rules","personal-list"]
  elif m in ("rules.activation_preview","rules.set_enabled"):cli=["rules",m.split(".")[1].replace("_","-"),v.j(p)]
  elif m.startswith("rules.personal_"):cli=["rules",m.split(".")[1].replace("_","-"),v.j(p)]
  elif m=="assets.search":cli=["search","--json-filter",v.j(p)]
  elif m=="scope.view":cli=["scope","view"]
  elif m=="scope.plan":cli=["scope","plan"]
  elif m=="roots.list":cli=["root","list"]
  elif m=="discovery.pending_segments":cli=["discovery","pending-segments"]
  elif m=="discovery.prepare":
   assert p["root_ids"]==[target[0]] and p["confirm"] is True
   cli=["discovery","prepare",target[0],"--confirm","--expected-revision",str(p["expected_revision"]),"--single-root",v.j(p["single_root"])]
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
  second=area.locator("article").filter(has_text=str(root2));expect(second).to_have_count(1)
  before=v.u.snap(n);second.get_by_role("button",name="预览启用待审建议").click()
  plan=second.get_by_role("region",name="个人待审建议启停确认");expect(plan).to_contain_text("当前启用的个人建议 1 条",timeout=15000)
  plan.get_by_role("button",name="取消启停个人建议").click();expect(plan).to_have_count(0);assert v.u.snap(n)==before
  second.get_by_role("button",name="预览启用待审建议").click();expect(plan).to_be_visible(timeout=15000)
  plan.get_by_role("button",name="确认启用待审建议").click();expect(second).to_contain_text("已启用 · 仅待审建议",timeout=15000)
  rule_area=page.get_by_role("region",name="规则包管理");ext=rule_area.get_by_role("listitem").filter(has_text="fixture.browser-external");expect(ext).to_have_count(1)
  ext.get_by_role("button",name="预览启用",exact=True).click();ep=rule_area.get_by_role("region",name="规则启停预览");expect(ep).to_be_visible(timeout=15000)
  ep.get_by_role("button",name="确认启用",exact=True).click();expect(ext).to_contain_text("已启用",timeout=15000)
  assert n.query("select source_type,count(*) from recognition_rule_packs where is_enabled=1 group by source_type order by source_type")==[("imported",1),("personal",2)]
  v.v.assert_only(before,v.u.snap(n),{"recognition_rule_packs","operation_journal","catalog_meta"})
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-enabled.png"),full_page=True)
  def scan_ui(which):
   target[0]=which;page.get_by_role("button",name="发现",exact=True).click()
   dis=page.get_by_role("region",name="发现中心");sel=dis.get_by_label("选择已保存扫描范围");expect(sel).to_be_enabled(timeout=15000);sel.select_option(which)
   start=dis.get_by_role("button",name="开始只读扫描",exact=True);expect(start).to_be_enabled(timeout=15000);start.click()
   expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
   latest=n.query("select last_baseline_scan_id from scan_roots where id=?",(which,))[0][0];sessions=dis.get_by_label("扫描记录");expect(sessions.locator(f'option[value="{latest}"]')).to_have_count(1,timeout=15000);sessions.select_option(latest)
   side=dis.get_by_role("region",name="本轮个人归属建议");expect(side).to_be_visible(timeout=15000)
   if side.get_by_role("button",name="查看本轮个人建议").is_visible():side.get_by_role("button",name="查看本轮个人建议").click()
   return side,latest
  before=v.protected(n);side,s2=scan_ui(rid2)
  expect(side).to_contain_text("当前范围启用 1 条（共 2 条启用个人规则）",timeout=30000);expect(side).to_contain_text("其他范围，不读取");expect(side).to_contain_text("待审 1 项");expect(side).to_contain_text("建议来源 1 条")
  assert v.protected(n)==before
  row=n.query("select json_extract(proposed_asset_json,'$.kind') from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(s2,workshop.name));assert row==[("package",)]
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-multi-advice.png"),full_page=True)
  page.get_by_role("button",name="识别规则",exact=True).click();expect(area).to_contain_text("已启用 · 仅待审建议",timeout=15000)
  first=area.locator("article").filter(has_text=str(root));expect(first).to_have_count(1);first.get_by_role("button",name="预览禁用待审建议").click();p=first.get_by_role("region",name="个人待审建议启停确认");expect(p).to_contain_text("当前启用的个人建议 2 条",timeout=15000);p.get_by_role("button",name="确认禁用待审建议").click();expect(first).to_contain_text("已保存 · 禁用",timeout=15000)
  assert n.query("select is_enabled from recognition_rule_packs where id=?",(aid2,))==[(1,)]
  side,s1=scan_ui(rid);expect(side).to_contain_text("不是已启用建议的物理范围",timeout=30000);assert v.protected(n)==before
  side,s2=scan_ui(rid2);expect(side).to_contain_text("当前范围启用 1 条（共 1 条启用个人规则）",timeout=30000);expect(side).to_contain_text("待审 1 项");assert v.protected(n)==before
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert not errors and not remote,(errors,remote)
  assert sum(m=="rules.personal_advice_apply" for m,p in calls)==2 and sum(m=="rules.set_enabled" for m,p in calls)==1 and sum(m=="discovery.run" for m,p in calls)==3 and not any(m in ("assets.adjust_relation","review.apply") for m,p in calls)
  print(v.j({"layout":layout,"true_chromium_and_production_cli":True,"two_actual_personal_one_T2_enabled":True,"cancel_preview_zero_writes":True,"real_scope_source_and_other_scope_visible":True,"classification_axis_package_unchanged":True,"single_disable_preserves_other_rule_and_scope":True,"three_explicit_single_scans_no_formal_write":True}));browser.close()

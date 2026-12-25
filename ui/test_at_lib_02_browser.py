"""Actual Chromium + production Rust CLI/SQLite, native IPC/chooser stand-in only.
All 40 candidate rows from actual recognition of inert files, not SQL fixture injection."""
import importlib.util,json,mimetypes,os,tempfile,shutil
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("atlib02",Path(__file__).parents[1]/"qa/check-at-lib-02.py")
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-lib02-browser-") as t:
 base=Path(t);n,root,rid,sid,pages,manual,recs,marker=m.fixture(exe,base,layout)
 before=n.candidate_rows(sid);target={manual}|recs;remote=[];errors=[];calls=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append((method,p))
  if method=="system.health":v=n.invoke("health")
  elif method=="roots.list":v=n.invoke("root","list")
  elif method=="scope.view":v=n.invoke("scope","view")
  elif method=="scope.plan":v=n.invoke("scope","plan")
  elif method=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif method=="assets.search":v=n.invoke("search",p.get("query",""),"--page",p.get("page",1),"--page-size",p.get("page_size",25))
  elif method=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif method=="roots.exclusions":v=n.invoke("root","exclusions",p["root_id"])
  elif method.startswith("discovery."):v=n.invoke("discovery","query",m.j({"method":method,"params":p}))
  elif method.startswith("review."):
   action={"review.preview":"preview","review.apply":"apply","review.undo_batch":"undo"}[method];v=n.invoke("review",action,m.j(p))
  elif method.startswith(("suite.","archive.","product.","resource.","environment.")):v=n.invoke(method.split(".")[0],method.split(".")[1],m.j(p))
  elif method=="git.scope":v=n.invoke("git","scope",m.j(p))
  else:raise AssertionError("Unexpected method "+method)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=browser.new_page(viewport={"width":1366,"height":900})
  page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  dis=page.get_by_role("region",name="发现中心")
  def open_session():
   page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
   selector=dis.get_by_label("选择已保存扫描范围");expect(selector).to_be_enabled();selector.select_option(rid)
   sess=dis.get_by_label("扫描记录");expect(sess).to_be_visible();sess.select_option(sid)
  page.goto("https://pandian-ui.invalid/");open_session()
  expect(dis).to_contain_text("匹配 40 条",timeout=20000);dis.get_by_label("每页条数").select_option("20")
  expect(dis.locator(".candidate-list input")).to_have_count(20)
  expect(dis.get_by_label("选择作用域")).to_contain_text("当前页推荐 0 条")
  manual_name=pages[0]["items"][0]["display_name"]
  dis.get_by_role("checkbox",name="选择 "+manual_name,exact=True).check()
  expect(dis.get_by_role("button",name="登记所选（1）")).to_be_enabled(timeout=15000)
  # Page-1 current-page recommendation disabled, prior manual selection remains exact.
  expect(dis.get_by_role("button",name="本页推荐",exact=True)).to_be_disabled()
  dis.get_by_role("button",name="下一页",exact=True).click()
  expect(dis.get_by_label("选择作用域")).to_contain_text("当前页推荐 15 条")
  expect(dis).to_contain_text("第 2 页")
  chooser=dis.get_by_role("button",name="筛选内推荐",exact=True)
  messages=[]
  def dismiss(d):messages.append(d.message);d.dismiss()
  def agree(d):messages.append(d.message);d.accept()
  page.once("dialog",dismiss);chooser.click()
  expect(dis.get_by_role("button",name="登记所选（1）")).to_be_enabled()
  assert n.rows("assets")==[] and n.candidate_rows(sid)==before
  page.once("dialog",agree);chooser.click()
  expect(dis.get_by_role("button",name="登记所选（16）")).to_be_enabled(timeout=15000)
  expect(dis.locator(".candidate-list input:checked")).to_have_count(15)
  expect(dis.get_by_label("选择作用域")).to_contain_text("本次自动加入 15 条")
  assert all("15 条推荐候选" in text for text in messages)
  # One hand pick survives returning to page 1 and a temporary navigation away.
  dis.get_by_role("button",name="上一页",exact=True).click()
  expect(dis.get_by_role("checkbox",name="选择 "+manual_name,exact=True)).to_be_checked()
  assert dis.locator(".candidate-list input:checked").count()==1
  page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=True).click()
  page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
  expect(dis.get_by_role("button",name="登记所选（16）")).to_be_enabled()
  dis.get_by_role("button",name="登记所选（16）").click()
  confirm=dis.get_by_role("complementary",name="实际登记确认")
  expect(confirm).to_contain_text("符合登记条件 16 条")
  confirm.get_by_role("button",name="取消",exact=True).click()
  expect(confirm).to_have_count(0);assert n.rows("assets")==[] and n.candidate_rows(sid)==before
  dis.get_by_role("button",name="登记所选（16）").click()
  expect(confirm).to_contain_text("选中 16 条")
  if os.environ.get("PANDIAN_AT_PARTIAL")=="1":
   old=root/json.loads(n.sql("select proposed_asset_json from discovery_candidates where id=?",(manual,))[0][0])["path"]
   moved=base/"old-inert-manual";old.rename(moved);shutil.copytree(moved,old)
   confirm.get_by_role("button",name="确认登记",exact=True).click()
   expect(dis).to_contain_text("成功 15 条，失败 1 条",timeout=30000)
   expect(dis).to_contain_text("匹配 25 条")
   expect(dis.get_by_role("button",name="登记所选（1）")).to_be_enabled()
   expect(dis.get_by_role("checkbox",name="选择 "+manual_name,exact=True)).to_be_checked()
   m.assert_after(n,rid,sid,recs,before,root)
   page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
   page.once("dialog",agree);dis.get_by_role("button",name="撤销该批次").click()
   expect(dis).to_contain_text("已撤销本次审阅：15条。",timeout=30000)
   expect(dis).to_contain_text("匹配 40 条")
   assert n.candidate_rows(sid)==before and n.rows("assets")==[] and not errors and not remote and not marker.exists()
   print(m.j({"layout":layout,"actual_browser_partial_identity_failure":True,"success":15,"failed_still_explicitly_selected":1,"remaining_pending":25,"undo_only15":True,"zero_execution":True}))
   browser.close();raise SystemExit(0)
  confirm.get_by_role("button",name="确认登记",exact=True).click()
  expect(dis).to_contain_text("成功 16 条，失败 0 条",timeout=30000)
  expect(dis).to_contain_text("匹配 24 条")
  m.assert_after(n,rid,sid,target,before,root)
  # Inspect accepted history separately from the 24 still waiting.
  dis.get_by_label("审阅状态").select_option("accepted");expect(dis).to_contain_text("匹配 16 条")
  dis.get_by_label("审阅状态").select_option("open");expect(dis).to_contain_text("匹配 24 条")
  page.once("dialog",agree);dis.get_by_role("button",name="撤销该批次").click()
  expect(dis).to_contain_text("已撤销本次审阅：16条。",timeout=30000)
  expect(dis).to_contain_text("匹配 40 条")
  assert n.rows("assets")==[] and n.candidate_rows(sid)==before
  # Additional filter-outside negative/positive: preserve prior explicit manual
  # while switching to recommendation-only filter; the automatic set is exact.
  dis.get_by_role("checkbox",name="选择 "+manual_name,exact=True).check()
  expect(dis.get_by_role("button",name="登记所选（1）")).to_be_enabled()
  dis.get_by_label("判断等级").select_option("auto_recommended")
  expect(dis).to_contain_text("匹配 15 条")
  expect(dis.get_by_label("选择作用域")).to_contain_text("其中筛选外 1 条")
  page.once("dialog",agree);chooser.click()
  expect(dis.get_by_role("button",name="登记所选（16）")).to_be_enabled(timeout=15000)
  dis.get_by_role("button",name="登记所选（16）").click()
  expect(confirm).to_contain_text("符合登记条件 16 条")
  confirm.get_by_role("button",name="确认登记",exact=True).click()
  expect(dis).to_contain_text("成功 16 条，失败 0 条",timeout=30000)
  dis.get_by_label("判断等级").select_option("");expect(dis).to_contain_text("匹配 24 条")
  m.assert_after(n,rid,sid,target,before,root)
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  page.reload();open_session()
  expect(dis).to_contain_text("匹配 24 条",timeout=20000)
  m.assert_after(n,rid,sid,target,before,root)
  # Project library independent count and no accidental extra writes.
  page.get_by_role("navigation",name="主要功能").get_by_role("button",name="项目库",exact=True).click()
  expect(page.get_by_role("region",name="项目库")).to_contain_text("已登记 16 个主项")
  applies=[x[1] for x in calls if x[0]=="review.apply"]
  assert len(applies)==2 and all(x["confirm"] and x["selection"]["include_ids"]==[manual] and x["selection"]["recommended_union"] and x["selection"]["manual_across_filter"] for x in applies)
  assert applies[-1]["selection"]["filter"]["tier"]=="auto_recommended"
  assert not errors and not remote and not marker.exists(),(errors,remote)
  print(m.j({"layout":layout,"actual_chromium_cli_sqlite":True,"real_scanner_candidates":40,"page_size":20,"page1_recommended":0,"page2_recommended":15,"manual_cross_page_and_tab_kept":True,"bulk_confirmation_cancel_no_mutation":True,"preview_cancel_no_mutation":True,"accepted":16,"remaining_pending":24,"manual_outside_filter_kept":True,"undo16_exact_then_reapply":True,"reopen_same_persistent_drafts":True,"library_main_count":16,"zero_external_requests":True,"zero_candidate_execution":True}))
  browser.close()

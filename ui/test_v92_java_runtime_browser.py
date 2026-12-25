"""Actual built UI in Chromium talking to actual production CLI on inert
portable engineering fixtures; never runs launcher or Java libraries."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("test",Path(__file__).parents[1]/"qa/check-v92-java-ledger.py");at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v92-ui-") as tmp:
 n,root,paths,rid,sid,pack,aid=at.fixture(exe,Path(tmp),layout);before=at.protected(n);empty=at.relationships(n);calls=[];remote=[];errors=[]
 name=n.call("asset","show",aid)["display_name"]
 def handle(_s,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",at.j(p))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m=="views.list":v=n.invoke("views","list")
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m.startswith("discovery."):v=n.invoke("discovery","query",at.j({"method":m,"params":p}))
  elif m.startswith("java_runtime."):v=n.invoke("java-runtime",m.split(".")[1],at.j(p))
  elif m=="review.undo_batch":v=n.invoke("review","undo",at.j(p))
  else:raise AssertionError("Unexpected "+m)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  chrome=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=chrome.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle);page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/");page.get_by_role("button",name="发现",exact=True).click()
  region=page.locator('details[aria-label="随附Java运行时线索"]');
  if region.get_attribute("open") is None:region.locator("summary").first.click()
  query=region.get_by_role("button",name="核对随附 Java 运行时")
  expect(query).to_be_disabled();region.get_by_label("随附Java核对范围",exact=True).select_option(rid);query.click()
  expect(region).to_contain_text("标准结构线索 6 条")
  card=region.locator("article").filter(has_text=str(paths["plain"]["root"]).replace("\\","/")+" → ");expect(card).to_have_count(1)
  b=card.get_by_role("button",name="预览关联此随附 Java 环境");expect(b).to_be_enabled();b.click()
  confirm=region.get_by_role("region",name="随附Java确认");expect(confirm).to_contain_text(name);expect(confirm).to_contain_text("实际启动器选择仍未知")
  rev=n.rev();confirm.get_by_role("button",name="取消预览").click();assert n.rev()==rev and at.relationships(n)==empty
  b.click();confirm.get_by_role("button",name="确认登记随附 Java 环境").click()
  expect(region).to_contain_text("已登记随附 Java 环境关系，主项未增加")
  at.check(n,aid,1);pair=at.relationships(n)
  page.get_by_role("button",name="项目库",exact=True).click();lib=page.get_by_role("region",name="项目库");expect(lib).to_contain_text("已登记 1 个主项",timeout=15000)
  lib.locator(".pl-list .pl-row").filter(has_text=name).click();detail=lib.get_by_role("region",name="已确认随附Java环境");expect(detail).to_contain_text("随附 Java 环境")
  detail.locator("summary").click();expect(detail).to_contain_text("实际启动器选择及运行未核实")
  detail.get_by_role("button",name="从环境反查所属应用").click();reverse=detail.get_by_role("region",name="随附Java反查");expect(reverse).to_contain_text(name);expect(reverse).to_contain_text(str(paths["plain"]["root"]).replace("\\","/"));page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  detail.get_by_role("button",name="预览解除随附关系").click()
  confirm=detail.get_by_role("region",name="解除随附Java确认");expect(confirm).to_contain_text("不删除实际文件")
  confirm.get_by_role("button",name="取消解除").click();assert at.relationships(n)==pair
  detail.get_by_role("button",name="预览解除随附关系").click();confirm.get_by_role("button",name="确认解除随附关系").click()
  expect(detail).to_contain_text("已解除关系");assert at.relationships(n)==empty
  detail.get_by_role("button",name="撤销解除随附关系").click();expect(detail.locator("summary")).to_have_count(1)
  assert at.relationships(n)==pair and at.protected(n)==before and not remote and not errors,(remote,errors)
  assert calls.count("java_runtime.apply")==2 and calls.count("review.undo_batch")==1 and not any(m in calls for m in ("discovery.scan","discovery.prepare","discovery.run"))
  print(at.j({"layout":layout,"actual_browser":True,"actual_cli":True,"initial_explicit_scope":True,"structure_conflicts_visible":True,"canceled_preview_no_write":True,"manual_association":True,"main_count_unchanged":True,"actual_parent_detail":True,"reverse_environment_lookup":True,"cancel_detach_no_write":True,"detach_undo_exact":True,"no_entry_runtime_intent_change":True,"zero_remote_requests":True}));chrome.close()

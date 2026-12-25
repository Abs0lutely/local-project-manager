"""Actual React+Chromium+production CLI, fixture registered through real review.
Only Tauri process bridge simulated; all UI browsing calls are read-only."""
import importlib.util,json,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("v94",Path(__file__).parents[1]/"qa/check-v94a-registered-browse.py")
a=importlib.util.module_from_spec(spec);spec.loader.exec_module(a)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v94a-browser-") as t:
 base=Path(t);n,root,tools,old,app=a.fixture(exe,base,layout);before=a.snapshot(n);calls=[];remote=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",a.j(p))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m=="assets.browse_locations":v=n.invoke("asset","browse-locations",a.j(p))
  elif m=="assets.size_status":v=n.invoke("size","status",a.j(p))
  elif m=="views.list":v=n.invoke("views","list")
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m=="discovery.overview":v=n.invoke("discovery","query",a.j({"method":m,"params":p}))
  else:raise AssertionError("unexpected read/mutation "+m)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
  page=browser.new_page(viewport={"width":1280,"height":900});errors=[];page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/")
  lib=page.get_by_role("region",name="项目库")
  expect(lib).to_contain_text("已登记 27 个主项",timeout=30000)
  lib.get_by_text("按已登记位置浏览",exact=True).click()
  loc=lib.get_by_role("region",name="已登记位置浏览");tree=loc.get_by_role("list",name="登记目录树")
  for d in [*reversed(tools.parents),tools]:tree.get_by_role("button",name=str(d),exact=True).click()
  expect(loc).to_contain_text("独立活动主项 26 个",timeout=30000)
  expect(loc).to_contain_text("26 个不重复资产、26 个登记位置")
  expect(loc.get_by_role("list",name="按位置匹配的资产").locator(":scope > li")).to_have_count(20)
  loc.get_by_role("button",name="下一页位置资产").click()
  expect(loc.get_by_role("list",name="按位置匹配的资产").locator(":scope > li")).to_have_count(6)
  item=loc.get_by_role("list",name="按位置匹配的资产").locator(":scope > li").first
  name=item.locator(":scope > button").inner_text();item.get_by_role("button",name="查看位置",exact=False).first.click()
  card=lib.get_by_role("complementary",name="项目详情");expect(card.get_by_role("heading",name=name,exact=True)).to_be_visible(timeout=30000)
  expect(card.locator('details[data-current-location="true"]')).to_be_visible()
  expect(card.locator('details[data-current-location="true"]')).to_contain_text("从登记位置导航")
  expect(lib).to_contain_text("已登记 27 个主项")
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  loc.get_by_role("button",name="上一级").click()
  tree.get_by_role("button",name=str(old),exact=True).click()
  expect(loc).to_contain_text("独立活动主项 1 个")
  expect(loc.get_by_role("list",name="按位置匹配的资产")).to_contain_text("neighbor")
  assert not errors and not remote and a.snapshot(n)==before
  browser.close()
 print(a.j({"layout":layout,"actual_chromium_cli_sqlite":True,"directory_tree_navigation":True,"stable_asset_pagination":True,"deployment_specific_details":True,"near_prefix_isolated":True,"main_count_unchanged":True,"zero_read_writes":True,"zero_external_requests":True}))

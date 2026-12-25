"""Real Chromium + real V79 CLI/SQLite, native IPC transport shim only.
Test Given is seeded in isolated DB, not a claim of complete entry/runtime creation APIs."""
import importlib.util,json,mimetypes,os,sys,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("atlib",Path(__file__).parents[1]/"qa/check-at-lib-01.py")
at=importlib.util.module_from_spec(spec);spec.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(os.environ.get("PANDIAN_DIST",str(Path(__file__).with_name("dist"))))
layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-at-lib-browser-") as t:
 base=Path(t);n,root,suite,parent,children,token,names,marker=at.create_given(exe,base,layout)
 remote=[];calls=[];mutations=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search",p.get("query",""),"--page",p.get("page",1),"--page-size",p.get("page_size",25))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m=="assets.update":
   assert set(p["patch"])=={"is_pinned"},p
   mutations.append(p);v=n.invoke("asset","edit",p["asset_id"],p["expected_revision"],at.j(p["patch"]))
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m=="discovery.overview":v=n.invoke("discovery","query",at.j({"method":m,"params":p}))
  elif m=="backup.create":raise AssertionError("unexpected backup")
  else:raise AssertionError("unexpected method "+m)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
  page=browser.new_page(viewport={"width":1280,"height":900})
  errors=[];page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/")
  lib=page.get_by_role("region",name="项目库");card=lib.get_by_role("complementary",name="项目详情")
  expect(lib).to_contain_text("已登记 1 个主项",timeout=20000)
  assert lib.locator(".pl-list > li").count()==1
  lib.locator(".pl-row").filter(has_text=suite.name).click()
  details=card.get_by_role("region",name="正式合集和共享关系")
  expect(details).to_contain_text("子项目："+names[0],timeout=15000)
  # Actual GUI: all three formal env records are visible under the suite.
  assert details.locator("summary").filter(has_text="共用环境").count()==3
  # All four child deployments expose 3 locked entrypoints each: 12, not 12 mains.
  for index,name in enumerate(names):
   details.get_by_role("button",name="子项目："+name,exact=True).click()
   expect(card.get_by_role("heading",name=name,exact=True)).to_be_visible()
   assert card.get_by_role("button",name="置顶此条目",exact=True).count()==1
   card.locator("details").filter(has_text="记录了 3 个入口").first.click()
   expect(card).to_contain_text("记录了 3 个入口，其中 3 个需核对")
   for k in range(3):expect(card.get_by_role("region",name="已记录入口")).to_contain_text(f"Entry {index}-{k}")
   details.get_by_role("button",name="所属合集："+suite.name,exact=True).click()
   expect(card.get_by_role("heading",name=suite.name,exact=True)).to_be_visible()
  for aid,name in zip(children[:2],names[:2]):
   details.get_by_role("button",name="子项目："+name,exact=True).click()
   expect(card.get_by_role("heading",name=name,exact=True)).to_be_visible()
   card.get_by_role("button",name="置顶此条目",exact=True).click()
   expect(card.get_by_role("button",name="取消置顶",exact=True)).to_be_visible(timeout=15000)
   expect(lib).to_contain_text("置顶子项："+name)
   assert n.call("asset","show",aid)["is_pinned"]
   details.get_by_role("button",name="所属合集："+suite.name,exact=True).click()
   expect(details.get_by_role("button",name="子项目："+name+" · 置顶",exact=True)).to_be_visible()
  expect(lib).to_contain_text("已登记 1 个主项")
  assert lib.locator(".pl-list > li").count()==1 and lib.locator(".pl-context button").count()==2
  q=lib.get_by_label("查找项目");q.fill(token);lib.get_by_role("button",name="搜索",exact=True).click()
  expect(lib).to_contain_text("匹配 1 个主项 · 命中 2 个子项目")
  assert lib.locator(".pl-list > li").count()==1 and lib.locator(".pl-context button").count()==2
  for aid,name in zip(children[:2],names[:2]):
   row=lib.locator(".pl-context button").filter(has_text="命中子项："+name)
   expect(row).to_contain_text("所属合集："+suite.name)
   row.click();expect(card.get_by_role("heading",name=name,exact=True)).to_be_visible()
   expect(card).to_contain_text("所属："+suite.name)
   card.locator("details").filter(has_text="记录了 3 个入口").first.click()
   expect(card).to_contain_text("记录了 3 个入口，其中 3 个需核对")
  assert n.counts()=={"assets":5,"deployments":5,"environments":3,"entrypoints":12,"asset_relations":8}
  at.check_match(n,parent,children,token,names)
  # Reopen same browser page and ensure persisted pins survive UI session restart.
  page.reload();expect(lib).to_contain_text("已登记 1 个主项",timeout=20000)
  expect(lib).to_contain_text("置顶子项："+names[0]);expect(lib).to_contain_text("置顶子项："+names[1])
  q=lib.get_by_label("查找项目");q.fill(token);lib.get_by_role("button",name="搜索",exact=True).click()
  expect(lib).to_contain_text("匹配 1 个主项 · 命中 2 个子项目")
  row=lib.locator(".pl-context button").filter(has_text="命中子项："+names[0]);row.click()
  expect(card.get_by_role("button",name="取消置顶",exact=True)).to_be_visible()
  card.get_by_role("button",name="取消置顶",exact=True).click();expect(card.get_by_role("button",name="置顶此条目",exact=True)).to_be_visible()
  expect(lib).to_contain_text("匹配 1 个主项 · 命中 2 个子项目")
  assert not n.call("asset","show",children[0])["is_pinned"]
  card.get_by_role("button",name="置顶此条目",exact=True).click();expect(card.get_by_role("button",name="取消置顶",exact=True)).to_be_visible()
  at.check_match(n,parent,children,token,names)
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert len(mutations)==4 and not remote and not errors and not marker.exists(),(mutations,remote,errors)
  print(at.j({"layout":layout,"actual_chromium_cli_sqlite":True,"pin_two_separate_gui_actions":True,"search_main_one_child_two":True,"parent_on_each_match":True,"three_formal_environments_visible":True,"twelve_formal_locked_entries_visible":True,"reopen_and_unpin_repin":True,"mutations":mutations,"zero_external_requests":not remote,"zero_candidate_execution":not marker.exists(),"fixture_given_sql_only":True}))
  browser.close()

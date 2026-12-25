"""Actual Chromium React + real registered CLI/SQLite; IPC transport only mock."""
import importlib.util,json,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("v94b",Path(__file__).parents[1]/"qa/check-v94b-tags.py")
a=importlib.util.module_from_spec(spec);spec.loader.exec_module(a)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v94b-browser-") as t:
 base=Path(t);n,root,tools,old,app=a.a.fixture(exe,base,layout);before=a.snap(n);fixed=a.static(n);calls=[];remote=[];fail_saved=[False]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd
  req=args["request"];m=req["method"];p=req["params"];calls.append((m,p))
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",a.j(p))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m in ("assets.tag_view","assets.tag_preview","assets.tag_apply"):v=n.invoke("asset",{"assets.tag_view":"tag-view","assets.tag_preview":"tag-preview","assets.tag_apply":"tag-apply"}[m],a.j(p))
  elif m=="assets.size_status":v=n.invoke("size","status",a.j(p))
  elif m=="assets.update":v=n.invoke("asset","edit",p["asset_id"],p["expected_revision"],a.j(p["patch"]))
  elif m=="review.undo_batch":v=n.invoke("review","undo",a.j(p))
  elif m=="views.list":
   if fail_saved[0]:v={"ok":False,"error":{"code":"ERR_IO_PERMISSION","message":"controlled transport read failure"}}
   else:v=n.invoke("views","list")
  elif m=="views.save":v=n.invoke("views","save",a.j(p))
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m=="discovery.overview":v=n.invoke("discovery","query",a.j({"method":m,"params":p}))
  else:raise AssertionError("unexpected "+m)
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
  lib=page.get_by_role("region",name="项目库");expect(lib).to_contain_text("已登记 27 个主项",timeout=30000);lib.get_by_text("我的标签分组",exact=True).click()
  g=lib.get_by_role("region",name="我的标签分组");rows=g.get_by_role("list",name="标签项目列表")
  expect(rows.locator(":scope > li")).to_have_count(20)
  names=[]
  for i in (0,2):
   x=rows.locator(":scope > li").nth(i);names.append(x.get_by_role("button").first.inner_text());x.get_by_role("checkbox").check()
  expect(g).to_contain_text("已明确选择 2 个不同资产")
  g.get_by_role("button",name="下一页标签项目").click();expect(rows.locator(":scope > li")).to_have_count(7)
  r=rows.locator(":scope > li").nth(1);names.append(r.get_by_role("button").first.inner_text());r.get_by_role("checkbox").check()
  expect(g).to_contain_text("已明确选择 3 个不同资产")
  tag="Browser Group" if layout=="en" else "自定义 分组"
  g.get_by_label("批量标签名称").fill(tag);g.get_by_role("button",name="预览标签变更").click()
  conf=g.get_by_role("region",name="标签变更确认");expect(conf).to_contain_text("修改 3 个",timeout=30000)
  assert a.snap(n)==before
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-preview.png"),full_page=True)
  conf.get_by_role("button",name="取消标签预览").click();expect(conf).to_have_count(0);assert a.snap(n)==before
  g.get_by_role("button",name="预览标签变更").click();conf.get_by_role("button",name="确认标签变更").click()
  expect(g).to_contain_text("已修改 3 个已选资产标签",timeout=30000)
  ids={x["asset_id"] for m,p in calls if m=="assets.tag_apply" for x in p["assets"]};assert len(ids)==3
  assert {x["display_name"] for x in a.view(n,tag=tag)["items"]}==set(names)
  assert a.static(n)==fixed
  groups=g.get_by_role("list",name="标签列表");groups.get_by_role("button",name=tag+"（3 项）",exact=True).click()
  expect(rows.locator(":scope > li")).to_have_count(3)
  # Asset detail tag jumps back to exact tag group, no new asset or path operation.
  rows.get_by_role("button",name=names[0],exact=True).click()
  card=lib.get_by_role("complementary",name="项目详情");expect(card.get_by_role("heading",name=names[0],exact=True)).to_be_visible(timeout=30000)
  card.get_by_role("button",name=tag,exact=True).click();expect(g).to_contain_text("当前标签："+tag)
  # Save real dynamic collection and reopen; home category count remains original.
  g.get_by_role("button",name="保存当前标签动态集合").click();expect(g).to_contain_text("已保存动态标签集合",timeout=30000)
  saved=g.get_by_role("list",name="已保存标签集合");saved_button=saved.get_by_role("button",name="打开 标签："+tag,exact=True)
  expect(saved_button).to_be_visible()
  persisted=a.snap(n);fail_saved[0]=True
  g.get_by_role("button",name="清空选择并刷新").click()
  expect(g.get_by_text("保存集合暂时无法读取",exact=False)).to_be_visible(timeout=30000)
  expect(saved_button).to_be_visible();expect(saved_button).to_be_disabled()
  assert a.snap(n)==persisted
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-saved-read-error.png"),full_page=True)
  fail_saved[0]=False;g.get_by_role("button",name="清空选择并刷新").click()
  expect(saved_button).to_be_enabled(timeout=30000);expect(g.get_by_text("保存集合暂时无法读取",exact=False)).to_have_count(0)
  saved_button.click()
  expect(lib).to_contain_text("匹配 3 个主项",timeout=30000)
  # Remove one and undo; existing saved view automatically reads changed rows.
  rows.locator(":scope > li").first.get_by_role("checkbox").check()
  g.get_by_label("标签批量操作").select_option("remove")
  g.get_by_label("批量标签名称").fill(tag);g.get_by_role("button",name="预览标签变更").click()
  conf.get_by_role("button",name="确认标签变更").click();expect(g).to_contain_text("已修改 1 个",timeout=30000)
  expect(lib).to_contain_text("匹配 2 个主项",timeout=30000)
  g.get_by_role("button",name="撤销本次标签变更").click();expect(g).to_contain_text("已撤销本次标签变更 1 项",timeout=30000)
  expect(lib).to_contain_text("匹配 3 个主项",timeout=30000)
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  # Repeat a removal, actually edit that affected asset's newer personal note
  # through its existing editor, then the previous batch undo must refuse.
  target=rows.locator(":scope > li").first
  target_name=target.get_by_role("button").first.inner_text();target.get_by_role("checkbox").check()
  g.get_by_role("button",name="预览标签变更").click();conf.get_by_role("button",name="确认标签变更").click()
  expect(lib).to_contain_text("匹配 2 个主项",timeout=30000)
  g.get_by_role("button",name="全部项目",exact=True).click()
  g.get_by_label("标签项目名称筛选").fill(target_name);g.get_by_role("button",name="筛选标签项目").click()
  rows.get_by_role("button",name=target_name,exact=True).click()
  expect(card.get_by_role("heading",name=target_name,exact=True)).to_be_visible()
  card.get_by_role("button",name="编辑用途、标签和备注").click()
  card.get_by_label("备注").fill("newer note to preserve")
  card.get_by_role("button",name="保存资料").click()
  expect(card).to_contain_text("newer note to preserve",timeout=30000)
  edited=a.snap(n);g.get_by_role("button",name="撤销本次标签变更").click()
  expect(g.get_by_role("alert")).to_contain_text("新备注和标签不会被旧撤销覆盖",timeout=30000)
  assert a.snap(n)==edited
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-stale.png"),full_page=True)
  assert n.call("search")["total_assets"]==27 and a.static(n)==fixed and not remote and not errors
  browser.close()
 print(a.j({"layout":layout,"actual_chromium_cli_sqlite":True,"explicit_cross_page_selection":3,"preview_cancel_no_write":True,"tag_detail_reverse_lookup":True,"saved_view_dynamic_3_2_3":True,"newer_note_blocks_old_undo":True,"saved_collection_read_failure_preserves_cached_label_and_disables_open":True,"main_count_27_unchanged":True,"zero_external_requests":True}))

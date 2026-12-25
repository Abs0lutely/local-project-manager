"""Chromium production UI, actual CLI + SQLite (no fake response), own inert files."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("test",Path(__file__).parents[1]/"qa/check-v90-shared-dependency.py");at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v90-ui-") as tmp:
 n,paths,rids,sids,ids,marker=at.fixture(exe,Path(tmp),layout);before=at.protected(n);calls=[];remote=[];errors=[]
 names={k:n.call("asset","show",v)["display_name"] for k,v in ids.items()}
 def handle(_s,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append(m)
  if m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",at.j(p))
  elif m=="assets.get":v=n.invoke("asset","show",p["asset_id"])
  elif m=="assets.size_status":v=n.invoke("size","status",p["asset_id"])
  elif m=="views.list":v=n.invoke("views","list")
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m=="assets.shared_dependency_choices":v=n.invoke("asset","shared-dependency-choices",at.j(p))
  elif m=="assets.relation_preview":v=n.invoke("asset","relation-preview",at.j(p))
  elif m=="assets.adjust_relation":v=n.invoke("asset","adjust-relation",at.j(p))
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
  page.goto("https://pandian-ui.invalid/");lib=page.get_by_role("region",name="项目库");expect(lib).to_contain_text("已登记 4 个主项",timeout=20000)
  detail=lib.get_by_role("complementary",name="项目详情")
  def item(k):
   lib.locator(".pl-list .pl-row").filter(has_text=names[k]).click();expect(detail.get_by_role("heading",name=names[k],exact=True)).to_be_visible()
   return detail.get_by_role("region",name="共享外部依赖")
  def start(k):
   r=item(k);r.get_by_role("button",name="添加共享依赖").click()
   s=r.get_by_label("使用方入口",exact=True);t=r.get_by_label("被使用的工具入口",exact=True)
   expect(s).to_be_visible();s.select_option(index=1)
   options=t.locator("option").all_text_contents();choice=next(i for i,x in enumerate(options) if str(paths["t"]) in x);assert not any(str(paths["private"]) in x for x in options)
   t.select_option(index=choice);r.get_by_role("button",name="预览共享依赖",exact=True).click()
   confirm=r.get_by_role("region",name="共享关系确认");expect(confirm).to_contain_text(names[k]+" → "+names["t"]);expect(confirm).to_contain_text(str(paths["t"]))
   return r,confirm
  r,confirm=start("a");rev=n.rev();confirm.get_by_role("button",name="取消预览").click();assert n.rev()==rev and at.protected(n)==before
  r.get_by_role("button",name="预览共享依赖",exact=True).click();confirm.get_by_role("button",name="确认保存共享依赖").click()
  expect(r).to_contain_text("本条目使用的工具（1）");expect(r).to_contain_text(names["t"])
  r,confirm=start("b");confirm.get_by_role("button",name="确认保存共享依赖").click();expect(r).to_contain_text("本条目使用的工具（1）")
  r=item("t");expect(r).to_contain_text("使用本条目的项目（2）");expect(r).to_contain_text(names["a"]);expect(r).to_contain_text(names["b"]);expect(r).to_contain_text("物理身份已复核（未运行）")
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  edge=r.get_by_role("listitem").filter(has_text=names["a"]);edge.get_by_role("button",name="解除这条共享依赖").click()
  confirm=r.get_by_role("region",name="共享关系确认");expect(confirm).to_contain_text(names["a"]+" → "+names["t"]);confirm.get_by_role("button",name="确认解除共享依赖").click()
  expect(r).to_contain_text("使用本条目的项目（1）");expect(r).to_contain_text(names["b"])
  r.get_by_role("button",name="撤销本次共享关系变更").click();expect(r).to_contain_text("使用本条目的项目（2）")
  expect(lib).to_contain_text("已登记 4 个主项");r=item("copy");expect(r).to_contain_text("使用本条目的项目（0）")
  assert len(at.edges(n))==3 and all(n.rows(k)==before[k] for k in ("assets","deployments","entrypoints","user_overrides","environments","shared_resources"))
  assert not marker.exists() and not remote and not errors,(remote,errors)
  print(at.j({"layout":layout,"actual_browser":True,"actual_cli":True,"two_directions":True,"two_consumers":True,"cancel_no_write":True,"remove_undo_only_one":True,"same_byte_other_copy_unlinked":True,"main_count_unchanged":True,"zero_remote_requests":True}));chrome.close()

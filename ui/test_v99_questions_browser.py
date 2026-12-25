"""Actual priority-question UI + production CLI/SQLite; no OS mocks."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location("questions",Path(__file__).parents[1]/"qa/check-v99-questions.py");q=importlib.util.module_from_spec(sp);sp.loader.exec_module(q);a=q.rules
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist");layout=os.environ.get("PANDIAN_AT_LAYOUT","en")
with tempfile.TemporaryDirectory(prefix="pd-v85-ui-") as tmp:
 n,root,folder,multi,good,rid,sid,marker=q.fixture(exe,Path(tmp),layout)
 calls=[];remote=[];errors=[]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append((m,p))
  if m=="rules.list":v=n.invoke("rules","list")
  elif m=="rules.activation_preview":v=n.invoke("rules","activation-preview",a.j(p))
  elif m=="rules.set_enabled":v=n.invoke("rules","set-enabled",a.j(p))
  elif m=="system.health":v=n.invoke("health")
  elif m=="assets.search":v=n.invoke("search","--json-filter",a.j(p))
  elif m=="scope.view":v=n.invoke("scope","view")
  elif m=="scope.plan":v=n.invoke("scope","plan")
  elif m=="roots.list":v=n.invoke("root","list")
  elif m=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif m=="discovery.prepare":
   assert p["root_ids"]==[rid]
   v=n.invoke("discovery","prepare",rid,"--confirm","--expected-revision",p["expected_revision"],"--single-root",a.j(p["single_root"]))
  elif m in ("discovery.run","discovery.status","discovery.cancel"):v=n.invoke("discovery",m.split(".")[1],p["task_id"])
  elif m.startswith("discovery."):v=n.invoke("discovery","query",a.j({"method":m,"params":p}))
  elif m in ("review.pin_preview","review.pin_apply","review.undo_batch"):v=n.invoke("review",{"review.pin_preview":"pin-preview","review.pin_apply":"pin-apply","review.undo_batch":"undo"}[m],a.j(p))
  elif m=="roots.exclusions":v=n.invoke("root","exclusions",p["root_id"])
  elif m.startswith(("suite.","archive.","product.","resource.","environment.")):v=n.invoke(m.split(".")[0],m.split(".")[1],a.j(p))
  elif m=="git.scope":v=n.invoke("git","scope",a.j(p))
  else:raise AssertionError("unexpected "+m)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=browser.new_page(viewport={"width":1366,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/")
  page.get_by_role("button",name="发现",exact=True).click()
  dis=page.get_by_role("region",name="发现中心");sel=dis.get_by_label("选择已保存扫描范围");expect(sel).to_be_enabled(timeout=15000);sel.select_option(rid)
  sessions=dis.get_by_label("扫描记录");expect(sessions.locator(f'option[value="{sid}"]')).to_have_count(1,timeout=15000);sessions.select_option(sid)
  area=dis.get_by_role("region",name="待判断优先问题");expect(area).to_be_visible(timeout=15000);area.get_by_role("button",name="查看优先问题").click()
  first=area.locator(".question-card").filter(has_text=folder.name);expect(first).to_have_count(1,timeout=15000);expect(first).to_contain_text("P1 优先核对冲突");p2=area.locator(".question-card").filter(has_text=multi.name);expect(p2).to_contain_text("P2 优先核对主从")
  before=q.snapshot(n);p2.get_by_role("button",name="查看证据并回答").click();p2answer=area.get_by_role("region",name="回答当前问题");expect(p2answer).to_contain_text("本轮入口线索");expect(p2answer).to_contain_text("Draw.exe");expect(p2answer).to_contain_text("launch.bat");assert q.snapshot(n)==before
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"].replace(".png","-P2.png"),full_page=True)
  first.get_by_role("button",name="不确定 / 稍后").click();expect(first).to_have_count(0);assert q.snapshot(n)==before
  area.get_by_role("button",name="下一页问题").click();expect(area).to_contain_text("第 2 页");area.get_by_role("button",name="上一页问题").click();expect(area).to_contain_text("第 1 页")
  expect(first).to_have_count(0);area.get_by_role("button",name="恢复本次跳过的问题").click();expect(first).to_have_count(1);assert q.snapshot(n)==before
  first.get_by_role("button",name="查看证据并回答").click();answer=area.get_by_role("region",name="回答当前问题");expect(answer).to_contain_text("fixture.a");expect(answer).to_contain_text("fixture.b")
  answer.get_by_role("button",name="我独立使用它").click();answer.get_by_label("问题答案类别").select_option("cli_tool");answer.get_by_role("button",name="预览问题答案").click()
  confirmation=answer.get_by_role("region",name="问题答案确认");expect(confirmation).to_contain_text("独立管理");assert q.snapshot(n)==before
  confirmation.get_by_role("button",name="取消答案预览").click();expect(confirmation).to_have_count(0);assert q.snapshot(n)==before
  answer.get_by_role("button",name="预览问题答案").click();expect(confirmation).to_be_visible(timeout=15000);confirmation.get_by_role("button",name="确认保存问题答案").click()
  expect(area).to_contain_text("已保存对当前物理身份的人工决定。",timeout=15000);expect(first).to_have_count(0);assert n.sql("select count(*) from user_overrides")==[(1,)] and not n.rows("assets")
  page.once("dialog",lambda d:d.accept());area.get_by_role("button",name="撤销刚才的问题答案").click();expect(first).to_have_count(1,timeout=15000);assert not n.rows("user_overrides") and not n.rows("assets")
  first.get_by_role("button",name="查看证据并回答").click();expect(answer).to_contain_text("fixture.a");page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  assert not marker.exists() and not errors and not remote and n.sql("select count(*) from recognition_rule_packs")==[(2,)],(errors,remote)
  assert not any(m in ("review.apply","rules.set_enabled","rules.import_pack") for m,p in calls)
  print(a.j({"layout":layout,"true_chromium_and_production_cli":True,"priority_conflict_and_multiple_entries":True,"unknown_skip_local_only_across_pages":True,"pack_evidence_display":True,"preview_cancel_zero_writes":True,"actual_pin_suppression_and_undo":True,"zero_rule_or_registration_or_execution":True}));browser.close()

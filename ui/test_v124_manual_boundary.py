"""Actual Chromium + isolated real CLI/SQLite from V122 fixture. Mock only desktop RPC."""
import os,json,sqlite3,mimetypes,subprocess
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
base=Path(os.environ["V122_CASE"]);db=base/"db";exe=Path(os.environ["PANDIAN_LPM"])
dist=Path(__file__).with_name("dist")
def sql(q):
 with sqlite3.connect((db/"catalog.sqlite3").as_uri()+"?mode=ro",uri=True) as c:return c.execute(q).fetchall()
rid=sql("select id from scan_roots")[0][0]
sid=sql("select id from scan_sessions order by rowid desc limit 1")[0][0]
def snapshot():return {t:sql("select count(*) from "+t) for t in ("assets","deployments","entrypoints","asset_relations","review_batches","shared_resources","environments","user_overrides")}
before=snapshot();calls=[];remote=[];errors=[]
def j(v):return json.dumps(v,ensure_ascii=False)
def invoke(*argv):return json.loads(subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,argv)],capture_output=True,text=True,timeout=30).stdout)
def handle(_source,cmd,args):
 if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
 if cmd.startswith("plugin:event|"):return 1
 assert cmd=="rpc",cmd;req=args["request"];m=req["method"];p=req["params"];calls.append(m)
 if m=="system.health":v=invoke("health")
 elif m=="assets.search":v=invoke("search","--json-filter",j(p))
 elif m=="scope.view":v=invoke("scope","view")
 elif m=="scope.plan":v=invoke("scope","plan")
 elif m=="roots.list":v=invoke("root","list")
 elif m=="discovery.pending_segments":v=invoke("discovery","pending-segments")
 elif m=="roots.exclusions":v=invoke("root","exclusions",p["root_id"])
 elif m=="rules.list":v=invoke("rules","list")
 elif m.startswith("discovery."):v=invoke("discovery","query",j({"method":m,"params":p}))
 elif m=="review.pin_preview":v=invoke("review","pin-preview",j(p))
 elif m.startswith(("suite.","archive.","product.","resource.","environment.","git.")):v=invoke(m.split(".")[0],m.split(".")[1],j(p))
 else:raise AssertionError("unexpected "+m)
 return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
with sync_playwright() as p:
 browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[])
 page=browser.new_page(viewport={"width":1280,"height":900});page.on("pageerror",lambda e:errors.append(str(e)))
 def route(r):
  url=r.request.url
  if not url.startswith("https://pandian-ui.invalid/"):remote.append(url);r.abort();return
  path=url.split("https://pandian-ui.invalid/",1)[1] or "index.html";f=dist/path
  r.fulfill(body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
 page.route("**/*",route);page.expose_binding("nativeCall",handle)
 page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
 page.goto("https://pandian-ui.invalid/")
 page.get_by_role("button",name="发现",exact=True).click()
 dis=page.get_by_role("region",name="发现中心");sel=dis.get_by_label("选择已保存扫描范围");expect(sel).to_be_enabled(timeout=15000);sel.select_option(rid)
 sessions=dis.get_by_label("扫描记录");expect(sessions.locator(f'option[value="{sid}"]')).to_have_count(1,timeout=15000);sessions.select_option(sid)
 area=dis.get_by_role("region",name="待判断优先问题");expect(area).to_be_visible(timeout=15000);area.get_by_role("button",name="查看优先问题").click()
 card=area.locator(".question-card").filter(has_text="请选择实际使用的文件")
 expect(card).to_have_count(1,timeout=15000);expect(card).to_contain_text("尚未确认是否独立软件")
 card.get_by_role("button",name="查看证据并回答").click();answer=area.get_by_role("region",name="回答当前问题")
 independent=answer.get_by_role("button",name="我独立使用它");expect(independent).to_be_disabled()
 select=answer.get_by_label("实际使用的文件");expect(select.locator("option")).to_have_count(2)
 select.select_option(index=1);expect(independent).to_be_enabled()
 independent.click();answer.get_by_label("问题答案类别").select_option("app");answer.get_by_role("button",name="预览问题答案").click()
 con=answer.get_by_role("region",name="问题答案确认");expect(con).to_be_visible(timeout=15000);assert snapshot()==before
 page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
 con.get_by_role("button",name="取消答案预览").click();expect(con).to_have_count(0);assert snapshot()==before
 assert not errors and not remote,(errors,remote)
 print(j({"real_chromium":True,"actual_cli":True,"v124_boundary_question_visible":True,"explicit_file_select_required":True,"preview_cancel_no_writes":True,"formal_counts":before,"calls":calls}),flush=True)
 browser.close()

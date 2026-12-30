"""Production built React + actual Rust desktop dispatch in Chromium.
Only OS shell initialization/navigation/event hosting is simulated.
Run: python qa/check-remove-catalog-renderer.py CLI BRIDGE DIST OUTPUT
"""
import argparse,hashlib,json,mimetypes,os,sqlite3,subprocess
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
p=argparse.ArgumentParser(description=__doc__)
for k in ("cli","bridge","dist","output"):p.add_argument(k,type=Path)
a=p.parse_args();cli=a.cli.resolve(strict=True);bridge=a.bridge.resolve(strict=True);dist=a.dist.resolve(strict=True);out=a.output.resolve();out.mkdir(exist_ok=False)
db=out/"ledger";db.mkdir();tree=out/"tree";tree.mkdir()
def inert_exe():
 if os.name!="nt":return b"MZ inert, never executed"
 b=bytearray(512);b[:2]=b"MZ";b[60:64]=(64).to_bytes(4,"little");b[64:68]=b"PE\0\0"
 for o,v in [(68,0x8664),(70,1),(84,112),(86,0x22),(88,0x20b),(156,2)]:b[o:o+2]=v.to_bytes(2,"little")
 return bytes(b)
for name in ("PhotoKit","OtherTool"):
 d=tree/name;d.mkdir();(d/(name+".exe")).write_bytes(inert_exe());(d/"README.md").write_text(f"{name} 官方便携版，解压后运行 {name}.exe。",encoding="utf8")
def state():
 return {str(f):[f.stat().st_ino,hashlib.sha256(f.read_bytes()).hexdigest()] for f in tree.rglob("*") if f.is_file()}
physical=state()
def j(o):return json.dumps(o,ensure_ascii=True)
def run(*args):
 r=subprocess.run([str(cli),"--json","--data-dir",str(db),*(j(v) if isinstance(v,dict) else str(v) for v in args)],capture_output=True,timeout=90)
 v=json.loads(r.stdout);assert r.returncode==0 and v["ok"],v;return v["data"]
def rows(query,params=()):
 with sqlite3.connect(db/"catalog.sqlite3") as c:return c.execute(query,params).fetchall()
def count():return run("search")["total_assets"]
run("init");rid=run("root","add",tree,"--depth",4)["root_id"];scan=run("discovery","scan",rid,"--confirm")
sid=scan["session_id"]
ids=[r[0] for r in rows("SELECT id FROM discovery_candidates WHERE scan_id=? AND json_extract(proposed_asset_json,'$.path') in ('PhotoKit','OtherTool')",(sid,))]
assert len(ids)==2
q=dict(action="accept",selection=dict(root_id=rid,session_id=sid,expected_revision=run("health")["global_revision"],filter={"include_local_labels":True},include_ids=ids,manual_across_filter=True))
pr=run("review","preview",q);ap=run("review","apply",q|dict(digest=pr["digest"],confirm=True));assert len(ap["succeeded"])==2
names=rows("SELECT a.id,a.display_name,d.canonical_path FROM assets a JOIN deployments d ON d.asset_id=a.id")
target=next(x for x in names if Path(x[2]).name=="PhotoKit")
other=next(x for x in names if x!=target)
run("asset","edit",target[0],1,dict(quick_note="来自真实台账的备注",tags=["测试"]))
assert count()==2
trace=[];errors=[];origin="https://pandian-ui.invalid/"
with sync_playwright() as api:
 browser=api.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),headless=True)
 page=browser.new_page(viewport={"width":1366,"height":768})
 page.on("pageerror",lambda e:errors.append(str(e)))
 def route(r):
  if not r.request.url.startswith(origin):return r.abort()
  leaf=r.request.url[len(origin):].split("?")[0] or "index.html"
  f=(dist/leaf).resolve()
  if not f.is_relative_to(dist) or not f.is_file():return r.abort()
  return r.fulfill(body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0])
 def invoke(cmd,args):
  if cmd=="ordinary_close_ready":return None
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  assert cmd=="rpc",(cmd,args)
  req=args["request"];method=req["method"]
  # These three shell/status/ordinary-provisional calls are outside formal
  # in-process registered dispatch; simulated shell transport only.
  if method=="scope.simple_status":return dict(jsonrpc="2.0",id=req["id"],result={"state":"ready"})
  if method=="scope.simple_list":return dict(jsonrpc="2.0",id=req["id"],result={"items":[],"global_revision":run("health")["global_revision"]})
  if method=="scope.preview_volumes":return dict(jsonrpc="2.0",id=req["id"],result={"volumes":[]})
  r=subprocess.run([str(bridge),str(db)],input=j(req),capture_output=True,text=True,encoding="utf8",timeout=90)
  assert r.returncode==0,r.stderr
  response=json.loads(r.stdout);trace.append(dict(request=req,response=response))
  return response
 page.route("**/*",route);page.expose_function("nativeCall",invoke)
 page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
 window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args||{})}}""")
 def registered():
  expect(page.get_by_text("本地项目库已就绪",exact=True)).to_be_visible(timeout=20000)
  page.get_by_role("button",name="项目库",exact=True).click()
  page.get_by_label("项目库分类").select_option("registered")
 def select_main(n):
  page.locator(".pl-list .pl-row").filter(has_text=n).click()
  expect(page.get_by_role("button",name="移出台账",exact=True)).to_be_visible(timeout=20000)
 def expect_count(n):expect(page.get_by_text(f"已登记 {n} 个主项",exact=True)).to_be_visible(timeout=20000)
 page.goto(origin);registered();expect_count(2);select_main(target[1])
 page.get_by_role("button",name="移出台账",exact=True).click()
 panel=page.get_by_role("region",name="移出台账确认")
 expect(panel.get_by_text("只移除本地台账记录",exact=False)).to_be_visible(timeout=20000)
 expect(panel.get_by_role("button",name="确认仅移出台账")).to_be_enabled()
 page.screenshot(path=out/"preview.png")
 panel.get_by_role("button",name="取消",exact=True).click();expect(panel).to_have_count(0);expect_count(2);assert count()==2
 # Reopen and confirm, standard list refresh and receipt, then reload/reopen
 # to prove the recent undo is not just a component-memory variable.
 page.get_by_role("button",name="移出台账",exact=True).click()
 panel.get_by_role("button",name="确认仅移出台账").click(timeout=20000)
 expect_count(1);assert count()==1 and state()==physical
 expect(page.get_by_role("button",name="撤销本次移出",exact=True)).to_be_visible(timeout=20000)
 page.screenshot(path=out/"removed.png")
 page.reload();registered();expect_count(1)
 page.get_by_role("button",name="撤销本次移出",exact=True).click(timeout=20000)
 expect_count(2);assert count()==2 and state()==physical
 expect(page.get_by_text("来自真实台账的备注",exact=True)).to_be_visible(timeout=20000)
 page.screenshot(path=out/"restored.png")
 page.reload();registered();expect_count(2);select_main(target[1]);expect(page.get_by_text("来自真实台账的备注",exact=True)).to_be_visible(timeout=20000)
 assert rows("PRAGMA foreign_key_check")==[] and rows("PRAGMA quick_check")==[("ok",)]
 assert rows("SELECT id FROM assets WHERE id=?",(target[0],))==[(target[0],)]
 calls=[r["request"]["method"] for r in trace]
 assert calls.count("assets.remove_preview")==2 and calls.count("assets.remove_from_catalog")==1 and calls.count("review.undo_batch")==1,calls
 assert not errors,errors
 browser.close()
(out/"trace.json").write_text(json.dumps({"trace":trace,"errors":errors,"physical":physical,"physical_after":state(),"fixture_executions":0,"renderer":"production built React in Chromium, actual Rust desktop dispatcher; no native WebView/OS shell"},ensure_ascii=False,indent=2),encoding="utf8")
print("PASS actual renderer confirmed-library flow 2->2 cancel->1 confirm->reload 1->undo 2->reload 2; same note, ID and hashes")

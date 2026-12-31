"""C3 ordinary batch category real Chromium + actual ordinary Rust dispatch.
This is not native Windows/WebView2 acceptance: only Tauri shell event
transport is replaced. The decision/snapshot/reopen/undo calls are real.
Run after the ignored Rust fixture test with PANDIAN_C3_FIXTURE set.
"""
import argparse,hashlib,json,mimetypes,os,re,sqlite3,subprocess
from pathlib import Path
from playwright.sync_api import sync_playwright,expect

p=argparse.ArgumentParser(description=__doc__)
for k in ("bridge","dist","fixture","output"):p.add_argument(k,type=Path)
a=p.parse_args();bridge=a.bridge.resolve(strict=True);dist=a.dist.resolve(strict=True);fixture=a.fixture.resolve(strict=True)
out=a.output.resolve();out.mkdir(exist_ok=False);db=fixture/"ledger";tree=fixture/"tree"
initial=json.loads((fixture/"initial-list.json").read_text())
ids={item["relative_group_path"]:item["provisional_id"] for item in initial["items"] if item.get("relative_group_path") in ["a/Alpha","b/Beta","c/Gamma","d/Delta"]}
assert len(ids)==4
revision=initial["global_revision"]
trace=[];errors=[];origin="https://pandian-ui.invalid/"
def state():
 with sqlite3.connect(db/"catalog.sqlite3") as c:
  return {"revision":c.execute("SELECT global_revision FROM catalog_meta WHERE id=1").fetchone()[0],
          "decisions":c.execute("SELECT revision,candidate_id,category,previous_manual_category FROM provisional_category_decisions ORDER BY revision").fetchall(),
          "batches":c.execute("SELECT id,before_global_revision,after_global_revision,is_undone,undo_payload_json FROM review_batches ORDER BY after_global_revision").fetchall(),
          "undo":c.execute("SELECT revision,target_revision,candidate_id FROM provisional_undo_events ORDER BY revision").fetchall(),
          "restore_points":c.execute("SELECT count(*) FROM restore_points").fetchone()[0],
          "assets":c.execute("SELECT count(*) FROM assets").fetchone()[0],
          "quick_check":c.execute("PRAGMA quick_check").fetchone()[0],
          "foreign_keys":c.execute("PRAGMA foreign_key_check").fetchall()}
def file_state():
 return {str(f.relative_to(fixture)):[f.stat().st_dev,f.stat().st_ino,f.stat().st_mtime_ns,f.stat().st_size,hashlib.sha256(f.read_bytes()).hexdigest()] for f in fixture.rglob("package.json")}
before=state();assert before["revision"]==revision and not before["decisions"] and not before["batches"]
physical=file_state()
def invoke(cmd,args):
 if cmd=="ordinary_close_ready":return None
 if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
 if cmd.startswith("plugin:event|"):return 1
 assert cmd=="rpc",(cmd,args)
 req=args["request"]
 r=subprocess.run([str(bridge),str(db)],input=json.dumps(req),capture_output=True,text=True,encoding="utf8",timeout=90)
 assert r.returncode==0,r.stderr
 response=json.loads(r.stdout);trace.append(dict(request=req,response=response))
 return response
def route(r):
 if not r.request.url.startswith(origin):return r.abort()
 leaf=r.request.url[len(origin):].split("?")[0] or "index.html"
 f=(dist/leaf).resolve()
 if not f.is_relative_to(dist) or not f.is_file():return r.abort()
 return r.fulfill(body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0])
with sync_playwright() as api:
 browser=api.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM","/usr/bin/chromium"),headless=True)
 page=browser.new_page(viewport={"width":1366,"height":768})
 page.set_default_timeout(30000);page.on("pageerror",lambda e:errors.append(str(e)))
 page.route("**/*",route);page.expose_function("nativeCall",invoke)
 page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
 window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args||{})}}""")
 def open_library(category="unclassified"):
  expect(page.get_by_text("本地项目库已就绪",exact=True)).to_be_visible(timeout=30000)
  page.get_by_role("button",name="项目库",exact=True).click()
  page.get_by_label("项目库分类").select_option(category)
 def button(name):return page.get_by_role("button",name=name,exact=True)
 def check(name):return page.get_by_role("checkbox",name=re.compile("^勾选 "+name+" "))
 def visible_name(name):expect(page.get_by_role("button",name=name,exact=True)).to_be_visible(timeout=30000)
 def shot(name):page.screenshot(path=str(out/(name+".png")),full_page=True)
 try:
  page.goto(origin);open_library()
  for n in ("Alpha","Beta","Gamma","Delta"):visible_name(n)
  button("批量改类别").click()
  search=page.get_by_role("searchbox")
  search.fill("Alpha");button("勾选当前筛选全部").click()
  expect(page.get_by_text("已勾选 1 项 · 当前筛选有 1 项可编辑")).to_be_visible()
  search.fill("");expect(page.get_by_text(re.compile("^已勾选 0 项"))).to_be_visible()
  for n in ("Alpha","Beta","Delta"):check(n).check()
  page.get_by_label("批量目标类别").select_option("model")
  button("预览批量改类别").click();expect(page.get_by_text(re.compile("所选 3 项，预计改为.*3 项"))).to_be_visible(timeout=30000);shot("01-preview")
  button("取消批量预览").click();assert state()==before
  button("预览批量改类别").click();expect(button("确认批量改类别")).to_be_enabled(timeout=30000)
  # Deliberately simulate a missing physical object after preview; no user files.
  (tree/"d/Delta").rename(fixture/"retired")
  button("确认批量改类别").click()
  expect(page.get_by_text(re.compile("批量改类别：成功 2 项，未更改 1 项。"))).to_be_visible(timeout=90000)
  shot("02-partial-result");saved=state();assert saved["revision"]==revision+2 and len(saved["batches"])==1 and saved["restore_points"]==1
  assert {r[1] for r in saved["decisions"]}=={ids["a/Alpha"],ids["b/Beta"]};assert saved["assets"]==0
  page.reload();open_library("model");visible_name("Alpha");visible_name("Beta");shot("03-reopened-persisted")
  expect(page.get_by_role("button",name="Gamma",exact=True)).to_have_count(0)
  button("撤销最近操作").click();expect(page.get_by_text(re.compile("最近类别变更属于整批操作"))).to_be_visible(timeout=30000)
  button("撤销最近批量改类别").click();expect(button("确认整批撤销")).to_be_visible();shot("04-undo-preview")
  button("确认整批撤销").click()
  expect(page.get_by_text(re.compile("已整批撤销 2 项类别更改"))).to_be_visible(timeout=90000)
  restored=state();assert restored["revision"]==revision+4 and len(restored["undo"])==2 and restored["batches"][0][3]==1
  page.reload();open_library()
  for n in ("Alpha","Beta","Gamma","Delta"):visible_name(n)
  shot("05-reopened-restored")
  # The existing single-row path still works independently after grouped undo.
  page.get_by_role("button",name="Gamma",exact=True).dblclick()
  button("改类别").click();page.get_by_label("人工类别").select_option("archive");button("确认改类别").click()
  expect(page.get_by_text("已保存人工类别。",exact=True)).to_be_visible(timeout=30000)
  end=state();assert end["revision"]==revision+5 and end["decisions"][-1][1:3]==(ids["c/Gamma"],"archive")
  assert end["assets"]==0 and end["quick_check"]=="ok" and end["foreign_keys"]==[]
  # Only the fixture's deliberate external rename is a physical difference.
  expected=dict(physical);expected["retired/package.json"]=expected.pop("tree/d/Delta/package.json")
  assert file_state()==expected
  assert not errors,errors
  assert len([t for t in trace if t["request"]["method"]=="scope.simple_batch_category_apply"])==1
  assert len([t for t in trace if t["request"]["method"]=="scope.simple_batch_category_undo"])==1
  assert len([t for t in trace if t["request"]["method"]=="scope.simple_change_category"])==1
  (out/"result.json").write_text(json.dumps({"initial":before,"saved":saved,"restored":restored,"final":end,"files_unchanged_except_test_rename":True,"page_errors":errors},indent=2,ensure_ascii=False))
  print("PASS Chromium production ordinary library + actual lpm-desktop SimpleInventory dispatch; selection/filter/cancel/partial/reopen/batch undo/reopen/single category verified")
 except Exception:
  shot("failure");(out/"page.txt").write_text(page.locator("body").inner_text());raise
 finally:
  (out/"trace.json").write_text(json.dumps(trace,ensure_ascii=False,indent=2));browser.close()

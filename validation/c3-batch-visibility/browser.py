"""Production Chromium UI + actual Rust ordinary dispatcher + synthetic SQLite.
Only Tauri transport is substituted; the manual fixture is a recorded synthetic
row (Linux cannot prove a native Windows picker or Windows physical identity).
"""
import argparse,hashlib,json,mimetypes,os,re,sqlite3,subprocess
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
p=argparse.ArgumentParser(description=__doc__)
for k in ("bridge","dist","fixture","output"):p.add_argument(k,type=Path)
a=p.parse_args();bridge=a.bridge.resolve(strict=True);dist=a.dist.resolve(strict=True);fixture=a.fixture.resolve(strict=True)
out=a.output.resolve();out.mkdir(exist_ok=False);db=fixture/"ledger";live=db/"catalog.sqlite3";tree=fixture/"tree"
initial=json.loads((fixture/"initial-list.json").read_text())
ids={item["relative_group_path"]:item["provisional_id"] for item in initial["items"] if item.get("relative_group_path") in ["a/Same","b/Same","c/Other"]}
assert len(ids)==3
ids["ManualOnly"]=(fixture/"manual-id.txt").read_text()
trace=[];errors=[];origin="https://pandian-ui.invalid/"
def state():
 with sqlite3.connect(live) as c:
  tables={}
  for (key,) in c.execute("SELECT name FROM sqlite_schema WHERE type='table'"):
   rows=c.execute('SELECT * FROM "'+key.replace('"','""')+'"').fetchall()
   values=sorted(json.dumps(row,ensure_ascii=False,separators=(",",":"),default=lambda v:{"blob_hex":v.hex()}) for row in rows)
   tables[key]={"count":len(rows),"digest":hashlib.sha256("\n".join(values).encode()).hexdigest()}
  return {"revision":c.execute("SELECT global_revision FROM catalog_meta WHERE id=1").fetchone()[0],"schema":c.execute("PRAGMA user_version").fetchone()[0],
   "visibility":c.execute("SELECT revision,candidate_id,ignored,previous_ignored FROM provisional_visibility_decisions ORDER BY revision").fetchall(),
   "manual_visibility":c.execute("SELECT revision,manual_id,value,previous_value FROM provisional_manual_item_decisions WHERE action='visibility' ORDER BY revision").fetchall(),
   "batches":c.execute("SELECT id,before_global_revision,after_global_revision,is_undone,undo_payload_json FROM review_batches ORDER BY after_global_revision").fetchall(),
   "undo":c.execute("SELECT revision,target_revision,target_kind,candidate_id FROM provisional_undo_events ORDER BY revision").fetchall(),
   "restore_points":c.execute("SELECT count(*) FROM restore_points").fetchone()[0],"assets":c.execute("SELECT count(*) FROM assets").fetchone()[0],
   "quick_check":c.execute("PRAGMA quick_check").fetchone()[0],"foreign_keys":c.execute("PRAGMA foreign_key_check").fetchall(),"tables":tables}
def snapshot(name):
 with sqlite3.connect(live.as_uri()+"?mode=ro",uri=True) as src, sqlite3.connect(out/(name+".sqlite3")) as dst:src.backup(dst)
def files():
 return {str(f.relative_to(fixture)):[f.stat().st_dev,f.stat().st_ino,f.stat().st_mtime_ns,f.stat().st_size,hashlib.sha256(f.read_bytes()).hexdigest()] for f in tree.rglob("package.json")}
def invoke(cmd,args):
 if cmd=="ordinary_close_ready":return None
 if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
 if cmd.startswith("plugin:event|"):return 1
 assert cmd=="rpc",(cmd,args)
 req=args["request"]
 r=subprocess.run([str(bridge),str(db)],input=json.dumps(req),capture_output=True,text=True,encoding="utf8",timeout=90)
 assert r.returncode==0,r.stderr
 resp=json.loads(r.stdout);trace.append({"request":req,"response":resp});return resp
def route(r):
 if not r.request.url.startswith(origin):return r.abort()
 leaf=r.request.url[len(origin):].split("?")[0] or "index.html"
 f=(dist/leaf).resolve()
 if not f.is_relative_to(dist) or not f.is_file():return r.abort()
 return r.fulfill(body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0])
before=state();revision=before["revision"];physical=files();assert len(physical)==3 and before["schema"]==25
snapshot("initial")
with sync_playwright() as api:
 browser=api.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM","/usr/bin/chromium"),headless=True)
 page=browser.new_page(viewport={"width":1366,"height":768});page.set_default_timeout(30000)
 page.on("pageerror",lambda e:errors.append(str(e)))
 page.route("**/*",route);page.expose_function("nativeCall",invoke)
 page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
 window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args||{})}}""")
 def button(name):return page.get_by_role("button",name=name,exact=True)
 def open_library(cat="unclassified"):
  expect(page.get_by_text("本地项目库已就绪",exact=True)).to_be_visible(timeout=30000)
  button("项目库").click();page.get_by_label("项目库分类").select_option(cat)
 def names():return page.locator("tbody .candidate-name")
 def row(part):return page.locator("tbody tr").filter(has_text=re.compile(part))
 def selection(n):expect(page.get_by_text(re.compile("^已勾选 "+str(n)+" 项"))).to_be_visible()
 def shot(name):page.screenshot(path=str(out/(name+".png")),full_page=True)
 a_pattern=r"a[/\\]Same";b_pattern=r"b[/\\]Same";m_pattern="ManualOnly"
 try:
  page.goto(origin);open_library();expect(names()).to_have_count(4)
  button("批量忽略").click();search=page.get_by_role("searchbox")
  search.fill("ManualOnly");button("勾选当前筛选全部").click();selection(1)
  search.fill("");selection(0)
  names().first.focus();page.keyboard.press("Control+A");selection(4)
  button("清空勾选").click();selection(0)
  names().first.click(modifiers=["Control"]);selection(1)
  names().nth(2).click(modifiers=["Shift"]);selection(3)
  button("清空勾选").click()
  for pattern in (a_pattern,m_pattern):
   row(pattern).locator(".candidate-name").click(modifiers=["Control"])
  selection(2)
  row(a_pattern).locator(".candidate-name").click(button="right")
  expect(button("确认批量忽略")).to_be_visible();shot("01-preview-rightclick")
  button("取消批量预览").click();assert state()==before
  button("预览批量忽略").click();button("确认批量忽略").click()
  expect(page.get_by_text(re.compile("批量忽略：成功 2 项"))).to_be_visible(timeout=90000)
  expect(names()).to_have_count(2);shot("02-ignored-confirmed")
  applied=state();snapshot("applied");assert applied["revision"]==revision+2
  assert {x[1] for x in applied["visibility"]}=={ids["a/Same"]} and {x[1] for x in applied["manual_visibility"]}=={ids["ManualOnly"]}
  assert len(applied["batches"])==1 and applied["restore_points"]==1
  page.reload();open_library("ignored");expect(names()).to_have_count(2)
  expect(row(a_pattern)).to_be_visible();expect(row(m_pattern)).to_be_visible();expect(row(b_pattern)).to_have_count(0);shot("03-reopened-ignored")
  button("撤销最近操作").click();expect(page.get_by_text(re.compile("最近忽略或恢复属于整批操作"))).to_be_visible()
  button("撤销最近批量忽略或恢复").click()
  expect(button("确认整批撤销显示决定")).to_be_visible();shot("04-undo-preview")
  button("取消整批撤销显示决定").click();assert state()==applied
  button("撤销最近批量忽略或恢复").click();button("确认整批撤销显示决定").click()
  expect(page.get_by_text(re.compile("已整批撤销 2 项忽略"))).to_be_visible(timeout=90000)
  undone=state();snapshot("undone")
  assert undone["revision"]==revision+4 and len(undone["undo"])==2 and undone["batches"][0][3]==1
  page.reload();open_library();expect(names()).to_have_count(4);shot("05-reopened-restored")
  # Repeat through the ordinary explicit restore path.
  button("批量忽略").click()
  for pattern in (a_pattern,m_pattern):row(pattern).get_by_role("checkbox").check()
  button("预览批量忽略").click();button("确认批量忽略").click()
  expect(page.get_by_text(re.compile("批量忽略：成功 2 项"))).to_be_visible(timeout=90000)
  page.get_by_label("项目库分类").select_option("ignored");expect(names()).to_have_count(2)
  button("批量恢复显示").click();button("勾选当前筛选全部").click()
  button("预览批量恢复显示").click();expect(button("确认批量恢复显示")).to_be_visible();shot("06-restore-preview")
  button("确认批量恢复显示").click()
  expect(page.get_by_text(re.compile("批量恢复显示：成功 2 项"))).to_be_visible(timeout=90000)
  expect(names()).to_have_count(0);restored=state();snapshot("restored")
  assert restored["revision"]==revision+8 and len(restored["batches"])==3 and restored["restore_points"]==3
  page.reload();open_library();expect(names()).to_have_count(4);shot("07-final-visible")
  assert restored["tables"]["provisional_category_decisions"]==before["tables"]["provisional_category_decisions"]
  assert restored["assets"]==0 and restored["quick_check"]=="ok" and not restored["foreign_keys"]
  assert files()==physical and not errors,errors
  changed={k for k in before["tables"] if before["tables"][k]!=restored["tables"][k]}
  assert changed.issubset({"catalog_meta","provisional_visibility_decisions","provisional_manual_item_decisions","review_batches","restore_points","operation_journal","provisional_undo_events"}),changed
  assert len([t for t in trace if t["request"]["method"]=="scope.simple_batch_visibility_apply"])==3
  assert len([t for t in trace if t["request"]["method"]=="scope.simple_batch_visibility_undo"])==1
  (out/"result.json").write_text(json.dumps({"initial":before,"applied":applied,"undone":undone,"restored":restored,"physical_before_and_after":physical,"changed_tables":sorted(changed),"page_errors":errors,"manual_native_picker":"not tested; synthetic row","windows":"not tested"},ensure_ascii=False,indent=2))
  print("PASS production ordinary Chromium + actual Rust dispatcher: Ctrl/Shift/Ctrl+A, same-name explicit scope, right-click preview, cancel, mixed ignore, persistent whole undo, restore, reopen, unchanged files/category.")
 except Exception:
  shot("failure");(out/"page.txt").write_text(page.locator("body").inner_text());raise
 finally:
  (out/"trace.json").write_text(json.dumps(trace,ensure_ascii=False,indent=2));browser.close()

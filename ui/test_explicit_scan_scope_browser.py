"""Reproduce B's Windows picker/default-selection conflict in a real browser.
Only the Windows volume-picker API is simulated. The ordinary scan preparation,
run, status, cancel and SQLite are the same real compiled CLI/core on inert dirs.
Never pass real drive defaults to the scanner."""
import importlib.util,json,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("scope",Path(__file__).parents[1]/"qa/check-explicit-scan-scope.py")
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
exe=Path(os.environ["PANDIAN_LPM"]);dist=Path(__file__).with_name("dist")
with tempfile.TemporaryDirectory(prefix="pd-v78b-ui-") as t:
 base=Path(t);n=m.Driver(exe,base);dirs=m.fixture(base);ids=[n.add(p) for p in dirs]
 default=[{"id":None,"path":x,"depth":8} for x in ["C:\\","D:\\","E:\\"]]
 saved=[{"id":rid,"path":str(d),"depth":32} for rid,d in zip(ids,dirs)]
 state={"revision":0,"configured":False,"selected":default,"saved":[],"registered":saved};calls=[];remote=[];errors=[];mutate_receipt=[False]
 def handle(_source,cmd,args):
  if cmd=="navigation_status":return {"sequence":0,"result":{"status":"not_registered","matches":[]}}
  if cmd.startswith("plugin:event|"):return 1
  if cmd=="choose_scan_root":
   # Simulate user-selected native folder, with actual CLI registration for a
   # synthetic fixture; no drive root or arbitrary renderer path is accepted.
   folder=base/("Native chooser 中文 "+str(len(ids)));folder.mkdir()
   depth=args["depth"];rid=n.call("root","add",folder,"--depth",depth)["root_id"];ids.append(rid);dirs.append(folder)
   row={"id":rid,"path":str(folder),"depth":depth};state["registered"].append(row)
   state["saved"].append(row);state["selected"]=list(state["saved"]);state["configured"]=True;state["revision"]+=1
   return {"root_id":rid,"path":row["path"],"scanned":False}
  assert cmd=="rpc",cmd
  req=args["request"];method=req["method"];p=req["params"];calls.append((method,p))
  if method=="scope.view":
   v={"ok":True,"data":state|{"catalog_revision":n.rev(),"supported":True,"volumes":[{"path":x["path"],"available":True,"label":"synthetic picker suggestion"} for x in default]}}
  elif method=="scope.plan":
   v={"ok":True,"data":{"configured":state["configured"],"revision":state["revision"],"ready":[{"root":r} for r in state["selected"] if r["id"] in ids],"blocked":[]}}
  elif method=="scope.save":
   assert all(x["id"] in ids and x["path"] in [str(d) for d in dirs] for x in p["selected"]),("UNEXPECTED default save",p)
   assert p["expected_revision"]==state["revision"] and p["expected_catalog_revision"]==n.rev()
   # Actual CLI changes an exclusion on the unused synthetic root to advance
   # revision; only the platform-specific picker persistence itself is mocked.
   changed=n.call("root","set-exclusions",m.j({"root_id":ids[0],"paths":["never-present-"+str(state["revision"])],"expected_revision":n.rev(),"confirm":True}))
   state["revision"]+=1;state["configured"]=True;state["selected"]=p["selected"];state["saved"]=p["selected"]
   v={"ok":True,"data":{"scanned":False,"scope_revision":state["revision"],"global_revision":n.rev(),"saved_roots":p["selected"],"saved_root_ids":[r["id"] for r in p["selected"]]}}
  elif method=="roots.list":v=n.invoke("root","list")
  elif method=="system.health":v=n.invoke("health")
  elif method=="assets.search":v=n.invoke("search")
  elif method=="discovery.pending_segments":v=n.invoke("discovery","pending-segments")
  elif method=="discovery.prepare":
   assert all(x in ids for x in p["root_ids"]),("unexpected root",p)
   flags=["--expected-revision",p["expected_revision"],"--confirm"]
   if p.get("segmented"):flags.append("--segmented")
   v=n.invoke("discovery","prepare",*p["root_ids"],*flags,*(["--single-root",json.dumps(p["single_root"])] if "single_root" in p else []))
   if mutate_receipt[0] and v["ok"]:v["data"]["confirmed_root_ids"]=[ids[1]]
  elif method in ("discovery.run","discovery.status","discovery.cancel"):v=n.invoke("discovery",method.split(".")[1],p["task_id"])
  elif method in ("discovery.overview","discovery.list","discovery.environments","discovery.relations","discovery.exclusions"):
   v=n.invoke("discovery","query",m.j({"method":method,"params":p}))
  elif method=="roots.exclusions":v=n.invoke("root","exclusions",p["root_id"])
  elif method.startswith(("suite.","archive.","product.","resource.","environment.")):v=n.invoke(method.split(".")[0],method.split(".")[1],m.j(p))
  elif method=="git.scope":v=n.invoke("git","scope",m.j(p))
  else:raise AssertionError("Unexpected method "+method)
  return {"jsonrpc":"2.0","id":req["id"],**({"result":v["data"]} if v["ok"] else {"error":{"code":-32000,"message":v["error"]["message"],"data":{"internal_code":v["error"]["code"]}}})}
 with sync_playwright() as p:
  browser=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=browser.new_page(viewport={"width":1366,"height":900})
  page.on("pageerror",lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith("https://pandian-ui.invalid/"):remote.append(u);return r.abort()
   rel=u.removeprefix("https://pandian-ui.invalid/").split("?")[0];f=dist/(rel or "index.html")
   if ".." in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or "application/octet-stream")
  page.route("**/*",route);page.expose_binding("nativeCall",handle)
  page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};""")
  page.goto("https://pandian-ui.invalid/")
  dis=page.get_by_role("region",name="发现中心")
  page.get_by_role("navigation",name="主要功能").get_by_role("button",name="发现",exact=True).click()
  sel=dis.get_by_label("选择已保存扫描范围");start=dis.get_by_role("button",name="开始只读扫描",exact=True)
  expect(sel).to_be_enabled();expect(dis.get_by_label("本次确认范围")).to_contain_text("3 个范围")
  # Default full-disk suggestion remains visible but is not authority after choosing one.
  assert all(dis.get_by_text(x["path"],exact=True).count()>0 for x in default)
  sel.select_option(ids[0]);expect(dis.get_by_label("本次确认范围")).to_contain_text(str(dirs[0]))
  expect(dis.get_by_label("本次确认范围")).to_contain_text("不会保存或扫描下方默认盘符")
  expect(start).to_be_enabled();start.click()
  expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
  assert all(c[0]!="scope.save" for c in calls)
  assert [x[1]["root_ids"] for x in calls if x[0]=="discovery.prepare"]==[[ids[0]]]
  assert n.scan_sessions()==[(ids[0],)]
  page.screenshot(path=os.environ["PANDIAN_SCREENSHOT"],full_page=True)
  # Explicitly selecting batch mode then canceling modal cannot prepare/save/run defaults.
  dis.get_by_role("radio",name="扫描下方勾选的范围（开始前再确认）").check()
  page.once("dialog",lambda d:d.dismiss());start.click();page.wait_for_timeout(300)
  assert not any(x[0]=="scope.save" for x in calls)
  assert sum(x[0]=="discovery.prepare" for x in calls)==1
  # Actual user clears default and explicitly chooses the other two inert roots.
  dis.get_by_role("button",name="清空范围",exact=True).click()
  for d in dirs[1:]:dis.get_by_text(str(d),exact=True).filter(has=page.locator("input[type=checkbox]")).count() # label below
  for d in dirs[1:]:dis.locator("label.root-check").filter(has_text=str(d)).locator("input[type=checkbox]").check()
  expect(dis.get_by_label("本次确认范围")).to_contain_text("2 个范围")
  confirmation=[]
  def agree(d):confirmation.append(d.message);d.accept()
  page.once("dialog",agree);start.click()
  expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
  assert len(confirmation)==1 and all(str(d) in confirmation[0] for d in dirs[1:]) and str(dirs[0]) not in confirmation[0]
  assert [x[1]["root_ids"] for x in calls if x[0]=="discovery.prepare"][-1]==ids[1:]
  assert n.scan_sessions()==sorted([(x,) for x in ids])
  # Already saved bulk B/C remains unchanged while explicitly scanning A.
  saved_before=json.dumps(state,ensure_ascii=False,sort_keys=True)
  saves_before=sum(x[0]=="scope.save" for x in calls)
  sessions_before=n.sql("select count(*) from scan_sessions")[0][0]
  sel.select_option(ids[0]);expect(dis.get_by_label("本次确认范围")).to_contain_text(str(dirs[0]))
  start.click();expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
  assert n.sql("select count(*) from scan_sessions")==[(sessions_before+1,)]
  request=[x[1] for x in calls if x[0]=="discovery.prepare"][-1]
  assert request["root_ids"]==[ids[0]] and request["single_root"]=={"id":ids[0],"path":str(dirs[0]),"depth":32}
  assert sum(x[0]=="scope.save" for x in calls)==saves_before and json.dumps(state,ensure_ascii=False,sort_keys=True)==saved_before
  dis.get_by_role("radio",name="扫描下方勾选的范围（开始前再确认）").check()
  expect(dis.get_by_label("本次确认范围")).to_contain_text("2 个范围")
  confirmation=[];page.once("dialog",agree);start.click()
  expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
  assert [x[1]["root_ids"] for x in calls if x[0]=="discovery.prepare"][-1]==ids[1:]
  assert all(str(d) in confirmation[0] for d in dirs[1:]) and str(dirs[0]) not in confirmation[0]
  assert sum(x[0]=="scope.save" for x in calls)==saves_before and json.dumps(state,ensure_ascii=False,sort_keys=True)==saved_before
  # Adversarial IPC receipt cannot run mismatching root set, queued task is canceled.
  sel.select_option(ids[0]);mutate_receipt[0]=True
  run_before=sum(x[0]=="discovery.run" for x in calls);start.click()
  expect(dis).to_contain_text("准备回执与确认的具体范围不一致",timeout=30000)
  assert sum(x[0]=="discovery.run" for x in calls)==run_before
  assert sum(x[0]=="discovery.cancel" for x in calls)==1
  assert n.sql("select count(*) from tasks where status='canceled' and progress_done=0")==[(1,)]
  # Existing registered roots were initially absent from picker storage; actual
  # selection above adopted their exact IDs. New native chooser path has no
  # hidden drive authority and becomes a single explicit selection.
  mutate_receipt[0]=False
  pick=dis.get_by_role("button",name="添加另一个目录")
  expect(pick).to_be_enabled();before=n.scan_sessions();pick.click()
  expect(dis.get_by_label("本次确认范围")).to_contain_text("Native chooser 中文")
  assert n.scan_sessions()==before and n.rev()>0
  pick.click();expect(dis.get_by_label("本次确认范围")).to_contain_text("Native chooser 中文 4")
  assert n.scan_sessions()==before
  dis.get_by_role("button",name="清空范围",exact=True).click()
  for d in dirs[-2:]:dis.locator("label.root-check").filter(has_text=str(d)).locator("input[type=checkbox]").check()
  confirmation=[];page.once("dialog",agree);start.click()
  expect(dis.get_by_role("region",name="各根扫描结果")).to_be_visible(timeout=30000)
  assert [x[1]["root_ids"] for x in calls if x[0]=="discovery.prepare"][-1]==ids[-2:]
  assert all(str(d) in confirmation[0] for d in dirs[-2:]) and all(str(d) not in confirmation[0] for d in dirs[:-2])
  assert n.scan_sessions()==sorted([(x,) for x in ids])
  assert not remote and not errors,(remote,errors)
  print(m.j({"actual_chromium_cli_sqlite":True,"windows_picker_simulated":True,"single_no_default_save":True,"single_only_actual_selected_root":True,"batch_cancel_no_work":True,"explicit_two_other_roots":True,"native_picker_transport_two_custom_roots_exact_batch":True,"saved_bulk_unchanged_after_single_outside_and_bulk_return":True,"mismatching_receipt_canceled_before_run":True,"no_external_requests":True}))
  browser.close()

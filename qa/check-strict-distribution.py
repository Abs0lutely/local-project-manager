import tempfile,subprocess,json,sqlite3,sys
from pathlib import Path
exe=Path(sys.argv[1]).absolute(); corpus=Path(sys.argv[2]).absolute();sys.path.insert(0,str(corpus));import generate
cases=[("positive_en","en",True,None),("positive_zh","zh",True,None),("same_folder_only","en",False,"no-target"),("target_missing","en",False,"missing"),("independent_source","en",False,"independent"),("conditional_wrapper","en",False,"conditional"),("variable_wrapper","en",False,"variable"),("undocumented_wrapper","en",False,"undoc"),("missing_runtime","en",False,"runtime"),("maintenance_only","en",False,"maintenance"),("wrapper_target_other","en",False,"other"),("unreachable_after_exit","en",False,"early-exit"),("multiple_commands","en",False,"multi"),("near_name","en",False,"near"),("negative_statement","en",False,"neg"),("truncated_doc","en",False,"truncate"),("one_missing_named","en",False,"missing_named"),("multiple_targets","en",False,"multi_targets"),("question_not_assertion","en",False,"question"),("near_claim","en",False,"near_claim")]
out=[]
for label,layout,want,variant in cases:
 print("testing",label,file=sys.stderr,flush=True)
 with tempfile.TemporaryDirectory(prefix="pd-v62-") as t:
  tmp=Path(t);r=tmp/"root";r.mkdir();db=tmp/"db";db.mkdir();f=generate.Fixture(r,layout=="zh","fresh",r);generate.case(4,f)
  parent=next(x for x in r.iterdir() if x.is_dir());child=parent/"upstream"
  if variant=="no-target":
   for name in ("start-ui.bat","start-task.bat"):(parent/name).write_text("@echo off\nexit /b 0\n")
  if variant=="missing":(child/"server.py").unlink()
  if variant=="independent":
   (child/"README.md").write_text("Official portable edition from the publisher. Run start.cmd.\n");(child/"start.cmd").write_text("@echo off\nexit /b 0")
  if variant in ("conditional","variable","other"):
   text={"conditional":"@echo off\nif FALSE runtime\\python.exe upstream\\server.py\n","variable":"@echo off\nruntime\\python.exe %TARGET%\n","other":"@echo off\nruntime\\python.exe other\\server.py\n"}[variant]
   for name in ("start-ui.bat","start-task.bat"):(parent/name).write_text(text)
  if variant in ("early-exit","multi"):
   text="exit /b 0\nruntime\\python.exe upstream\\server.py" if variant=="early-exit" else "runtime\\python.exe upstream\\server.py\nruntime\\python.exe upstream\\server.py"
   for name in ("start-ui.bat","start-task.bat"):(parent/name).write_text(text)
  if variant in ("near","neg","truncate","missing_named","multi_targets","question","near_claim"):
   doc={"near":"Third-party repack by Test. Run old-start-ui.bat.","neg":"Third-party repack by Test. Do not run start-ui.bat.","truncate":"Third-party repack by Test. Run start-ui.bat.\n"+"#"*9000,"missing_named":"Third-party repack by Test. Run either start-ui.bat or absent.cmd.","multi_targets":"Third-party repack by Test. Run either start-ui.bat or start-task.bat.","question":"Third-party repack? Run start-ui.bat.","near_claim":"Third-party repackaged examples. Run start-ui.bat."}[variant]
   (parent/"README.md").write_text(doc)
   if variant=="multi_targets":
    other=parent/"another";other.mkdir();(other/"server.py").write_text("# inert");(other/"pyproject.toml").write_text("[project]\nname='other'");(parent/"start-task.bat").write_text("@echo off\nruntime\\python.exe another\\server.py\nexit /b 0")
  if variant=="undoc":(parent/"README.md").write_text("Third-party ready-to-run repack by Example. Run update.bat.\n")
  if variant=="runtime":(parent/"runtime/python.exe").unlink()
  if variant=="maintenance":
   for name in ("start-ui.bat","start-task.bat"):(parent/name).write_text("@echo off\nexit /b 0\n")
  def call(*a,ok=True):
   p=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,a)],capture_output=True,text=True,timeout=90);v=json.loads(p.stdout)
   if ok:assert v["ok"],v;return v["data"]
   return v
  def sql(q,*a):
   with sqlite3.connect(db/"catalog.sqlite3") as c:return c.execute(q,a).fetchall()
  call("init");rid=call("root","add",r,"--depth",12)["root_id"]
  def scan(seg=False):
   j=call("discovery","prepare",rid,"--confirm",*(["--segmented"] if seg else []))["task_id"]
   if seg:
    for _ in range(30):
     done=call("discovery","step",j)
     if done["status"]!="paused":break
   else:done=call("discovery","run",j)
   assert done["status"]=="completed",done;return done["results"][0]["session_id"]
  def rows(sid):return {json.loads(v)["path"]:(json.loads(v),tier,cid) for v,tier,cid in sql("select proposed_asset_json,tier,id from discovery_candidates where scan_id=?",sid)}
  sid=scan(seg=label=="positive_zh");data=rows(sid);p=parent.name;target=p+"/upstream"
  rel=call("discovery","query",json.dumps({"method":"discovery.relations","params":{"root_id":rid,"session_id":sid,"include_local_labels":True,"page":1,"page_size":100}}))
  edge=[e for e in rel["items"] if e["kind"]=="bundled_component"];row=data.get(target)
  if want:
   assert len(edge)==1 and row and row[0]["owner"]==p and row[0]["kind"]=="component" and row[1]=="excluded_log",(label,edge,data)
   assert int(row[0]["identity"]["file_id"],16)==child.stat().st_ino
   dto=call("discovery","query",json.dumps({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"include_local_labels":True}}}))
   c=next(x for x in dto["items"] if x["id"]==row[2]);assert c["reviewable"]==False and c["membership"]=="child"
   pin={"scan_id":sid,"candidate_id":row[2],"kind":"project","independent":True,"expected_revision":dto["revision"]}
   plan=call("review","pin-preview",json.dumps(pin));assert not call("review","pin-apply",json.dumps(pin|{"digest":plan["digest"],"confirm":False}),ok=False)["ok"]
   call("review","pin-apply",json.dumps(pin|{"digest":plan["digest"],"confirm":True}));sid2=scan();v=rows(sid2)[target][0]
   assert v["kind"]=="project" and v["owner"] is None and v["manual_decision"]["state"]=="retained_same_identity" and v["manual_decision"]["independent"],v
  else:assert not edge and (not row or row[0]["owner"] is None),(label,edge,data)
  assert sql("select count(*) from assets")==[(0,)]
  out.append({"case":label,"expected_owned":want,"physical_component_projected":bool(edge),"manual_independent_pin_confirmed":want,"unowned_candidate_visible":row is not None if not want else None,"auto_assets":0})
print(json.dumps({"cases":out,"passed":len(out),"positive":sum(x["expected_owned"] for x in out),"negative":sum(not x["expected_owned"] for x in out)},indent=2))

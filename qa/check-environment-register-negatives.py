import tempfile,sys,json,hashlib,shutil,sqlite3
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
out=[]
for label in ("marker_replaced","marker_symlink","new_other_marker","root_replaced","directory_replaced","new_exclusion","unknown_existing_same_path","active_new_scan","foreign_root"):
 with tempfile.TemporaryDirectory(prefix="pd-env-neg-") as t:
  root=Path(t);r,f=b.exact_case(None,generate,root,"en",3,"fresh");n=audit.Native(exe,root/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  s,*_=n.cycle(rid);sid=s["session_id"];p=next(p for p in f.expect["checks"]["environment_paths"] if (r/p/"pyvenv.cfg").exists());e=r/p;m=e/"pyvenv.cfg"
  state=lambda:n.call("environment","status",json.dumps({"root_id":rid,"session_id":sid,"include_local_labels":True}))
  i={"root_id":rid,"session_id":sid,"location_ref":hashlib.sha256(f"scope-location\0{sid}\0{p}".encode()).hexdigest(),"expected_revision":state()["revision"]}
  plan=n.call("environment","preview",json.dumps(i))
  if label=="marker_replaced":m.rename(root/"old");m.write_bytes((root/"old").read_bytes())
  if label=="marker_symlink":m.rename(root/"old");m.symlink_to(root/"old")
  if label=="new_other_marker":(e/"conda-meta").mkdir();(e/"conda-meta/history").write_text("new")
  if label=="root_replaced":r.rename(root/"old-root");shutil.copytree(root/"old-root",r)
  if label=="directory_replaced":e.rename(root/"old-env");shutil.copytree(root/"old-env",e)
  if label=="new_exclusion":n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[p],"expected_revision":i["expected_revision"],"confirm":True}))
  if label=="unknown_existing_same_path":
   with sqlite3.connect(root/"db/catalog.sqlite3") as c:c.execute("INSERT INTO environments(id,name,env_type,root_path,managed_by,created_at,updated_at)VALUES('existing','existing','venv',?,'user','old','old')",[str(e)])
  if label=="active_new_scan":n.prepare(rid)
  if label=="foreign_root":
   other=root/"other";other.mkdir();other_id=n.call("root","add",str(other),"--depth","32")["root_id"];i["root_id"]=other_id
  prior=n.query("select * from environments");failed=False
  try:n.call("environment","apply",json.dumps(i|{"digest":plan["digest"],"confirm":True}))
  except ValueError:failed=True
  assert failed and n.query("select * from environments")==prior and n.query("select count(*) from assets")==[(0,)],label
  out.append({"case":label,"commit_rejected":True,"prior_environments_unchanged":True,"auto_assets":0})
print(json.dumps({"passed":len(out),"cases":out},indent=2))

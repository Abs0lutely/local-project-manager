import tempfile,subprocess,json,sqlite3,sys,hashlib,base64,csv,os
from pathlib import Path
exe=Path(sys.argv[1]).absolute()
def hv(b):return "sha256="+base64.urlsafe_b64encode(hashlib.sha256(b).digest()).decode().rstrip("=")
for mode in ["member_bytes","peer_record_conflict","new_peer_directory"]:
 with tempfile.TemporaryDirectory(prefix="pd-rec-mutation-") as t:
  b=Path(t);r=b/"root";r.mkdir();db=b/"db";db.mkdir();pkg=r/"tools";pkg.mkdir()
  f=pkg/"tool1.exe";g=pkg/"tool2.exe";f.write_bytes(b"same physical bytes");g.write_bytes(f.read_bytes())
  def make(name,tool):
   d=r/(name+"-1.0.dist-info");d.mkdir();m=d/"METADATA";m.write_text(f"Metadata-Version: 2.1\nName: {name}\nVersion: 1.0\n")
   def row(p):raw=p.read_bytes();return [p.relative_to(r).as_posix(),hv(raw),str(len(raw))]
   rec=d/"RECORD"
   with rec.open("w",newline="") as stream:csv.writer(stream).writerows([row(tool),row(m),[rec.relative_to(r).as_posix(),"",""]])
   return rec
  a=make("demo",f);peer=make("other",g)
  def call(*x):
   z=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,x)],capture_output=True,text=True,timeout=90);v=json.loads(z.stdout);assert v["ok"],v;return v["data"]
  def sql(q,*args):
   with sqlite3.connect(db/"catalog.sqlite3") as c:return c.execute(q,args).fetchall()
  call("init");rid=call("root","add",r,"--depth",12)["root_id"];baseline=lambda:sql("select last_baseline_scan_id from scan_roots where id=?",rid)[0][0]
  j=call("discovery","prepare",rid,"--confirm")["task_id"];done=call("discovery","run",j);assert done["status"]=="completed";old=baseline()
  def edges(s):
   q=call("discovery","query",json.dumps({"method":"discovery.relations","params":{"root_id":rid,"session_id":s,"include_local_labels":True,"page":1,"page_size":100}}));return [x for x in q["items"] if x["kind"]=="distribution_member"]
  assert len(edges(old))==2
  j=call("discovery","prepare",rid,"--segmented","--confirm")["task_id"]
  for i in range(30):
   p=call("discovery","step",j)
   if p["segmented_progress"]["reason"]=="ready_to_revalidate":break
  else:raise AssertionError("not sealed")
  if mode=="new_peer_directory":make("third",f)
  else:
   path=f if mode=="member_bytes" else peer;st=path.stat();raw=path.read_bytes()
   changed=b"X"+raw[1:] if mode=="member_bytes" else raw.replace(b"tool2.exe",b"tool1.exe")
   assert len(changed)==len(raw) and changed!=raw
   path.write_bytes(changed);os.utime(path,ns=(st.st_atime_ns,st.st_mtime_ns));now=path.stat();assert now.st_ino==st.st_ino and now.st_mtime_ns==st.st_mtime_ns and now.st_size==st.st_size
  v=call("discovery","step",j);assert baseline()==old and sql("select count(*) from scan_sessions")==[(1,)]
  if mode=="new_peer_directory":assert v["status"]=="failed",v
  else:
   assert v["status"]=="paused" and v["segmented_progress"]["reason"]=="changed_subtree_requeued",v
   for i in range(30):
    v=call("discovery","step",j)
    if v["status"]!="paused":break
   assert v["status"]=="completed",v;sid=v["results"][0]["session_id"]
   q=edges(sid)
   assert len(q)==(1 if mode=="member_bytes" else 0),q
   # Physical observation remains retrievable even when a membership no longer qualifies.
   targets=call("review","pin-targets",json.dumps({"scan_id":sid,"query":"tool1.exe","include_local_labels":True,"page":0}))
   assert any("tool1.exe" in str(x) for x in targets["items"]),targets
  assert sql("select count(*) from assets")==[(0,)]
  print(json.dumps({"mode":mode,"old_baseline_preserved_at_change":True,"new_conflicting_membership_not_claimed":True,"no_auto_registration":True}),flush=True)

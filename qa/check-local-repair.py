import json,subprocess,tempfile,sqlite3,sys,os,hashlib,time
from pathlib import Path
exe=Path(sys.argv[1]).absolute()
def freeze(p):return hashlib.sha256(json.dumps(p,sort_keys=True).encode()).hexdigest()
def run(count,depth,wide_files=0):
 with tempfile.TemporaryDirectory(prefix="pd-v58-qa-") as path:
  t=Path(path);r=t/"root";r.mkdir();db=t/"catalog";db.mkdir()
  for i in range(count):
   f=r/f"project-{i:03d}";f.mkdir();(f/"pyproject.toml").write_text("[project]\nname='aaa'");(f/"server.py").write_text("# inert")
   if wide_files:
    folder=f/"files";folder.mkdir()
    for j in range(wide_files):(folder/f"item-{j:05}.dat").touch()
  deep=r/"project-000"/"a/b/c/d/e/f/g/h/i";deep.mkdir(parents=True)
  def call(*a):
   o=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,a)],capture_output=True,text=True,timeout=180)
   v=json.loads(o.stdout);assert v["ok"],v;return v["data"]
  call("init");rid=call("root","add",r,"--depth",depth)["root_id"]
  def stage():return call("discovery","prepare",rid,"--confirm","--segmented","--root-budgets",json.dumps([{"root_id":rid,"max_entries":15000,"max_ms":15000}]),"--revalidation-max-ms","60000")["task_id"]
  def converge(j,stop_at_ready=False):
   for _ in range(100):
    v=call("discovery","step",j);p=v["segmented_progress"]
    if stop_at_ready and p["reason"]=="ready_to_revalidate":return v
    if p.get("awaiting_depth_consent"):call("discovery","deepen",j,"--confirm")
    if v["status"]!="paused":return v
   raise RuntimeError("no convergence")
  def sql(k,args=()):
   with sqlite3.connect(db/"catalog.sqlite3") as conn:return conn.execute(k,args).fetchall()
  base=lambda:sql("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?",(rid,))[0][0]
  n=lambda table:sql("SELECT count(*) FROM "+table)[0][0]
  assert converge(stage())["status"]=="completed";prior=base();before_assets=n("assets")
  job=stage();assert converge(job,True)["segmented_progress"]["reason"]=="ready_to_revalidate"
  def state(j):return json.loads(sql("SELECT checkpoint_json FROM tasks WHERE id=?",(j,))[0][0])
  before=state(job);old=before["segmented_private"]["parts"];part={d["directory"]:freeze(d) for d in old}
  target=r/"project-000"/"pyproject.toml";stamp=target.stat();target.write_text("[project]\nname='bbb'");os.utime(target,ns=(stamp.st_atime_ns,stamp.st_mtime_ns));new=target.stat();assert new.st_mtime_ns==stamp.st_mtime_ns and new.st_size==stamp.st_size
  p=call("discovery","step",job);assert p["status"]=="paused" and p["segmented_progress"]["reason"]=="changed_subtree_requeued",p
  after=state(job);stored=after["segmented_private"];kept={d["directory"]:freeze(d) for d in stored["parts"]};discarded=set(part)-set(kept)
  assert kept and all(part[k]==v for k,v in kept.items()) and "." in kept and "project-001" in kept
  assert discarded and all(k=="project-000" or k.startswith("project-000/") for k in discarded)
  assert len(stored["cursor"]["pending"])==1 and stored["cursor"]["pending"][0][0]=="project-000"
  assert base()==prior and n("scan_sessions")==1 and n("assets")==before_assets
  count1=p["segmented_progress"]["entries_enumerated"]
  end=converge(job);assert end["status"]=="completed",end;assert base()!=prior and n("scan_sessions")==2 and n("assets")==before_assets
  result={"fixture":{"width":count,"depth_setting":depth,"files_per_branch":wide_files},"retained":len(kept),"discarded":len(discarded),"all_kept_byte_equal":True,"only_target_requeued":True,"first_entries":count1,"total_entries":end["segmented_progress"]["entries_enumerated"],"final_status":end["status"],"original_baseline_preserved_until_publish":True,"new_session_count":2,"auto_registered_delta":n("assets")-before_assets,"safe_same_size_same_mtime":True}
  if not wide_files:
   prior=base();job=stage();assert converge(job,True)["segmented_progress"]["reason"]=="ready_to_revalidate"
   (r/"project-000"/"created").mkdir();x=call("discovery","step",job);assert x["segmented_progress"]["reason"]=="changed_subtree_requeued",x
   assert call("discovery","cancel",job)["status"]=="canceled";assert base()==prior and n("scan_sessions")==2
   job=stage();assert converge(job,True)["segmented_progress"]["reason"]=="ready_to_revalidate"
   (r/"new-root-file").touch();x=call("discovery","step",job);assert x["status"]=="failed",x;assert base()==prior
   job=stage();assert converge(job,True)["segmented_progress"]["reason"]=="ready_to_revalidate"
   outside=t/"outside";outside.mkdir();(r/"project-000").rename(outside/"old");(r/"project-000").symlink_to(outside/"old",target_is_directory=True)
   x=call("discovery","step",job);assert x["status"]=="failed",x;assert base()==prior
   result.update(cancel_kept_baseline=True,root_change_closed=True,symlink_substitution_closed=True)
  print(json.dumps(result),flush=True)
run(3,12);run(500,12);run(12,12,2001)

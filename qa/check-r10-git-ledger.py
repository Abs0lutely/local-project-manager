import tempfile,sys,json,sqlite3,subprocess,os
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(f):
 try:f()
 except ValueError:return True
 return False
def git(path,*args):subprocess.run(["git","-C",str(path),*args],check=True,capture_output=True,encoding="utf-8")
out=[]
for layout in ("en","zh"):
 with tempfile.TemporaryDirectory(prefix="pd-r10-") as temp:
  base=Path(temp);r,f=b.exact_case(None,generate,base,layout,10,"fresh");n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  want={a["path"]:a for a in f.expect["checks"]["deployments"]};fork=f.expect["checks"]["independent_fork"];main=next(p for p,g in want.items() if g["branch"]=="main");clone=next(p for p,g in want.items() if g["branch"]=="experimental");work=next(p for p,g in want.items() if g["branch"]=="maintain")
  s,rows,_,_=n.cycle(rid);sid=s["session_id"]
  assert {x["path"] for x in rows if x["tier"]=="auto_recommended"}==set(want)
  def scope(s,labels=True):return n.call("git","scope",json.dumps({"root_id":rid,"session_id":s,"include_local_labels":labels}))
  def counts():return [n.query(f"SELECT count(*) FROM {t}")[0][0] for t in ("assets","deployments","git_repos")]
  st=scope(sid);assert st["can_register"] and counts()==[0,0,0],st
  m={x["path"]:x for x in st["items"]};assert set(m)==set(want) and all(m[p]["branch"]==g["branch"] and m[p]["dirty"] is g["dirty"] for p,g in want.items()),m
  assert m[work]["is_worktree"] and m[work]["owner"]==main and not m[clone]["is_worktree"]
  assert m[main]["remote_url"]==m[clone]["remote_url"] and m[fork]["remote_url"]!=m[main]["remote_url"]
  def pre(s,merge,action="register"):
   i={"root_id":rid,"session_id":s,"expected_revision":scope(s)["revision"],"action":action,"merge_same_origin":merge}
   p=n.call("git","workspace-preview",json.dumps(i));return i,p
  def apply(i,p,confirm=True):return n.call("git","workspace-apply",json.dumps(i|{"digest":p["digest"],"confirm":confirm}))
  def undo(res,confirm=True):return n.call("review","undo",json.dumps({"batch_id":res["batch_id"],"expected_revision":res["global_revision"],"confirm":confirm}))
  # Conservative default: same remote not alone sufficient; physical worktree
  # shares its actually verified common directory, explicit user confirmation.
  i,p=pre(sid,False);assert p["new_assets"]==3 and p["deployment_count"]==4 and sorted(map(len,p["groups"]))==[1,1,2]
  assert reject(lambda:apply(i,p,False)) and reject(lambda:apply(i,p|{"digest":"0"*64})) and counts()==[0,0,0]
  a=apply(i,p);assert counts()==[3,4,4] and reject(lambda:apply(i,p))
  assert reject(lambda:undo(a,False));undo(a);assert counts()==[0,0,0] and all((r/p).is_dir() for p in want)
  # Explicit same-origin project grouping; still four independent deployments.
  i,p=pre(sid,True);assert p["new_assets"]==2 and p["deployment_count"]==4 and sorted(map(len,p["groups"]))==[1,3]
  a=apply(i,p);assert counts()==[2,4,4] and n.call("search")["total_assets"]==2
  data=n.call("git","inspect","{}");assert len(data["items"])==4 and not data["network_used"]
  db=n.query("SELECT d.canonical_path,d.asset_id,d.id,g.id,g.common_git_dir,g.is_worktree,g.current_branch,g.head_commit,g.remote_url,g.sync_state,g.local_work_detail_json FROM deployments d JOIN git_repos g ON g.deployment_id=d.id ORDER BY d.id")
  dbmap={Path(x[0]).relative_to(r).as_posix():x for x in db};assert set(dbmap)==set(want)
  for path,row in dbmap.items():
   d=json.loads(row[10]);assert row[6]==want[path]["branch"] and d["dirty"] is want[path]["dirty"] and row[9]=="unknown" and not d["remote_verified_online"]
   oid=subprocess.run(["git","-C",str(r/path),"rev-parse","HEAD"],check=True,capture_output=True,encoding="utf-8").stdout.strip();assert row[7]==oid
   assert d["identity"]["file_id"]==format((r/path).stat().st_ino,"x")
  assert dbmap[main][1]==dbmap[clone][1]==dbmap[work][1]!=dbmap[fork][1]
  assert dbmap[main][4]==dbmap[work][4]!=dbmap[clone][4] and dbmap[work][5]==1
  assert dbmap[main][8]==dbmap[clone][8] and dbmap[fork][8]!=dbmap[main][8]
  locations=n.call("asset","show",dbmap[main][1])["locations"];assert len(locations)==3 and {x["git"]["branch"] for x in locations}=={"main","experimental","maintain"}
  assert n.query("SELECT count(*) FROM entrypoints WHERE requires_review<>1")==[(0,)]
  s2,_,_,_=n.cycle(rid);sid2=s2["session_id"];st2=scope(sid2);assert not st2["can_register"] and all(x["status"]=="registered" for x in st2["items"]),st2
  assert n.query("SELECT d.canonical_path,d.asset_id,d.id,g.id,g.common_git_dir,g.is_worktree,g.current_branch,g.head_commit,g.remote_url,g.sync_state,g.local_work_detail_json FROM deployments d JOIN git_repos g ON g.deployment_id=d.id ORDER BY d.id")==db
  assert reject(lambda:undo(a))
  # Real Git mutation solely within generated synthetic test repo: branch A
  # changes, B's actual dirty flag remains, shared worktree branch independent.
  git(r/main,"checkout","-qb","new-lab-branch")
  s3,_,_,_=n.cycle(rid);sid3=s3["session_id"];st3=scope(sid3);assert st3["can_refresh"] and {x["path"] for x in st3["items"] if x["status"]=="changed"}=={main},st3
  i,p=pre(sid3,False,"refresh");assert p["new_assets"]==0 and p["deployment_count"]==4
  refreshed=apply(i,p);assert counts()==[2,4,4]
  get=lambda:n.query("SELECT d.canonical_path,g.current_branch,g.local_work_detail_json FROM deployments d JOIN git_repos g ON g.deployment_id=d.id")
  new={Path(path).relative_to(r).as_posix():(branch,json.loads(detail)["dirty"]) for path,branch,detail in get()}
  assert new[main]==("new-lab-branch",False) and new[clone]==("experimental",True) and new[work]==("maintain",False)
  undo(refreshed);back={Path(path).relative_to(r).as_posix():(branch,json.loads(detail)["dirty"]) for path,branch,detail in get()};assert back[main]==("main",False) and back[clone]==("experimental",True)
  # Explicit partial scope preserves prior formal records, not inferred absence.
  n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[clone],"expected_revision":scope(sid3)["revision"],"confirm":True}))
  s4,_,_,_=n.cycle(rid);st4=scope(s4["session_id"],False);assert not st4["can_register"] and not st4["can_refresh"] and len(st4["historical"])==4 and all(x["label"] is None for x in st4["historical"]) and counts()==[2,4,4]
  assert b.baseline(n,rid)==sid3
  out.append({"layout":layout,"frozen_original":True,"four_real_deployments_git_repos":True,"two_clones_not_auto_grouped":True,"user_confirmed_same_origin_three_deployments_one_asset":True,"fork_independent_asset":True,"physical_common_git_dir_shared_only_worktree":True,"actual_branch_commit_and_dirty_independent":True,"library_expands_three_deployments":True,"all_runtime_entries_locked":True,"refresh_and_undo_only_git_metadata":True,"same_rescan_no_duplicates":True,"partial_unknown_preserves_four":True,"not_fetched_or_executed_by_product":True})
print(json.dumps({"passed":len(out),"cases":out},ensure_ascii=False,indent=2))

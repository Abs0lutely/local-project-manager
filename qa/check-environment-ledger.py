import sqlite3,json,tempfile,sys,hashlib,shutil
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def fails(f):
 try:f()
 except ValueError:return True
 return False
results=[]
for layout in ('en','zh'):
 with tempfile.TemporaryDirectory(prefix="pd-r03-ledger-") as t:
  root=Path(t);r,f=b.exact_case(None,generate,root,layout,3,"fresh")
  n=audit.Native(exe,root/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  expected=f.expect["checks"]["environment_paths"];main=f.expect["main"][0]["path"]
  def ledger(s,labels=True):return n.call("environment","status",json.dumps({"root_id":rid,"session_id":s,"include_local_labels":labels}))
  def env(s):return n.formal("discovery.environments",{"root_id":rid,"session_id":s,"page":1,"page_size":100,"include_local_labels":True})
  def alias(s,p):return hashlib.sha256(f"scope-location\0{s}\0{p}".encode()).hexdigest()
  def select(s,p):return {"root_id":rid,"session_id":s,"location_ref":alias(s,p),"expected_revision":ledger(s)["revision"]}
  def preview(intent):return n.call("environment","preview",json.dumps(intent))
  def apply(intent,plan,confirm):return n.call("environment","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":confirm}))
  def undo(receipt,confirm):return n.call("environment","undo",json.dumps({"batch_id":receipt["batch_id"],"expected_revision":receipt["global_revision"],"confirm":confirm}))
  def counts():return [n.query(f"select count(*) from {x}")[0][0] for x in ('environments','assets')]
  s,rows,cov,panel=n.cycle(rid);sid=s["session_id"];assert counts()==[0,0]
  e=env(sid);assert e["total_matches"]==2 and {x["location_ref"] for x in e["items"]}=={alias(sid,p) for p in expected}
  assert all(x["nested_files_observed"]==2 for x in e["items"])
  assert len(rows)==1 and rows[0]["path"]==main and rows[0]["kind"]=="cli_tool"
  st=ledger(sid);assert st["can_register"] and {x["status"] for x in st["items"]}=={"unregistered"},st
  i=select(sid,expected[0]);p=preview(i);assert p["new_environment_count"]==1 and p["new_asset_count"]==0
  assert fails(lambda:apply(i,p,False)) and fails(lambda:apply(i,{"digest":"0"*64},True)) and counts()==[0,0]
  first=apply(i,p,True);assert counts()==[1,0] and fails(lambda:apply(i,p,True));assert fails(lambda:undo(first,False))
  u=n.call("review","undo",json.dumps({"batch_id":first["batch_id"],"expected_revision":first["global_revision"],"confirm":True}));assert u["restored_environments"]==1 and counts()==[0,0] and (r/expected[0]).is_dir()
  assert fails(lambda:undo(first,True))
  i=select(sid,expected[0]);first=apply(i,preview(i),True)
  j=select(sid,expected[1]);second=apply(j,preview(j),True)
  assert counts()==[2,0] and fails(lambda:undo(first,True))
  assert fails(lambda:preview(select(sid,expected[0])))
  db=n.query("select id,name,env_type,root_path,managed_by,interpreter_path,version,metadata_json from environments order by root_path")
  assert {row[3] for row in db}=={str(r/p) for p in expected}
  for row in db:
   meta=json.loads(row[7]);rel=meta["relative_path"];assert row[4]=="user" and row[5:7]==(None,None)
   assert meta["root_id"]==rid and meta["source_session_id"]==sid and meta["explicit_user_confirmation"] and not meta["runtime_verified"]
   assert meta["directory_identity"]["file_id"] and meta["marker_identity"]["file_id"] and meta["directory_identity"]!=meta["marker_identity"] and meta["root_identity"]["volume_id"]==meta["directory_identity"]["volume_id"]
   assert row[2]==("conda" if (r/rel/"conda-meta/history").exists() else "venv")
  ids={row[0] for row in db};assert ids=={first["environment_id"],second["environment_id"]}
  # Same root independent tool remains actual main and confirmation separately writes one asset.
  rev=ledger(sid)["revision"];intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"cli_tool","include_local_labels":True},"expected_revision":rev},"action":"accept"}
  plan=n.call("review","preview",json.dumps(intent));assert plan["eligible_before_disk_check"]==1
  assert fails(lambda:n.call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":False})))
  n.call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":True}));assert counts()==[2,1] and n.call("search")["total_assets"]==1
  # New complete scan recognizes exact same identities without rewriting rows.
  s2,_,_,_=n.cycle(rid);sid2=s2["session_id"];st=ledger(sid2);assert st["can_register"] and {x["environment_id"] for x in st["items"]}==ids and {x["status"] for x in st["items"]}=={"registered"} and not st["historical"],st
  assert n.query("select id,name,env_type,root_path,managed_by,interpreter_path,version,metadata_json from environments order by root_path")==db
  assert fails(lambda:preview(select(sid,expected[0])))
  # Replace one directory with distinct physical objects, preserving old objects outside root.
  old=r/expected[0];retired=root/"retired";old.rename(retired);shutil.copytree(retired,old)
  s3,_,_,_=n.cycle(rid);sid3=s3["session_id"];st=ledger(sid3)
  assert {x["status"] for x in st["items"]}=={"registered","conflict"} and len(st["historical"])==1,st
  assert fails(lambda:preview(select(sid3,expected[0]))) and counts()==[2,1]
  # Explicitly exclude affected branch; previous entries remain historical, no false deletion.
  x=n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[expected[0]],"expected_revision":ledger(sid3)["revision"],"confirm":True}))
  assert not ledger(sid3)["can_register"]
  s4,_,_,_=n.cycle(rid);sid4=s4["session_id"];st=ledger(sid4);assert not st["can_register"] and len(st["historical"])==2 and counts()==[2,1] and b.baseline(n,rid)==sid3,st
  assert all(x["display_name"] is None for x in ledger(sid4,False)["historical"])
  assert n.query("select id,name,env_type,root_path,managed_by,interpreter_path,version,metadata_json from environments order by root_path")==db
  assert n.query("select count(*) from operation_journal where operation_type='environment.register'")==[(3,)]
  assert n.query("select count(*) from operation_journal where operation_type='environment.undo'")==[(1,)]
  results.append({"layout":layout,"exact_original_frozen":True,"formal_environments":2,"nested_tools":4,"main_assets":1,"before_confirm_no_writes":True,"confirm_replay_rejected":True,"undo_safe_and_stale_rejected":True,"same_identity_rescan_no_duplicates_or_mutation":True,"changed_identity_conflict_prior_preserved":True,"partial_scope_prior_preserved_unknown":True,"anonymous_prior_names_hidden":True,"actual_journal_registers":3,"actual_journal_undos":1})
print(json.dumps({"passed":len(results),"cases":results},ensure_ascii=False,indent=2))

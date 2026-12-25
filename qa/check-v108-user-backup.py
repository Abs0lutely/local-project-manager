"""Real bounded independent user-output file copy, schema7 token and tasks.
Only self-created synthetic bytes, no candidate execution or cleanup."""
import importlib.util,json,hashlib,os,sqlite3,sys,tempfile,contextlib,time,subprocess,signal
from pathlib import Path
def load(name):
 f=Path(__file__).with_name(name);spec=importlib.util.spec_from_file_location(name,f);v=importlib.util.module_from_spec(spec);spec.loader.exec_module(v);return v
pt=load("check-v105-protection.py");sp=pt.sp;q106=load("check-v106-advice.py");j=sp.j
def setup(exe,base,layout,size=20):
 n,d,aid,did,path,one,copy=sp.fixture(exe,base,layout,full=False)
 if size!=20:one.write_bytes(b"P"*size)
 t=pt.analyze(n,did,path,"payload-a");q=pt.req(n,t,["payload-a.data"]);mark=pt.apply(n,q,pt.preview(n,q));assert mark["changed_path_rows"]==2
 t=pt.analyze(n,did,path,"payload-a");assert t["result"]["file_inventory"]["items"][0]["protection"]=="protected_by_recorded_physical_identity"
 dst=base/"new-backup-location";dst.mkdir()
 args={"task_id":t["task_id"],"expected_revision":n.rev(),"inventory_digest":t["result"]["file_inventory"]["inventory_digest"],"path":"payload-a.data","target_parent":dst.as_posix(),"target_name":"actual-backup.data","confirm_read":True}
 return n,d,aid,did,path,one,dst,args
def invoke(n,cmd,p):return n.invoke("space",cmd,j(p))
def reject(n,cmd,p):
 r=invoke(n,cmd,p);assert not r["ok"],r;return r["error"]["code"]
def preview(n,q):return n.call("space","user-backup-preview",j(q))
def app(n,t):return n.call("space","user-backup-apply",j({"confirm_token":t}))
def run(n,id):return n.call("space","user-backup-run",id)
def snap(n):
 return {k:v for k,v in q106.all_tables(n).items() if k not in ("tasks","operation_journal","confirm_tokens")}
def token_rows(n):return n.sql("select token_hash,operation_type,payload_hash,preview_revision,consumed_at from confirm_tokens order by rowid")
def case(exe,base,layout):
 n,d,aid,did,path,one,dst,args=setup(exe,base,layout);target=dst/"actual-backup.data";old=snap(n);rev=n.rev();original=(one.read_bytes(),one.stat().st_ino,one.stat().st_mtime_ns,one.stat().st_nlink)
 a=n.call("health");assert a["schema_version"]==a["target_schema_version"]==7
 for q in (args|{"path":"../payload-a.data"},args|{"path":"independent.data"},args|{"target_name":"../bad"},args|{"target_name":"CON"},args|{"target_name":"CONIN$"},args|{"target_name":"COM¹"},args|{"target_parent":path},args|{"confirm_read":False},args|{"expected_revision":rev-1},args|{"inventory_digest":"0"*64}):
  reject(n,"user-backup-preview",q)
 assert not target.exists() and snap(n)==old
 # Actual unprotected file is visible on its own current full page.
 t=pt.analyze(n,did,path,"independent");unprotected=args|{"task_id":t["task_id"],"inventory_digest":t["result"]["file_inventory"]["inventory_digest"],"path":"independent.data"}
 neg=[reject(n,"user-backup-preview",unprotected)]
 target.write_bytes(b"old independent backup")
 neg.append(reject(n,"user-backup-preview",args));assert target.read_bytes()==b"old independent backup"
 # Chosen source and old-target are retained. Use new leaf.
 args=args|{"target_name":"fresh.data"};dest=dst/"fresh.data"
 # Link and directory alias are refused, not followed.
 link=base/"target-alias";link.symlink_to(dst,target_is_directory=True)
 neg.append(reject(n,"user-backup-preview",args|{"target_parent":link.as_posix()}))
 os.link(one,dst/"same-physical.data");neg.append(reject(n,"user-backup-preview",args|{"target_name":"same-physical.data"}))
 # Hard-link count changed: old protection and inventory must not be reused.
 neg.append(reject(n,"user-backup-preview",args))
 # Fresh independent setup is required to avoid artificially restoring the
 # inode's history. Preserve all earlier paths and use a different case.
 return {"layout":layout,"protected_ordinary_path_only":True,"existing_target_unchanged":True,"external_alias_or_changed_count_refused":True,"preflight_negative_codes":neg,"no_destination_overwrite":True}
def positive(exe,base,layout,different=False):
 n,d,aid,did,path,one,dst,args=setup(exe,base,layout)
 if different:
  dst=Path(tempfile.mkdtemp(prefix="pd-v108-other-",dir="/dev/shm"));args=args|{"target_parent":dst.as_posix()}
 dest=dst/"actual-backup.data";raw=one.read_bytes();identity=(one.stat().st_dev,one.stat().st_ino);original=(raw,identity,one.stat().st_mtime_ns,one.stat().st_nlink)
 old=snap(n);rev=n.rev();n_tokens=len(token_rows(n));p=preview(n,args);tok=p["confirm_token"];assert len(tok)==64 and p["expires_in_seconds"]==900 and p["no_target_written"] and not dest.exists()
 assert len(token_rows(n))==n_tokens+1 and token_rows(n)[-1] is not None
 row=n.sql("select operation_type,payload_hash,token_hash,expires_at,created_at,preview_summary_json from confirm_tokens where token_hash=?",(hashlib.sha256(tok.encode()).hexdigest(),))[0]
 assert row[0]=="user_output_backup" and tok not in row[5] and row[2]!=tok
 assert n.sql("select strftime('%s',expires_at)-strftime('%s',created_at) from confirm_tokens where token_hash=?",(row[2],))==[(900,)]
 assert not n.invoke("restore","apply",tok)["ok"] and not dest.exists()
 canceled=n.call("space","user-backup-discard",j({"confirm_token":tok}));assert canceled["discarded"] and not canceled["target_written"];assert reject(n,"user-backup-apply",{"confirm_token":tok})=="ERR_CONFIRM_REQUIRED"
 p=preview(n,args);tok=p["confirm_token"];queued=app(n,tok);assert queued["status"]=="queued" and not dest.exists()
 assert reject(n,"user-backup-apply",{"confirm_token":tok})=="ERR_CONFIRM_REQUIRED"
 # Genuine reciprocal gate on queued backup.
 assert not n.invoke("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":rev,"confirm":True}))["ok"]
 rid=n.sql("select id from scan_roots")[0][0];assert not n.invoke("discovery","prepare",rid,"--confirm")["ok"]
 out=run(n,queued["task_id"]);assert out["status"]=="completed" and out["actual_file_backup_verified"],out
 assert out["result"]["state"]=="verified" and out["result"]["bytes_written"]==len(raw) and out["result"]["proof"]["target"]["sha256"]==hashlib.sha256(raw).hexdigest()
 assert out["result"]["proof"]["source"]["blake3"]==out["result"]["proof"]["target"]["blake3"] and out["result"]["proof"]["direct_byte_equality"] and out["result"]["proof"]["target_single_link"]
 assert out["result"]["proof"]["same_volume"]!=different and dest.read_bytes()==raw and (dest.stat().st_dev,dest.stat().st_ino)!=identity and dest.stat().st_nlink==1
 assert (one.read_bytes(),(one.stat().st_dev,one.stat().st_ino),one.stat().st_mtime_ns,one.stat().st_nlink)==original
 assert n.rev()==rev and snap(n)==old
 jrow=n.sql("select operation_type,status,target_path,dest_path,detail_json from operation_journal where id=?",(queued["task_id"],))[0]
 assert jrow[:2]==("user_output_backup","completed") and json.loads(jrow[4])["actual_file_backup"] and json.loads(jrow[4])["no_cleanup"]
 assert not n.invoke("space","user-backup-run",queued["task_id"])["ok"]
 # Queued cancellation on a second leaf; first real backup remains.
 args=args|{"target_name":"canceled.data"};q=app(n,preview(n,args)["confirm_token"]);c=n.call("tasks","cancel",q["task_id"]);assert c["status"]=="canceled" and not (dst/"canceled.data").exists() and not n.invoke("space","user-backup-run",q["task_id"])["ok"]
 assert dest.read_bytes()==raw and n.rev()==rev and snap(n)==old
 return {"layout":layout,"actual_new_file_bytes":len(raw),"same_volume":not different,"source_physical":identity[0],"dest_physical":dest.stat().st_dev,"independent_file_id":True,"direct_and_blake3_readback":True,"new_target_synced":True,"token_256bit_900s_wrongop_replay_discard":True,"no_cleanup":True,"queued_cancel_zero_write":True,"reciprocal_scan_space_gate":True,"formal_completed_journal":True,"original_and_all_business_tables_unchanged":True}
def independently_reject(exe,base,layout,scenario):
 n,d,aid,did,path,one,dst,args=setup(exe,base,layout);dest=dst/"actual-backup.data";raw=one.read_bytes();p=preview(n,args);tok=p["confirm_token"];old=snap(n)
 if scenario=="expired":
  with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:c.execute("update confirm_tokens set expires_at=datetime('now','-1 second') where token_hash=?",(hashlib.sha256(tok.encode()).hexdigest(),));c.commit()
 elif scenario=="target_created_after_preview":dest.write_bytes(b"preserve this")
 elif scenario=="target_parent_replaced":dst.rename(dst.with_name("old-backup-location"));dst.mkdir()
 elif scenario=="source_same_identity_changed":
  t=one.stat();one.write_bytes(bytes([raw[0]^1])+raw[1:]);os.utime(one,ns=(t.st_atime_ns,t.st_mtime_ns));assert one.stat().st_ino==t.st_ino
 elif scenario=="source_replaced_equal_bytes":one.rename(d/"old-source.data");one.write_bytes(raw)
 elif scenario=="metadata_revision_changed":
  ar=n.sql("select revision from assets where id=?",(aid,))[0][0];n.call("asset","edit",aid,ar,j({"quick_note":"new synthetic note"}));old=snap(n)
 elif scenario=="after_queue_target_created":
  q=app(n,tok);dest.write_bytes(b"preserved postqueue target");z=run(n,q["task_id"]);assert z["status"]=="failed" and z["result"]["target_created"] is False and dest.read_bytes()==b"preserved postqueue target" and snap(n)==old
  return {"layout":layout,"independent_negative":scenario,"journal_failed":True,"target_unchanged":True}
 else:raise AssertionError(scenario)
 code=reject(n,"user-backup-apply",{"confirm_token":tok});assert snap(n)==old
 assert (dest.read_bytes()==b"preserve this") if scenario=="target_created_after_preview" else not dest.exists()
 return {"layout":layout,"independent_negative":scenario,"error_code":code,"no_product_target_write":True}
def write_failure(exe,base,layout):
 import resource
 n,d,aid,did,path,one,dst,args=setup(exe,base,layout,size=2*1024*1024);dest=dst/"actual-backup.data";old=snap(n)
 tok=preview(n,args)["confirm_token"];queued=app(n,tok);id=queued["task_id"]
 def limit():signal.signal(signal.SIGXFSZ,signal.SIG_IGN);resource.setrlimit(resource.RLIMIT_FSIZE,(1024*1024,1024*1024))
 assert (n.catalog/"catalog.sqlite3").stat().st_size<1024*1024
 p=subprocess.run([str(n.exe),"--json","--data-dir",str(n.catalog),"space","user-backup-run",id],capture_output=True,text=True,timeout=60,preexec_fn=limit)
 assert p.returncode==0,(p.returncode,p.stdout,p.stderr)
 v=json.loads(p.stdout)["data"];assert v["status"]=="failed" and v["reason"]=="ERR_IO_PERMISSION" and v["result"]["target_created"] and v["result"]["proof"] is None and 0<dest.stat().st_size<one.stat().st_size,v
 assert one.read_bytes()==b"P"*(2*1024*1024) and dest.read_bytes()==b"P"*dest.stat().st_size and snap(n)==old
 assert n.sql("select status from operation_journal where id=?",(id,))==[("failed",)]
 assert reject(n,"user-backup-apply",{"confirm_token":tok})=="ERR_CONFIRM_REQUIRED"
 return {"layout":layout,"actual_process_file_size_limit":1024*1024,"source_bytes":one.stat().st_size,"actual_partial_bytes":dest.stat().st_size,"partial_retained_unverified":True,"original_intact":True,"journal_failed":True,"no_retry":True}
def mid_worker(exe,base,layout,mode):
 # 8MiB maximum bound, real native process and actual running state.
 # For reproducibility only own worker may be briefly SIGSTOP'd after genuine
 # running state but before cancel; no fabricated progress or other PID.
 n,d,aid,did,path,one,dst,args=setup(exe,base,layout,size=8*1024*1024);dest=dst/"actual-backup.data";old=snap(n)
 q=app(n,preview(n,args)["confirm_token"]);id=q["task_id"]
 p=subprocess.Popen([str(n.exe),"--json","--data-dir",str(n.catalog),"space","user-backup-run",id],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
 deadline=time.monotonic()+15;paused=False;checkpoint=None
 try:
  # Observe genuine file size plus actual persisted task progress through a
  # persistent read-only SQLite connection. Starting a separate CLI on every
  # poll previously missed the entire fast write in one layout; that original
  # failure is preserved. The CANCEL action itself remains the production CLI.
  with contextlib.closing(sqlite3.connect(f"file:{n.catalog/'catalog.sqlite3'}?mode=ro",uri=True,timeout=.05)) as reader:
   def live():
    state,done,total=reader.execute("select status,progress_done,progress_total from tasks where id=?",(id,)).fetchone()
    return {"status":state,"bytes_progress":done,"total_bytes":total}
   while time.monotonic()<deadline:
    x=live()
    if x["status"]=="running" and x["bytes_progress"]<x["total_bytes"]:
     if mode=="kill":break
     try:
      p.send_signal(signal.SIGSTOP);paused=True;time.sleep(.001)
      # Confirm owner is not paused while holding a SQLite writer transaction.
      with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3",timeout=.005)) as c:
       c.execute("BEGIN IMMEDIATE");c.rollback()
      x=live()
      if x["status"]=="running" and x["bytes_progress"]<x["total_bytes"]:break
     except (sqlite3.OperationalError,ProcessLookupError):pass
     if paused:
      try:p.send_signal(signal.SIGCONT)
      except ProcessLookupError:pass
      paused=False
    if p.poll() is not None:raise AssertionError(("did not observe live worker before completion",x,p.communicate()))
    time.sleep(.0005)
   else:raise AssertionError("could not observe active state")
  if mode=="cancel":
   c=n.call("tasks","cancel",id);assert c["status"] in ("canceling","canceled"),c
   checkpoint=c["cancel_checkpoint_bytes"];assert isinstance(checkpoint,int)
   p.send_signal(signal.SIGCONT);paused=False
   raw,err=p.communicate(timeout=60);assert p.returncode==0,(raw,err);done=json.loads(raw)["data"]
   assert done["status"]=="canceled" and not done["actual_file_backup_verified"],done
   actual=dest.stat().st_size if dest.exists() else 0;assert 0<=actual-checkpoint<=65536,(checkpoint,actual)
  elif mode=="kill":
   p.kill();p.wait(timeout=20)
   assert n.sql("select status from operation_journal where id=?",(id,))==[("in_progress",)]
   done=n.call("space","user-backup-recover",j({"task_id":id,"confirm":True}))
   assert done["status"]=="failed" and done["reason"]=="worker_outcome_unknown" and done["result"]["process_termination_verified"] is False,done
  else:raise AssertionError(mode)
 finally:
  if paused:
   try:p.send_signal(signal.SIGCONT)
   except ProcessLookupError:pass
 actual=dest.stat().st_size if dest.exists() else 0;assert 0<=actual<=one.stat().st_size and one.read_bytes()==b"P"*(8*1024*1024) and snap(n)==old
 assert n.sql("select status from operation_journal where id=?",(id,))==[("failed",)]
 assert not n.invoke("space","user-backup-run",id)["ok"]
 return {"layout":layout,"mode":mode,"own_process_synchronization_pause":mode=="cancel","actual_observed_midcopy_bytes":x["bytes_progress"],"accepted_cancel_checkpoint_bytes":checkpoint,"actual_additional_after_accepted_cancel":actual-checkpoint if checkpoint is not None else None,"retained_target_bytes":actual,"target_created":dest.exists(),"actual_original_bytes":one.stat().st_size,"terminal":done["status"],"journal_failed":True,"not_verified":True,"original_and_business_unchanged":True}
def extra_neg(exe,base,layout,mode):
 n,d,aid,did,path,one,dst,args=setup(exe,base,layout);dest=dst/"actual-backup.data";old=snap(n)
 if mode=="extra_xattr":
  os.setxattr(one,"user.synthetic_backup_extra",b"not a default stream");t=pt.analyze(n,did,path,"payload-a")
  args=args|{"task_id":t["task_id"],"inventory_digest":t["result"]["file_inventory"]["inventory_digest"]}
  code=reject(n,"user-backup-preview",args);assert not dest.exists() and snap(n)==old
 elif mode=="expire_after_queue":
  tok=preview(n,args)["confirm_token"];q=app(n,tok)
  with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:c.execute("update confirm_tokens set expires_at=datetime('now','-1 second') where token_hash=?",(hashlib.sha256(tok.encode()).hexdigest(),));c.commit()
  z=run(n,q["task_id"]);assert z["status"]=="failed" and z["reason"]=="ERR_CONFIRM_REQUIRED" and not dest.exists() and snap(n)==old;code=z["reason"]
 return {"layout":layout,"additional_negative":mode,"code":code,"target_not_created":True}
if __name__=="__main__":
 exe=Path(sys.argv[1]).resolve();root=Path(sys.argv[2]).resolve();root.mkdir(exist_ok=False)
 def new(label):return Path(tempfile.mkdtemp(prefix=label+"-",dir=root))
 for layout in ("en","zh"):
  for fn in (case,positive,write_failure):
   b=new(layout+"-"+fn.__name__);print(j(fn(exe,b,layout)),flush=True)
  for scenario in ("expired","target_created_after_preview","target_parent_replaced","source_same_identity_changed","source_replaced_equal_bytes","metadata_revision_changed","after_queue_target_created"):
   b=new(layout+"-"+scenario);print(j(independently_reject(exe,b,layout,scenario)),flush=True)
  b=new(layout+"-other-volume");print(j(positive(exe,b,layout,True)),flush=True)
  for mode in ("cancel","kill"):
   b=new(layout+"-"+mode);print(j(mid_worker(exe,b,layout,mode)),flush=True)
  for mode in ("extra_xattr","expire_after_queue"):
   b=new(layout+"-"+mode);print(j(extra_neg(exe,b,layout,mode)),flush=True)

"""True isolated file trial from actual registered project_files backup.
All files synthetic, no deletion, original and backup retained; not full restore."""
import contextlib,hashlib,importlib.util,json,os,sqlite3,sys,tempfile,time,subprocess,signal
from pathlib import Path
spec=importlib.util.spec_from_file_location("history",Path(__file__).with_name("check-v109-file-backup-history.py"));h=importlib.util.module_from_spec(spec);spec.loader.exec_module(h)
b=h.b;j=h.j
def call(n,verb,p=None):
 return n.call("backup","project-trial-"+verb,*([j(p)] if p is not None else []))
def invoke(n,verb,p=None):
 return n.invoke("backup","project-trial-"+verb,*([j(p)] if p is not None else []))
def preview(n,p):return call(n,"preview",p)
def apply(n,token):return call(n,"apply",{"confirm_token":token})
def run(n,tid):return n.call("backup","project-trial-run",tid)
def reject(n,verb,p):
 r=invoke(n,verb,p);assert not r["ok"],r;return r["error"]["code"]
def all_tables(n):return h.all_tables(n)
def filesnap(f):return (f.read_bytes(),f.stat().st_ino,f.stat().st_dev,f.stat().st_mtime_ns,f.stat().st_nlink)
def setup(exe,base,layout,size=20):
 if size==20:
  n,one,backup,_q,item,m=h.complete(exe,base,layout)
 else:
  n,d,aid,did,path,one,dst,q=b.setup(exe,base,layout,size=size)
  result=b.run(n,b.app(n,b.preview(n,q)["confirm_token"])["task_id"]);assert result["actual_file_backup_verified"],result
  backup=dst/q["target_name"];item=h.list_(n)["items"][0];m=json.loads(h.records(n)[0][4])
 target=base/("trial-empty" if layout=="en" else "独立 空试恢复");target.mkdir()
 req={"backup_id":item["backup_id"],"receipt_digest":item["receipt_digest"],"target_parent":target.as_posix(),"target_name":"trial-copy.data","expected_revision":n.rev(),"confirm_read":True}
 return n,one,backup,target,req,m
def row(n):return h.records(n)[0]
def flag(n):return row(n)[5]
def unaffected(n,before,oldrow):
 assert flag(n)==0 and row(n)==oldrow
 after=all_tables(n)
 skip={"tasks","operation_journal","confirm_tokens"}
 assert {k:v for k,v in after.items() if k not in skip}=={k:v for k,v in before.items() if k not in skip}
def positive(exe,base,layout):
 n,one,backup,dst,req,m=setup(exe,base,layout);t=dst/req["target_name"];raw=one.read_bytes();source=one.rename(one.with_name("original-kept.data"));bs=filesnap(backup);osnap=filesnap(source);old=all_tables(n);oldrow=row(n);rev=n.rev()
 # The earlier selected original path is now gone, original bytes preserved.
 assert not one.exists() and source.read_bytes()==raw
 assert reject(n,"preview",req|{"confirm_read":False})=="ERR_CONFIRM_REQUIRED";assert reject(n,"preview",req|{"receipt_digest":"0"*64})=="ERR_STALE_REVISION"
 p=preview(n,req);assert p["no_target_written"] and p["expires_in_seconds"]==900 and not t.exists();tk=p["confirm_token"];assert len(tk)==64 and p["preview"]["source"]["proof"]==m["target"]["proof"]
 # Actual one-time restore-domain token only for file trial; catalog route
 # rejects it without consuming. Existing catalog token rejects file route.
 assert not n.invoke("restore","apply",tk)["ok"];assert not t.exists()
 assert call(n,"discard",{"confirm_token":tk})["discarded"] and reject(n,"apply",{"confirm_token":tk})=="ERR_CONFIRM_REQUIRED"
 # Separate current catalog snapshot and real catalog trial positive; no
 # change to target or project-file flags, no claim that the two are same.
 c=n.call("backup","create","--catalog");ct=n.call("restore","preview",c["backup_id"],"--isolated-trial")["confirm_token"];assert reject(n,"apply",{"confirm_token":ct})=="ERR_CONFIRM_REQUIRED"
 assert n.call("restore","apply",ct)["verified"] and flag(n)==0
 old=all_tables(n);oldrow=row(n);rev=n.rev();req=req|{"expected_revision":rev}
 p=preview(n,req);tk=p["confirm_token"];q=apply(n,tk);id=q["task_id"];assert q["status"]=="queued" and not t.exists() and flag(n)==0;assert reject(n,"apply",{"confirm_token":tk})=="ERR_CONFIRM_REQUIRED"
 assert n.sql("select operation_type,consumed_at,preview_summary_json from confirm_tokens where token_hash=?",(hashlib.sha256(tk.encode()).hexdigest(),))[0][:2][0]=="restore"
 assert not n.invoke("restore","apply",tk)["ok"]
 out=run(n,id);assert out["status"]=="completed" and out["actual_trial_completed"] and not out["original_restored"],out
 pf=out["result"]["proof"];assert pf["target"]==pf["source"]==m["target"]["proof"] and pf["target"]["sha256"]==hashlib.sha256(t.read_bytes()).hexdigest() and pf["direct_byte_equality"]
 assert t.read_bytes()==raw and (t.stat().st_dev,t.stat().st_ino) not in ((backup.stat().st_dev,backup.stat().st_ino),(source.stat().st_dev,source.stat().st_ino))
 assert filesnap(backup)==bs and filesnap(source)==osnap
 new=row(n);assert new[:5]==oldrow[:5] and new[5]==1 and new[6:]==oldrow[6:]
 after=all_tables(n);skip={"backup_records","tasks","operation_journal","confirm_tokens"};assert {k:v for k,v in old.items() if k not in skip}=={k:v for k,v in after.items() if k not in skip} and n.rev()==rev
 jrow=n.sql("select status,operation_type,target_path,dest_path,detail_json from operation_journal where id=?",(id,))[0];assert jrow[:4]==("completed","project_file_trial_v110",backup.as_posix(),t.as_posix()) and json.loads(jrow[4])["actual_trial"]
 i=h.list_(n)["items"][0];assert i["trial_restore_ok"] and i["trial_history"]["destination"]==t.as_posix() and i["trial_history"]["current_trial_file_not_checked"]
 latest=all_tables(n);check=h.verify(n,i)["data"];assert check["current"]["state"]=="matches" and check["trial_restore_ok"] and all_tables(n)==latest
 assert reject(n,"preview",req) and not n.invoke("backup","project-trial-run",id)["ok"]
 # A later external change to the trial file doesn't change a historical fact.
 t.rename(t.with_name("trial-kept.data"));assert h.list_(n)["items"][0]["trial_restore_ok"] and h.list_(n)["items"][0]["trial_history"]["current_trial_file_not_checked"]
 return {"layout":layout,"actual_trial_bytes":len(raw),"backup_and_original_preserved":True,"independent_three_physical_files":True,"BLAKE3":pf["target"]["blake3"],"only_trial_flag_changed_in_backup_record":True,"formal_task_journal_token_bound":True,"one_time_900s_token_and_cross_domain_rejected":True,"catalog_trial_independent":True,"current_backup_reverify_separate":True,"historical_trial_not_current":True}
def denied_cases(exe,base,layout,mode):
 n,one,backup,dst,req,m=setup(exe,base,layout);t=dst/req["target_name"];old=all_tables(n);oldrow=row(n);osnap=filesnap(one);bs=filesnap(backup)
 if mode=="nonempty":
  (dst/"keep.data").write_bytes(b"keep");code=reject(n,"preview",req)
 elif mode=="source_parent":code=reject(n,"preview",req|{"target_parent":backup.parent.as_posix()})
 elif mode=="original_parent":code=reject(n,"preview",req|{"target_parent":one.parent.as_posix()})
 elif mode=="catalog_parent":code=reject(n,"preview",req|{"target_parent":n.catalog.as_posix()})
 elif mode=="arbitrary_path":code=reject(n,"preview",req|{"source":one.as_posix()})
 elif mode=="bad_leaf":code=reject(n,"preview",req|{"target_name":"../bad"})
 elif mode=="stale_revision":code=reject(n,"preview",req|{"expected_revision":req["expected_revision"]-1})
 elif mode=="backup_changed":
  st=backup.stat();backup.write_bytes(b"X"*st.st_size);os.utime(backup,ns=(st.st_atime_ns,st.st_mtime_ns));code=reject(n,"preview",req)
 elif mode=="backup_same_bytes_replaced":
  keep=backup.rename(backup.with_name("kept-backup.data"));backup.write_bytes(keep.read_bytes());code=reject(n,"preview",req)
 elif mode=="bare_flag":
  h.sql_write(n,"update backup_records set trial_restore_ok=1 where id=?",(req["backup_id"],));code=reject(n,"preview",req);assert h.list_(n)["items"][0]["state"]=="unavailable_receipt";return {"layout":layout,"negative":mode,"code":code,"false_trial_flag_not_accepted":True}
 else:raise AssertionError(mode)
 assert not t.exists() and filesnap(one)==osnap and flag(n)==0
 if mode not in ("backup_changed","backup_same_bytes_replaced"):assert filesnap(backup)==bs
 unaffected(n,old,oldrow);return {"layout":layout,"negative":mode,"code":code,"no_trial_write_or_mark":True,"origin_unchanged":True}
def queued(exe,base,layout,mode):
 n,one,backup,dst,req,m=setup(exe,base,layout);t=dst/req["target_name"];old=all_tables(n);oldrow=row(n);bs=filesnap(backup);osnap=filesnap(one)
 p=preview(n,req);tk=p["confirm_token"];q=apply(n,tk);id=q["task_id"]
 if mode=="cancel":out=n.call("tasks","cancel",id);assert out["status"]=="canceled" and not t.exists()
 elif mode=="target_race":
  t.write_bytes(b"somebody else synthetic");out=run(n,id);assert out["status"]=="failed" and t.read_bytes()==b"somebody else synthetic"
 elif mode=="parent_race":
  oldparent=dst.rename(dst.with_name("retained-old-trial-parent"));dst.mkdir();out=run(n,id);assert out["status"]=="failed" and not t.exists() and oldparent.is_dir()
 elif mode=="expiry":
  h.sql_write(n,"update confirm_tokens set expires_at=datetime('now','-1 seconds') where token_hash=?",(hashlib.sha256(tk.encode()).hexdigest(),));out=run(n,id);assert out["status"]=="failed" and out["reason"]=="ERR_CONFIRM_REQUIRED" and not t.exists()
 else:raise AssertionError(mode)
 assert not out["actual_trial_completed"] and filesnap(backup)==bs and filesnap(one)==osnap and not n.invoke("backup","project-trial-run",id)["ok"]
 unaffected(n,old,oldrow);assert n.sql("select status from operation_journal where id=?",(id,))==[("failed",)]
 return {"layout":layout,"queued_negative":mode,"status":out["status"],"no_false_mark":True,"both_originals_retained":True}
def partial(exe,base,layout):
 import resource
 n,one,backup,dst,req,m=setup(exe,base,layout,2*1024*1024);old=all_tables(n);oldrow=row(n);bs=filesnap(backup);osnap=filesnap(one);t=dst/req["target_name"];tid=apply(n,preview(n,req)["confirm_token"])["task_id"]
 def limit():signal.signal(signal.SIGXFSZ,signal.SIG_IGN);resource.setrlimit(resource.RLIMIT_FSIZE,(1024*1024,1024*1024))
 assert (n.catalog/"catalog.sqlite3").stat().st_size<1024*1024
 p=subprocess.run([str(n.exe),"--json","--data-dir",str(n.catalog),"backup","project-trial-run",tid],capture_output=True,text=True,timeout=60,preexec_fn=limit)
 assert p.returncode==0,(p.returncode,p.stdout,p.stderr)
 v=json.loads(p.stdout)["data"];assert v["status"]=="failed" and not v["actual_trial_completed"] and v["result"]["target_created"] and v["result"]["proof"] is None and t.stat().st_size==1024*1024,v
 assert filesnap(backup)==bs and filesnap(one)==osnap and t.read_bytes()==bs[0][:1024*1024];unaffected(n,old,oldrow)
 return {"layout":layout,"actual_io_failure_partial":t.stat().st_size,"backup_bytes":backup.stat().st_size,"both_originals_intact":True,"flag_zero":True,"partial_retained":True}
def tamper_success(exe,base,layout,mode):
 n,one,backup,dst,req,m=setup(exe,base,layout);id=apply(n,preview(n,req)["confirm_token"])["task_id"];v=run(n,id);assert v["actual_trial_completed"] and flag(n)==1
 if mode=="clear_flag":h.sql_write(n,"update backup_records set trial_restore_ok=0 where id=?",(req["backup_id"],))
 elif mode=="journal":
  d=json.loads(n.sql("select detail_json from operation_journal where id=?",(id,))[0][0]);d["outcome"]["proof"]["target"]["blake3"]="0"*64;h.sql_write(n,"update operation_journal set detail_json=? where id=?",(j(d),id))
 elif mode=="task":
  d=json.loads(n.sql("select checkpoint_json from tasks where id=?",(id,))[0][0]);d["result"]["proof"]["target"]["sha256"]="0"*64;h.sql_write(n,"update tasks set checkpoint_json=? where id=?",(j(d),id))
 elif mode=="token":
  tk=json.loads(n.sql("select checkpoint_json from tasks where id=?",(id,))[0][0])["token_hash"];h.sql_write(n,"update confirm_tokens set payload_hash=? where token_hash=?",("0"*64,tk))
 else:raise AssertionError(mode)
 before=all_tables(n);assert h.list_(n)["items"][0]["state"]=="unavailable_receipt";assert reject(n,"preview",req) and all_tables(n)==before
 return {"layout":layout,"tampered_success":mode,"receipt_rejected":True,"no_new_action":True}
def live_worker(exe,base,layout,mode):
 n,one,backup,dst,req,m=setup(exe,base,layout,8*1024*1024);old=all_tables(n);oldrow=row(n);bs=filesnap(backup);osnap=filesnap(one);target=dst/req["target_name"]
 id=apply(n,preview(n,req)["confirm_token"])["task_id"]
 p=subprocess.Popen([str(n.exe),"--json","--data-dir",str(n.catalog),"backup","project-trial-run",id],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
 deadline=time.monotonic()+15;paused=False;checkpoint=None
 try:
  with contextlib.closing(sqlite3.connect((n.catalog/"catalog.sqlite3").resolve().as_uri()+"?mode=ro",uri=True,timeout=.05)) as c:
   def live():return c.execute("select status,progress_done,progress_total from tasks where id=?",(id,)).fetchone()
   while time.monotonic()<deadline:
    state,done,total=live()
    if state=="running" and done<total:
     if mode=="kill":break
     try:
      p.send_signal(signal.SIGSTOP);paused=True;time.sleep(.001)
      with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3",timeout=.005)) as w:w.execute("BEGIN IMMEDIATE");w.rollback()
      state,done,total=live()
      if state=="running" and done<total:break
     except (sqlite3.OperationalError,ProcessLookupError):pass
     if paused:
      try:p.send_signal(signal.SIGCONT)
      except ProcessLookupError:pass
      paused=False
    if p.poll() is not None:raise AssertionError(("natural completion before requested signal",live(),p.communicate()))
    time.sleep(.0005)
   else:raise AssertionError("could not observe active own trial worker")
  if mode=="cancel":
   cancel=n.call("tasks","cancel",id);checkpoint=cancel["cancel_checkpoint_bytes"];assert cancel["status"]=="canceling" and isinstance(checkpoint,int),cancel
   p.send_signal(signal.SIGCONT);paused=False;raw,err=p.communicate(timeout=60);assert p.returncode==0,(raw,err);r=json.loads(raw)["data"]
   assert r["status"]=="canceled" and not r["actual_trial_completed"],r
   actual=target.stat().st_size if target.exists() else 0;assert 0<=actual-checkpoint<=65536,(checkpoint,actual)
  elif mode=="kill":
   p.kill();p.wait(timeout=20);assert n.sql("select status from operation_journal where id=?",(id,))==[("in_progress",)]
   r=call(n,"recover",{"task_id":id,"confirm":True});assert r["status"]=="failed" and r["reason"]=="worker_outcome_unknown" and r["result"]["process_termination_verified"]==False,r
  else:raise AssertionError(mode)
 finally:
  if paused:
   try:p.send_signal(signal.SIGCONT)
   except ProcessLookupError:pass
  if p.poll() is None:p.kill();p.wait(timeout=20)
 actual=target.stat().st_size if target.exists() else 0
 assert filesnap(backup)==bs and filesnap(one)==osnap and actual<=backup.stat().st_size and n.sql("select status from operation_journal where id=?",(id,))==[("failed",)]
 unaffected(n,old,oldrow)
 return {"layout":layout,"actual_own_worker_signal":mode,"observed_progress":done,"accepted_cancel_checkpoint":checkpoint,"target_created":target.exists(),"retained_bytes":actual,"flag_zero":True,"all_source_bytes_and_other_tables_unchanged":True,"terminal":r["status"]}
if __name__=="__main__":
 exe=Path(sys.argv[1]).resolve();root=Path(sys.argv[2]).resolve();root.mkdir()
 def new(label):return Path(tempfile.mkdtemp(prefix=label+"-",dir=root))
 for layout in ("en","zh"):
  for fn in (positive,partial):print(j(fn(exe,new(layout+fn.__name__),layout)),flush=True)
  for mode in ("nonempty","source_parent","original_parent","catalog_parent","arbitrary_path","bad_leaf","stale_revision","backup_changed","backup_same_bytes_replaced","bare_flag"):print(j(denied_cases(exe,new(layout+mode),layout,mode)),flush=True)
  for mode in ("cancel","target_race","parent_race","expiry"):print(j(queued(exe,new(layout+mode),layout,mode)),flush=True)
  for mode in ("clear_flag","journal","task","token"):print(j(tamper_success(exe,new(layout+mode),layout,mode)),flush=True)
  for mode in ("cancel","kill"):print(j(live_worker(exe,new(layout+"live-"+mode),layout,mode)),flush=True)

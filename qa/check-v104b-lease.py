"""Actual independent CLI processes on a synthetic catalog. No arbitrary PID,
only a retained handle for our own test worker may be stopped."""
import importlib.util,sys,os,time,json,sqlite3,contextlib,tempfile
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from threading import Barrier
spec=importlib.util.spec_from_file_location("sp",Path(__file__).with_name("check-v104-space.py"));sp=importlib.util.module_from_spec(spec);spec.loader.exec_module(sp)
j=sp.j
def rejected(v):
 assert not v["ok"] and v["error"]["code"] in ("ERR_METADATA_BUSY_OR_UNKNOWN","ERR_VALIDATION"),v
def wait_active(n,t,p):
 deadline=time.monotonic()+15
 while time.monotonic()<deadline:
  q=n.call("tasks","get",t)
  if q["status"]=="running" and q["entries_enumerated"]>0:return q
  assert p.poll() is None,(q,p.poll());time.sleep(.002)
 raise AssertionError("test worker not running")
def run(exe,base,layout):
 n,d,aid,did,path,one,copy=sp.fixture(exe,base,layout);rid=n.sql("select id from scan_roots")[0][0];before=sp.snapshot(n);rev=n.rev()
 def request():return {"deployment_id":did,"expected_path":path,"expected_revision":rev,"confirm":True}
 # Simultaneous actual independent prepares, exactly one queued and other refuses.
 wins=[]
 for i in range(4):
  b=Barrier(2)
  def a():b.wait();return n.invoke("space","analyze",j(request()))
  def k():b.wait();return n.invoke("discovery","prepare",rid,"--confirm")
  with ThreadPoolExecutor(2) as pool:
   f=pool.submit(a);g=pool.submit(k);r=[f.result(),g.result()]
  assert sum(v["ok"] for v in r)==1,r
  for v in r:
   if v["ok"]:
    t=v["data"]["task_id"];wins.append(n.sql("select task_type from tasks where id=?",(t,))[0][0]);n.call("tasks","cancel",t)
   else:rejected(v)
 # Explicit deterministic scan queued -> no space; space queued -> no normal scan.
 scan=n.call("discovery","prepare",rid,"--confirm");rejected(n.invoke("space","analyze",j(request())));n.call("tasks","cancel",scan["task_id"])
 t=sp.prep(n,did,path);rejected(n.invoke("discovery","prepare",rid,"--confirm"));rejected(n.invoke("discovery","scan",rid,"--confirm"));n.call("tasks","cancel",t)
 # Live worker: real cross-process OS lease prevents direct and queued scans,
 # and confirmed recovery cannot mark a live worker failed.
 t=sp.prep(n,did,path);p=sp.worker(n,t);q=wait_active(n,t,p)
 rejected(n.invoke("discovery","prepare",rid,"--confirm"))
 rejected(n.invoke("discovery","scan",rid,"--confirm"))
 rejected(n.invoke("size","measure",j({"asset_id":aid,"expected_revision":rev,"confirm":True})))
 rejected(n.invoke("space","recover",j({"task_id":t,"confirm":True})))
 assert p.poll() is None
 r=n.call("tasks","cancel",t);out=sp.collect(p);assert out["status"]=="canceled" and out["result"] is None
 # An explicit controlled synthetic worker abnormal exit. Only own retained
 # Popen handle, no process lookup. Verify no task cleanup is claimed before
 # explicit recovery, and invalid receipt/physical DB mismatch remain rejected.
 t=sp.prep(n,did,path);p=sp.worker(n,t);q2=wait_active(n,t,p);p.kill();p.wait(timeout=10)
 assert p.returncode!=0
 prior=n.call("tasks","get",t);assert prior["status"]=="running" and prior["result"] is None
 r=n.call("tasks","cancel",t);assert r["status"]=="canceling" and r["result"] is None
 active=n.call("space","active")["items"];assert len(active)==1 and active[0]["task_id"]==t and active[0]["has_lease_receipt"]
 assert not n.invoke("space","recover",j({"task_id":t,"confirm":False}))["ok"]
 # A true SQLite copy of the exact active record to another physical backup
 # DB must not claim the original task lease. Only this isolated copy is read.
 clone_dir=base/"separate-catalog-copy";clone_dir.mkdir()
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as src,contextlib.closing(sqlite3.connect(clone_dir/"catalog.sqlite3")) as dst:src.backup(dst)
 clone=object.__new__(sp.m.Driver);clone.exe=n.exe;clone.catalog=clone_dir
 assert clone.sql("select checkpoint_json from tasks where id=?",(t,))==n.sql("select checkpoint_json from tasks where id=?",(t,))
 assert (clone_dir/"catalog.sqlite3").stat().st_ino!=(n.catalog/"catalog.sqlite3").stat().st_ino
 assert not clone.invoke("space","recover",j({"task_id":t,"confirm":True}))["ok"]
 assert clone.call("tasks","get",t)["status"]=="canceling"
 # Adversarial damaged lease metadata: cannot be recovered. Restore exact
 # original test row only, no claim this is a normal production operation.
 row=n.sql("select checkpoint_json from tasks where id=?",(t,))[0][0];bad=json.loads(row);bad["metadata_lease"]["identity"]="0"*64
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update tasks set checkpoint_json=? where id=?",(j(bad),t));c.commit()
 assert not n.invoke("space","recover",j({"task_id":t,"confirm":True}))["ok"]
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update tasks set checkpoint_json=? where id=?",(row,t));c.commit()
 done=n.call("space","recover",j({"task_id":t,"confirm":True}))
 assert done["status"]=="failed" and done["reason"]=="worker_lease_released_outcome_unknown" and done["result"] is None and done["recovery"]["process_termination_verified"] is False,done
 assert not n.call("space","active")["items"]
 assert not n.invoke("space","recover",j({"task_id":t,"confirm":True}))["ok"]
 # Original business rows/revision remain identical. A following fresh
 # preview completes after recovery, not blocked forever by the old task.
 new=sp.prep(n,did,path);good=n.call("space","run",new);assert good["status"]=="completed" and good["entries_enumerated"]==40010
 assert sp.snapshot(n)==before and n.rev()==rev
 return {"layout":layout,"actual_concurrent_prepare_winners":wins,"live_worker_entries":q["entries_enumerated"],"live_recover_rejected":True,"legacy_direct_and_queued_scan_rejected":True,"old_size_rejected":True,"actual_own_worker_abnormal_exit":p.returncode,"prior_state":prior["status"],"after_cancel":r["status"],"unknown_recovery":done["recovery"],"invalid_receipt_rejected":True,"different_physical_catalog_copy_refused":True,"real_next_task_completed":good["entries_enumerated"],"business_tables_unchanged":True}
if __name__=="__main__":
 for l in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v104b-") as tmp:print(j(run(Path(sys.argv[1]),Path(tmp),l)),flush=True)

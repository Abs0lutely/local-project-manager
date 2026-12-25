"""Same-schema legitimate V109 completed record -> V110 actual trial.
V109 safely cannot interpret new trial audit, existing catalog remains readable."""
import importlib.util,sys,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("t",Path(__file__).with_name("check-v110-project-file-trial.py"));t=importlib.util.module_from_spec(spec);spec.loader.exec_module(t)
old,new,root=map(lambda x:Path(x).resolve(),sys.argv[1:]);root.mkdir()
for layout in ("en","zh"):
 base=Path(tempfile.mkdtemp(prefix=layout+"-",dir=root));n,one,backup,dst,req,m=t.setup(old,base,layout);orig=t.filesnap(one);copy=t.filesnap(backup)
 n.exe=new;assert n.call("health")["schema_version"]==7;assert t.h.list_(n)["items"][0]["state"]=="written_verified_at_creation"
 q=t.apply(n,t.preview(n,req)["confirm_token"]);v=t.run(n,q["task_id"]);assert v["actual_trial_completed"] and t.flag(n)==1
 current=t.h.list_(n)["items"][0];before=t.all_tables(n);n.exe=old
 assert t.h.list_(n)["items"][0]["state"]=="unavailable_receipt" and not t.h.verify(n,current)["ok"] and t.all_tables(n)==before
 n.exe=new;assert t.h.list_(n)["items"][0]["trial_restore_ok"] and t.filesnap(one)==orig and t.filesnap(backup)==copy
 print(t.j({"layout":layout,"real_V109_record_used_in_V110_trial":True,"schema7_unchanged":True,"old_V109_fails_closed_on_new_trial_audit":True,"no_legacy_db_write":True}),flush=True)

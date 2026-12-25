"""Actual project_files records + explicit target-only independent recheck.
No deletion, restoration or user files; all synthetic originals and copies retained."""
import contextlib, hashlib, json, os, sqlite3, sys,tempfile
from pathlib import Path
import importlib.util
spec=importlib.util.spec_from_file_location("v108",Path(__file__).with_name("check-v108-user-backup.py"));b=importlib.util.module_from_spec(spec);spec.loader.exec_module(b)
j=b.j
def sql_write(n,stmt,args=()):
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:c.execute(stmt,args);c.commit()
def records(n):return n.sql("select id,backup_scope,target_path,size_bytes,manifest_json,trial_restore_ok,physical_disk_id,is_encrypted from backup_records where backup_scope='project_files' order by id")
def list_(n):return n.call("backup","list-project-files")
def verify(n,item,digest=None):
 return n.invoke("backup","verify-project-file",item["backup_id"],"--receipt",digest or item["receipt_digest"],"--confirm-read")
def all_tables(n):return b.q106.all_tables(n)
def complete(exe,base,layout):
 n,d,aid,did,path,one,dst,args=b.setup(exe,base,layout)
 target=dst/args["target_name"];before=all_tables(n);rev=n.rev()
 q=b.app(n,b.preview(n,args)["confirm_token"]);assert not records(n) and not target.exists()
 out=b.run(n,q["task_id"]);assert out["actual_file_backup_verified"],out
 row=records(n);assert len(row)==1 and row[0][0]==q["task_id"] and row[0][1]=="project_files" and row[0][2]==target.as_posix() and row[0][3]==one.stat().st_size and row[0][5:]==(0,None,0),row
 m=json.loads(row[0][4]);assert m["format"]=="pandian_project_file_backup_v1" and m["target"]["proof"]==m["source"]["proof"]==out["result"]["proof"]["target"] and m["target"]["proof"]["sha256"]==hashlib.sha256(target.read_bytes()).hexdigest()
 assert m["source"]["path"]==one.as_posix() and m["source"]["deployment_id"]==did and m["source"]["stamp"]["identity"]["file_id"]!=m["target"]["stamp"]["identity"]["file_id"]
 assert m["permissions_preserved"]==False and m["actual_trial_restore"]==False and m["cleanup_authorized"]==False
 after=all_tables(n);assert n.rev()==rev
 assert {k:v for k,v in before.items() if k not in ("tasks","operation_journal","confirm_tokens","backup_records")}=={k:v for k,v in after.items() if k not in ("tasks","operation_journal","confirm_tokens","backup_records")}
 items=list_(n)["items"];assert len(items)==1 and items[0]["current_state"]=="not_checked" and items[0]["state"]=="written_verified_at_creation",items
 return n,one,target,args,items[0],m
def positive(exe,base,layout):
 n,one,t,args,item,m=complete(exe,base,layout)
 original=(one.read_bytes(),one.stat().st_ino,one.stat().st_mtime_ns);snapshot=all_tables(n)
 assert not n.invoke("backup","verify-project-file",item["backup_id"],"--receipt",item["receipt_digest"])["ok"]
 assert not verify(n,item,"0"*64)["ok"];assert all_tables(n)==snapshot
 # Distinct original path deliberately moved within own fixture, NOT removed.
 one.rename(one.with_name("original-retained.data"))
 v=verify(n,item);assert v["ok"],v;v=v["data"]
 assert v["current"]["state"]=="matches" and v["current"]["observed"]==m["target"]["proof"] and v["current"]["bytes_checked"]==t.stat().st_size and not v["source_read"] and not v["file_write"] and not v["trial_restore_ok"] and not v["restore_performed"] and not v["current_check_persisted"]
 assert all_tables(n)==snapshot and list_(n)["items"][0]["current_state"]=="not_checked" and t.read_bytes()==original[0]
 assert one.with_name("original-retained.data").read_bytes()==original[0]
 assert all(i["backup_id"]!=item["backup_id"] for i in n.call("backup","list")["items"])
 assert not n.invoke("restore","preview",item["backup_id"],"--isolated-trial")["ok"] and all_tables(n)==snapshot
 # Catalog's real isolated restore remains independent; this does create a
 # separate catalog copy but cannot mark any file record as trial restored.
 snap=n.call("backup","create","--catalog");p=n.call("restore","preview",snap["backup_id"],"--isolated-trial")
 assert n.call("restore","apply",p["confirm_token"])["verified"]
 assert n.sql("select trial_restore_ok from backup_records where id=?",(snap["backup_id"],))==[(1,)] and records(n)[0][5]==0
 return {"layout":layout,"formal_project_files":1,"source_absent_same_bytes_verified":True,"exact_target_readback":v["current"],"no_catalog_or_file_write_on_reverify":True,"historical_state_never_auto_current":True,"target_not_catalog_restore":True,"actual_catalog_isolated_trial_still_valid":True}
def negative(exe,base,layout,mode):
 n,one,t,args,item,m=complete(exe,base,layout);original=one.read_bytes()
 if mode=="missing":t.rename(t.with_name("preserved-original-backup.data"))
 elif mode=="same_bytes_replaced":
  raw=t.read_bytes();old=t.rename(t.with_name("preserved-original-backup.data"));t.write_bytes(raw);assert old.stat().st_ino!=t.stat().st_ino
 elif mode=="same_identity_changed":
  ts=t.stat();t.write_bytes(b"Z"*ts.st_size);os.utime(t,ns=(ts.st_atime_ns,ts.st_mtime_ns));assert t.stat().st_ino==ts.st_ino
 elif mode=="parent_replaced":
  old=t.parent.rename(t.parent.with_name("retained-old-parent"));t.parent.mkdir();t.write_bytes((old/t.name).read_bytes())
 elif mode=="symlink":
  old=t.rename(t.with_name("preserved-original-backup.data"));t.symlink_to(old)
 elif mode=="target_hardlink":os.link(t,t.with_name("another-link.data"))
 elif mode=="extra_stream":
  os.setxattr(t,"user.v109_dummy",b"owned synthetic")
 elif mode=="record_tamper":
  m["target"]["path"]=one.as_posix();sql_write(n,"update backup_records set manifest_json=? where id=?",(j(m),item["backup_id"]))
 elif mode=="task_tamper":
  p=json.loads(n.sql("select checkpoint_json from tasks where id=?",(item["backup_id"],))[0][0]);p["result"]["proof"]["target"]["sha256"]="0"*64;sql_write(n,"update tasks set checkpoint_json=? where id=?",(j(p),item["backup_id"]))
 elif mode=="journal_tamper":
  p=json.loads(n.sql("select detail_json from operation_journal where id=?",(item["backup_id"],))[0][0]);p["outcome"]["proof"]["target"]["blake3"]="0"*64;sql_write(n,"update operation_journal set detail_json=? where id=?",(j(p),item["backup_id"]))
 elif mode=="token_tamper":
  h=json.loads(n.sql("select checkpoint_json from tasks where id=?",(item["backup_id"],))[0][0])["token_hash"];sql_write(n,"update confirm_tokens set payload_hash=? where token_hash=?",("0"*64,h))
 else:raise AssertionError(mode)
 before=all_tables(n);v=verify(n,item)
 if mode.endswith("_tamper"):
  assert not v["ok"] and list_(n)["items"][0]["state"]=="unavailable_receipt",v;state=v["error"]["code"]
 else:
  assert v["ok"] and v["data"]["current"]["state"] in ("unknown","invalid"),v;state=v["data"]["current"]["state"];assert not v["data"]["current"]["content_read"],v
  if mode=="missing":assert state=="unknown",v
 assert all_tables(n)==before and one.read_bytes()==original and records(n)[0][5]==0
 return {"layout":layout,"negative":mode,"result":state,"no_target_payload_read":True,"all_db_rows_unchanged":True,"source_unchanged":True}
def old_history(old,new,base,layout):
 n,d,aid,did,path,one,dst,args=b.setup(old,base,layout);q=b.app(n,b.preview(n,args)["confirm_token"]);assert b.run(n,q["task_id"])["actual_file_backup_verified"];assert not records(n)
 n.exe=new;before=all_tables(n);assert n.call("health")["schema_version"]==7 and not list_(n)["items"]
 assert n.call("tasks","get",q["task_id"])["actual_file_backup_verified"]
 assert not n.invoke("backup","verify-project-file",q["task_id"],"--receipt","0"*64,"--confirm-read")["ok"]
 assert all_tables(n)==before;return {"layout":layout,"actual_V108_legacy_task_remains_task_only":True,"schema7_compatible":True,"no_auto_import_or_read":True}
def failure(exe,base,layout):
 n,d,aid,did,path,one,dst,args=b.setup(exe,base,layout)
 q=b.app(n,b.preview(n,args)["confirm_token"]);assert n.call("tasks","cancel",q["task_id"])["status"]=="canceled" and not records(n)
 q=b.app(n,b.preview(n,args)["confirm_token"]);target=dst/args["target_name"];target.write_bytes(b"independent keep")
 assert b.run(n,q["task_id"])["status"]=="failed" and target.read_bytes()==b"independent keep" and not records(n) and not list_(n)["items"]
 return {"layout":layout,"failed_and_canceled_no_records":True,"existing_target_preserved":True}
if __name__=="__main__":
 exe=Path(sys.argv[1]).resolve();old=Path(sys.argv[2]).resolve();root=Path(sys.argv[3]).resolve();root.mkdir()
 def new(label):return Path(tempfile.mkdtemp(prefix=label+"-",dir=root))
 for layout in ("en","zh"):
  for f in (positive,failure):print(j(f(exe,new(layout+f.__name__),layout)),flush=True)
  print(j(old_history(old,exe,new(layout+"legacy"),layout)),flush=True)
  for mode in ("missing","same_bytes_replaced","same_identity_changed","parent_replaced","symlink","target_hardlink","extra_stream","record_tamper","task_tamper","journal_tamper","token_tamper"):print(j(negative(exe,new(layout+mode),layout,mode)),flush=True)

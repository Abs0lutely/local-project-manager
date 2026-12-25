"""Actual V107 v6 catalog + genuine old restore token -> V108 v7."""
import importlib.util,sys,json,hashlib,sqlite3,contextlib,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("b",Path(__file__).with_name("check-v108-user-backup.py"));b=importlib.util.module_from_spec(spec);spec.loader.exec_module(b)
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def scenario(old,new,base,layout):
 n,d,aid,did,path,one,dst,args=b.setup(old,base,layout)
 assert n.call("health")["schema_version"]==6
 catalog_backup=n.call("backup","create","--catalog")["backup_id"];tk=n.call("restore","preview",catalog_backup,"--isolated-trial")["confirm_token"]
 oldrows=n.sql("select * from confirm_tokens order by token_hash");assert oldrows and oldrows[0][1]=="restore"
 oldbusiness=b.snap(n);oldrev=n.rev();db=n.catalog/"catalog.sqlite3";h=sha(db);n.exe=new
 health=n.call("health");assert health["schema_version"]==6 and health["target_schema_version"]==7 and health["migration_pending"] and sha(db)==h
 assert not n.invoke("upgrade")["ok"] and sha(db)==h
 up=n.call("upgrade","--confirm");assert up["migrated"] and up["schema_version"]==7 and up["global_revision"]==oldrev+1
 pathback=n.catalog/up["backup"]["backup_relative_path"];assert sha(pathback)==up["backup"]["sha256"]
 with contextlib.closing(sqlite3.connect(str(pathback))) as r:
  assert r.execute("pragma user_version").fetchone()==(6,) and r.execute("select * from confirm_tokens order by token_hash").fetchall()==oldrows
 assert n.sql("select * from confirm_tokens order by token_hash")==oldrows
 newbiz=b.snap(n)
 for k in oldbusiness:
  if k not in ("catalog_meta","schema_migrations"):assert newbiz[k]==oldbusiness[k],k
 assert n.sql("pragma foreign_key_check")==[]
 assert n.sql("select version,name from schema_migrations order by version")[-1]==(7,"user_output_backup_token")
 assert not n.invoke("restore","apply",tk)["ok"]
 after=sha(db);n.exe=old
 for arg in (("health",),("upgrade","--confirm"),("search",)):
  assert not n.invoke(*arg)["ok"] and sha(db)==after
 n.exe=new;assert n.call("upgrade","--confirm")["migrated"] is False
 t=b.pt.analyze(n,did,path,"payload-a");args=args|{"task_id":t["task_id"],"expected_revision":n.rev(),"inventory_digest":t["result"]["file_inventory"]["inventory_digest"]}
 p=b.preview(n,args);q=b.app(n,p["confirm_token"]);v=b.run(n,q["task_id"]);assert v["actual_file_backup_verified"],v
 assert (dst/"actual-backup.data").read_bytes()==one.read_bytes()
 return {"layout":layout,"real_v6_old_token_preserved":True,"backup_sha_verified":True,"all_business_rows_preserved":True,"explicit_upgrade_schema7":True,"old_binary_future_read_write_rejected":True,"stale_old_token_not_reused":True,"actual_new_backup_on_migrated_catalog":True}
if __name__=="__main__":
 old,new,root=map(lambda s:Path(s).resolve(),sys.argv[1:4]);root.mkdir(exist_ok=False)
 for layout in ("en","zh"):
  base=Path(tempfile.mkdtemp(prefix=layout+"-",dir=root));print(b.j(scenario(old,new,base,layout)),flush=True)

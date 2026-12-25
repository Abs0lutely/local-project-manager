import tempfile,sys,json,sqlite3,hashlib
from pathlib import Path
new,old,q=map(lambda p:Path(p).resolve(),sys.argv[1:])
sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
assert hashlib.sha256(old.read_bytes()).hexdigest()=="6fe3c876c8e8d915cc9368bf2a2f2f2b1f83383b6ccc8fc70d4ae0792caed782"
def fail(fn):
 try:fn()
 except ValueError:return True
 return False
with tempfile.TemporaryDirectory(prefix="pd-real-v3-to4-") as tmp:
 base=Path(tmp);r,f=b.exact_case(None,generate,base,"en",16,"fresh");n=audit.Native(old,base/"db")
 rid=n.call("root","add",str(r),"--depth","32")["root_id"];s,*_=n.cycle(rid);sid=s["session_id"]
 status=lambda:n.call("resource","status",json.dumps({"root_id":rid,"session_id":sid,"include_local_labels":True}))
 it={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":status()["revision"]},"action":"accept"}
 p=n.call("review","preview",json.dumps(it));n.call("review","apply",json.dumps(it|{"digest":p["digest"],"confirm":True}))
 i={"root_id":rid,"session_id":sid,"expected_revision":status()["revision"]};p=n.call("resource","preview",json.dumps(i));n.call("resource","apply",json.dumps(i|{"digest":p["digest"],"confirm":True}))
 tables=("assets","deployments","entrypoints","shared_resources","resource_file_identities","resource_file_aliases","asset_relations","scan_sessions","scan_roots","discovery_candidates","review_batches")
 old_rows={t:n.query("select * from "+t+" order by rowid") for t in tables};old_health=n.call("health");assert old_health["schema_version"]==3 and len(old_rows["shared_resources"])==3
 n.exe=new;health=n.call("health");assert health["schema_version"]==3 and health["target_schema_version"]==4 and health["migration_pending"]
 assert n.call("archive","status",json.dumps({"root_id":rid,"session_id":sid,"include_local_labels":True}))["upgrade_required"]
 aid=n.query("select id from assets limit 1")[0][0];assert n.call("asset","show",aid)["id"]==aid
 assert fail(lambda:n.call("root","add",str(r),"--depth","32"))
 assert fail(lambda:n.call("upgrade"))
 u=n.call("upgrade","--confirm");assert u["schema_version"]==4 and u["backup"]["from"]==3 and u["global_revision"]==health["global_revision"]+1
 backup=base/"db"/u["backup"]["backup_relative_path"]
 assert hashlib.sha256(backup.read_bytes()).hexdigest()==u["backup"]["sha256"]
 with sqlite3.connect(f"file:{backup}?mode=ro",uri=True) as c:
  assert c.execute("pragma user_version").fetchone()==(3,)
  assert {t:c.execute("select * from "+t+" order by rowid").fetchall() for t in tables}==old_rows
 assert {t:n.query("select * from "+t+" order by rowid") for t in tables}==old_rows
 assert n.query("select count(*) from archive_package_details")==[(0,)]
 assert n.query("select protection_level from shared_resources where protection_level='user_trained'")==[("user_trained",)]
 assert n.query("pragma quick_check")==[("ok",)] and not n.query("pragma foreign_key_check")
 assert n.call("upgrade","--confirm")["migrated"] is False
 assert all(x["status"]=="registered" for x in status()["items"])
 n.exe=old;assert fail(lambda:n.call("health")) and fail(lambda:n.call("root","add",str(r),"--depth","32"))
 assert {t:n.query("select * from "+t+" order by rowid") for t in tables}==old_rows
 print(json.dumps({"real_old_v70_v3_to_v71_v4":True,"pre_upgrade_read_only_and_explicit_confirm":True,"actual_v3_backup_bytes_sha_and_all_rows":True,"old_resource_identity_alias_relations_and_training_protected":True,"no_archive_fabricated_for_existing_model":True,"idempotent":True,"old_real_v70_rejects_v4_read_write":True,"integrity_and_fk":True,"original_sql_table_counts":{t:len(r) for t,r in old_rows.items()}},indent=2))

import tempfile,sqlite3,sys,json,subprocess,hashlib
from pathlib import Path
exe=Path(sys.argv[1]).absolute();m=Path(sys.argv[2]).absolute()
with tempfile.TemporaryDirectory(prefix="pd-v2-migrate-") as t:
 d=Path(t);db=d/"catalog.sqlite3"
 with sqlite3.connect(db) as c:
  c.executescript((m/"001.sql").read_text());c.executescript((m/"002.sql").read_text())
  c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('legacy-project','legacy','legacy-project','project','t','t')")
  c.execute("INSERT INTO shared_resources(id,name,resource_type,canonical_path,protection_level,origin_type,created_at,updated_at) VALUES('legacy-model','legacy','model','/not-accessed','user_trained','user_trained','t','t')")
 def call(*a):
  v=subprocess.run([str(exe),"--json","--data-dir",str(d),*a],capture_output=True,text=True);return v.returncode,json.loads(v.stdout)
 old=call("health");assert old[1]["data"]["schema_version"]==2 and old[1]["data"]["migration_pending"] and not (d/"backups").exists()
 assert call("upgrade")[0]!=0 and not (d/"backups").exists()
 code,u=call("upgrade","--confirm");assert code==0 and u["data"]["schema_version"]==4 and u["data"]["backup"]["from"]==2
 assert call("upgrade","--confirm")[1]["data"]["migrated"]==False
 receipt=d/u["data"]["backup"]["backup_relative_path"];assert hashlib.sha256(receipt.read_bytes()).hexdigest()==u["data"]["backup"]["sha256"]
 with sqlite3.connect(receipt) as c:
  assert c.execute("pragma user_version").fetchone()==(2,) and c.execute("select id,protection_level from shared_resources").fetchall()==[("legacy-model","user_trained")]
 with sqlite3.connect(db) as c:
  assert c.execute("SELECT count(*) FROM schema_migrations WHERE version=3 AND name='physical_resource_identity'").fetchone()==(1,) and c.execute("pragma user_version").fetchone()==(4,) and c.execute("select id,protection_level from shared_resources").fetchall()==[("legacy-model","user_trained")]
  assert c.execute("select count(*) from resource_file_identities").fetchone()==(0,) and c.execute("select count(*) from resource_file_aliases").fetchone()==(0,)
  assert c.execute("pragma quick_check").fetchone()==("ok",) and not c.execute("pragma foreign_key_check").fetchall()
  assert c.execute("select id from assets").fetchall()==[("legacy-project",)]
  assert c.execute("select count(*) from schema_migrations").fetchone()==(4,)
 print(json.dumps({"v2_to_v4_via_v3":True,"legacy_protection_and_asset_unchanged":True,"no_unsupported_legacy_identity_inferred":True,"explicit_confirm":True,"backup_sha_and_schema_verified":True,"idempotent":True,"quick_and_fk_checks":True},indent=2))

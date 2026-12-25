"""Actual frozen v4 CLI -> V83 v5: user data preserved, old version rejects.
One saved old view Given; no fabricated size evidence, no execution."""
import importlib.util,contextlib,hashlib,json,sqlite3,sys,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("driver",Path(__file__).with_name("check-at-lib-02.py"))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def run(old,new,base):
 n=m.Driver(old,base);assert n.call("health")["schema_version"]==4
 root=base/"known";root.mkdir();p=root/"actual-project";p.mkdir()
 (p/"pyproject.toml").write_text('[project]\nname="inert"\n')
 (p/"server.py").write_text("raise SystemExit('never execute')\n")
 rid=n.call("root","add",root,"--depth","32")["root_id"];s=n.call("discovery","scan",rid,"--confirm")
 sel={"session_id":s["session_id"],"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open"},"expected_revision":n.rev()}
 pre=m.preview(n,sel);a=m.apply(n,sel,pre);assert len(a["succeeded"])==1
 aid=n.sql("select id from assets")[0][0]
 n.call("asset","edit",aid,n.sql("select revision from assets")[0][0],m.j({"quick_note":"Synthetic preserved v4 note"}))
 file=n.catalog/"catalog.sqlite3"
 with contextlib.closing(sqlite3.connect(file)) as c:
  c.execute("insert into saved_views(id,name,filter_json,created_at) values('old-view','Old saved filter',?,'t')",(m.j({"min_size_bytes":10000000001,"idle_days":180}),));c.commit()
 tables=["assets","deployments","entrypoints","asset_relations","saved_views","scan_roots","scan_sessions"]
 before={t:n.sql("select * from "+t+" order by id") for t in tables}
 n.exe=Path(new).absolute();h=n.call("health");assert h["schema_version"]==4 and h["target_schema_version"]==5 and h["migration_pending"]
 assert n.call("size","status",aid)["upgrade_required"]
 assert not n.invoke("size","measure",m.j({"asset_id":aid,"expected_revision":n.rev(),"confirm":True}))["ok"]
 assert not (n.catalog/"backups").exists()
 u=n.call("upgrade","--confirm");assert u["schema_version"]==5 and u["backup"]["from"]==4
 assert n.call("health")["schema_version"]==5
 backup=n.catalog/u["backup"]["backup_relative_path"];receipt=json.loads((backup.parent/"verified-backup.json").read_text());assert receipt["sha256"]==sha(backup)
 with contextlib.closing(sqlite3.connect(backup)) as c:
  assert c.execute("pragma user_version").fetchone()==(4,)
  for t,rows in before.items():assert c.execute("select * from "+t+" order by id").fetchall()==rows
 for t,rows in before.items():assert n.sql("select * from "+t+" order by id")==rows
 assert n.sql("select count(*) from deployment_size_observations")==[(0,)]
 assert n.call("size","status",aid)["logical_bytes"] is None
 assert n.call("search","--saved-view","old-view")["unknown_size_assets"]==1
 checksum=sha(file);n.exe=Path(old).absolute()
 for cmd in [("health",),("asset","edit",aid,999,m.j({"quick_note":"forbidden downgrade"}))]:
  e=n.invoke(*cmd);assert not e["ok"] and e["error"]["code"]=="ERR_DB_INCOMPATIBLE",e
 assert sha(file)==checksum
 n.exe=Path(new).absolute();assert n.sql("select quick_note from assets")==[("Synthetic preserved v4 note",)]
 assert n.call("size","measure",m.j({"asset_id":aid,"expected_revision":n.rev(),"confirm":True}))["state"]=="complete"
 return {"actual_v4_cli_created":True,"native_verified_v4_backup_sha":True,"v5_7_tables_preserved_exactly":True,"no_auto_measure_after_upgrade":True,"old_saved_size_view_unknown_not_zero":True,"old_cli_refuses_v5_read_and_write_byte_identical":True,"new_explicit_measure_after_upgrade":True}
if __name__=="__main__":
 with tempfile.TemporaryDirectory(prefix="pd-v83-v4-v5-") as t:print(json.dumps(run(sys.argv[1],sys.argv[2],Path(t))))

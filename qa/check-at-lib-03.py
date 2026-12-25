"""AT-LIB-03: actual production recognition + registration, file identity and
sparse logical size measurements, dynamic view save/read. Only given verified
run timestamps and existing multi-deployment assignment are fixture SQL.
No candidate runs, no fabricated size/receipt rows, no user data."""
import importlib.util,contextlib,json,os,shutil,sqlite3,sys,tempfile,time
from pathlib import Path
spec=importlib.util.spec_from_file_location("lib02",Path(__file__).with_name("check-at-lib-02.py"))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
GB=1_000_000_000
def j(v):return json.dumps(v,ensure_ascii=False)
def seed(exe,base,layout,replay):
 sys.path[:0]=[str(replay/'pandian-m1-v53-qa/fixture-tests/helpers'),str(replay/'pandian-m1-dev/corpus')]
 import audit,generate,v52_endpoints as b
 n=m.Driver(exe,base);(base/"template").mkdir();tmpl,oracle=b.exact_case(None,generate,base/'template',layout,4,"fresh")
 source=tmpl/oracle.expect["main"][0]["path"]
 root=base/("scope" if layout=="en" else "整合 资料");root.mkdir()
 names={k:(k if layout=="en" else {"null-big":"未知时间大包","old-big":"旧大包","small-old":"旧小包","recent-big":"近期大包","equal-size":"等于十GB","equal-time":"等于180天","invalid-time":"无效时间","future-time":"未来时间","mixed-a":"混合甲","mixed-b":"混合乙","partial-big":"部分未知","offline-big":"离线大包","unmeasured-big":"未核体积","copies-big":"独立副本"}[k]) for k in ("null-big","old-big","small-old","recent-big","equal-size","equal-time","invalid-time","future-time","mixed-a","mixed-b","partial-big","offline-big","unmeasured-big","copies-big")}
 dirs={}
 for k,name in names.items():
  p=root/name;shutil.copytree(source,p);dirs[k]=p
  total=(1 if k=="small-old" else 10 if k=="equal-size" else 25)*GB
  metadata=sum(f.stat().st_size for f in p.rglob("*") if f.is_file())
  assert metadata<total
  if k=="copies-big":
   size=(total-metadata)//2
   with open(p/"payload-a.data","wb") as f:f.truncate(size)
   with open(p/"payload-b.data","wb") as f:f.truncate(size)
   if (total-metadata)%2:(p/"logical-remainder").write_bytes(b"0")
   assert (p/"payload-a.data").stat().st_ino!=(p/"payload-b.data").stat().st_ino
  else:
   with open(p/"payload.data","wb") as f:f.truncate(total-metadata)
  if k=="null-big":
   os.link(p/"payload.data",p/"alias.data")
   if os.name!="nt":assert (p/"payload.data").stat().st_blocks*512<GB
 # Two genuinely linked deployments share one physical payload, no fake metadata.
 (dirs["mixed-b"]/"payload.data").unlink();os.link(dirs["mixed-a"]/"payload.data",dirs["mixed-b"]/"payload.data")
 # All test preconditions are truly existing on-disk directories and real
 # scanner recognition/proposals. Register only parent repack candidates.
 rid=n.call("root","add",root,"--depth","32")["root_id"]
 scan=n.call("discovery","scan",rid,"--confirm");assert scan["staging"]["baseline_advanced"] and scan["staging"]["filesystem_staging_eligible"],scan
 sid=scan["session_id"];page=n.page(rid,sid,size=100)
 chosen={}
 for r in page["items"]:
  prop=json.loads(n.sql("select proposed_asset_json from discovery_candidates where id=?",(r["id"],))[0][0])
  path=prop["path"]
  if path in names.values():
   assert prop["kind"]=="package" and prop["delivery_form"]=="repack",(path,prop)
   chosen[path]=r["id"]
 assert set(chosen)==set(names.values()),(chosen,names,page)
 selection={"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open"},"expected_revision":n.rev(),"include_ids":list(chosen.values()),"manual_across_filter":True}
 preview=m.preview(n,selection);result=m.apply(n,selection,preview)
 assert len(result["succeeded"])==len(names),result
 bypath={Path(p).name:(a,d) for a,d,p in n.sql("select asset_id,id,canonical_path from deployments")}
 ids={k:bypath[name][0] for k,name in names.items()}
 # Fixture GIVEN only: two on-disk registered deployments belong to one asset,
 # and historical successful verified run timestamps. No launch subsystem
 # exists yet; do not falsely claim candidate execution or synthesize size data.
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update deployments set asset_id=? where id=?",(ids["mixed-a"],bypath[names["mixed-b"]][1]))
  c.execute("update assets set archive_status='archived' where id=?",(ids["mixed-b"],))
  for k in ("old-big","small-old","equal-size","equal-time","mixed-a","partial-big","offline-big","unmeasured-big","copies-big"):
   c.execute("update deployments set last_verified_run_at=datetime('now','-181 days') where id=?",(bypath[names[k]][1],))
  c.execute("update deployments set last_verified_run_at=datetime('now','-10 days') where id=?",(bypath[names["recent-big"]][1],))
  c.execute("update deployments set last_verified_run_at='2025-02-31 12:00:00' where id=?",(bypath[names["invalid-time"]][1],))
  c.execute("update deployments set last_verified_run_at=datetime('now','+10 days') where id=?",(bypath[names["future-time"]][1],))
  c.execute("update catalog_meta set global_revision=global_revision+1")
  c.commit()
 external=base/"excluded-other";external.mkdir();(external/"never-read.txt").write_text("inert")
 (dirs["partial-big"]/"linked-outside").symlink_to(external,target_is_directory=True)
 dirs["offline-big"].rename(base/"offline-preserved")
 return n,ids,dirs,names,bypath
def measure(n,aid):
 return n.call("size","measure",j({"asset_id":aid,"expected_revision":n.rev(),"confirm":True}))
def view(n,f):
 return n.call("views","save",j({"name":"25GB / 180 days exact","filter":f,"expected_revision":n.rev(),"confirm":True}))
def evaluate(n,ids,dirs,names,bypath,view_id):
 pre=n.sql("select id,last_verified_run_at from deployments order by id")
 result=n.call("search","--saved-view",view_id)
 got={x["id"] for x in result["items"]}
 expected={ids["old-big"],ids["copies-big"]}
 assert got==expected,(got,expected,result)
 unknown_usage={x["id"] for x in result["unknown_usage_items"]}
 assert unknown_usage=={ids[k] for k in ("null-big","invalid-time","future-time","mixed-a")},result
 assert {x["id"] for x in result["unknown_size_items"]}=={ids[k] for k in ("partial-big","offline-big","unmeasured-big")},result
 assert result["unknown_usage_assets"]==4 and result["unknown_size_assets"]==3
 assert n.sql("select id,last_verified_run_at from deployments order by id")==pre
 return result
def all_cases(exe,base,layout,replay):
 n,ids,dirs,names,bypath=seed(exe,base,layout,replay)
 before=n.sql("select id,last_verified_run_at from deployments order by id")
 all_sizes={}
 for k in names:
  if k in ("mixed-b","unmeasured-big"):continue
  # confirm omitted must not write or measure, exact revision guard.
  if k=="null-big":
   assert not n.invoke("size","measure",j({"asset_id":ids[k],"expected_revision":n.rev(),"confirm":False}))["ok"]
   assert n.sql("select count(*) from deployment_size_observations")==[(0,)]
  v=measure(n,ids[k]);all_sizes[k]=v
  if k in ("partial-big","offline-big"):assert v["state"]=="unknown" and v["logical_bytes"] is None,v
  else:assert v["state"]=="complete", (k,v)
 assert n.sql("select id,last_verified_run_at from deployments order by id")==before
 assert all_sizes["null-big"]["logical_bytes"]==25*GB and all_sizes["null-big"]["observed_alias_paths"]==all_sizes["null-big"]["unique_physical_files"]+1
 assert all_sizes["old-big"]["logical_bytes"]==25*GB and all_sizes["equal-size"]["logical_bytes"]==10*GB and all_sizes["small-old"]["logical_bytes"]==GB
 assert all_sizes["copies-big"]["logical_bytes"]==25*GB and all_sizes["copies-big"]["observed_alias_paths"]==all_sizes["copies-big"]["unique_physical_files"]
 # Compare actual size/identity against independently read actual physical metadata across mixed deployments.
 actual={}
 for k in ("mixed-a","mixed-b"):
  for x in dirs[k].rglob("*"):
   if x.is_file():
    f=x.stat();actual[(f.st_dev,f.st_ino)]=f.st_size
 assert all_sizes["mixed-a"]["logical_bytes"]==sum(actual.values()),all_sizes["mixed-a"]
 assert all_sizes["mixed-a"]["observed_alias_paths"]>all_sizes["mixed-a"]["unique_physical_files"]
 assert n.call("size","status",ids["unmeasured-big"])["logical_bytes"] is None
 f={"kinds":["package"],"delivery_forms":["repack"],"min_size_bytes":10*GB+1,"idle_days":180}
 saved=view(n,f);assert saved["filter"]==f and saved["scanned"]==False
 assert n.call("views","list")["items"][0]["filter"]==f
 # Check strict exactly 180 days within the same second of production query.
 for i in range(4):
  with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
   epoch=c.execute("select unixepoch('now')").fetchone()[0]
   c.execute("update deployments set last_verified_run_at=datetime(?,'unixepoch','-180 days') where id=?",(epoch,bypath[names["equal-time"]][1]));c.execute("update catalog_meta set global_revision=global_revision+1");c.commit()
  result=n.call("search","--saved-view",saved["id"])
  if n.sql("select unixepoch('now')")==[(epoch,)]:
   assert ids["equal-time"] not in {x["id"] for x in result["items"]};break
 else:raise AssertionError("time boundary test crossed seconds repeatedly")
 # After proving the exact instant above, subsequent GUI/CRUD checks use an
 # unambiguous 179-day Given to avoid crossing a wall-clock second.
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update deployments set last_verified_run_at=datetime('now','-179 days') where id=?",(bypath[names["equal-time"]][1],));c.execute("update catalog_meta set global_revision=global_revision+1");c.commit()
 result=evaluate(n,ids,dirs,names,bypath,saved["id"])
 assert result["total_assets"]==2
 # Explicit saved view update and re-open preserves exact filter, rejects stale.
 edit=n.call("views","save",j({"view_id":saved["id"],"name":"Exact saved filter edited","filter":f,"expected_revision":n.rev(),"confirm":True}))
 assert edit["id"]==saved["id"] and n.call("views","list")["items"][0]["name"]=="Exact saved filter edited"
 assert not n.invoke("views","save",j({"view_id":saved["id"],"name":"stale","filter":f,"expected_revision":n.rev()-1,"confirm":True}))["ok"]
 assert evaluate(n,ids,dirs,names,bypath,edit["id"])["total_assets"]==2
 # Actual identity replacement after complete measurement makes a fresh receipt unknown.
 old=base/"preserved-old-big";dirs["old-big"].rename(old);dirs["old-big"].mkdir()
 changed=measure(n,ids["old-big"]);assert changed["state"]=="unknown" and changed["logical_bytes"] is None
 assert n.call("search","--saved-view",saved["id"])["total_assets"]==1
 return {"layout":layout,"actual_scanner_repack_registration":len(names),"actual_sparse_25GB":True,"hardlink_dedup":True,"distinct_equal_logical_copy":True,"shared_across_deployments_dedup":True,"unknown_partial_offline_unmeasured":True,"null_invalid_future_mixed_usage_unknown":True,"size_equal_and_time_equal_excluded":True,"old_large_positive":True,"real_combination_saved_and_reopened":True,"stale_view_edit_rejected":True,"physical_replacement_unknown":True,"given_only_usage_timestamps_and_existing_grouping":True,"no_candidate_execution":True,"actual_schema":n.call("health")["schema_version"]}
if __name__=="__main__":
 exe=Path(sys.argv[1]);replay=Path(sys.argv[2]);results=[]
 with tempfile.TemporaryDirectory(prefix="pd-v83-lib03-") as d:
  for layout in ("en","zh"):
   base=Path(d)/layout;base.mkdir();results.append(all_cases(exe,base,layout,replay))
 print(j({"passed":len(results),"cases":results}))

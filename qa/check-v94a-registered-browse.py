"""Actual registered location browse: public production registration for real
inert filesystem and Git/suite layouts. Separately marked injected historical
ledger rows isolate Windows lexical/path ambiguity/version/offline semantics,
not Windows installation or recognition. No candidate execution."""
import importlib.util, pathlib, json, sys, tempfile, contextlib, sqlite3, hashlib, os, shutil
from pathlib import Path
def j(x):return json.dumps(x,ensure_ascii=False)
helper=Path(__file__).with_name("check-at-lib-02.py")
sp=importlib.util.spec_from_file_location("driver",helper);mod=importlib.util.module_from_spec(sp);sp.loader.exec_module(mod)
Driver=mod.Driver
def browse(n,**p):return n.call("asset","browse-locations",j(p))
def snapshot(n):
 tables=["assets","deployments","entrypoints","asset_relations","environments","shared_resources","tasks","scan_sessions","scan_coverage","review_batches","operation_journal","saved_views","catalog_meta"]
 return {t:n.sql(f"select * from {t} order by rowid") for t in tables}
def fixture(exe,base,layout):
 n=Driver(exe,base);root=base/"scope";root.mkdir()
 tools=root/("Tools" if layout=="en" else "样例 工具");tools.mkdir();old=root/(tools.name+"-old");old.mkdir()
 for i in range(24):
  folder=tools/(f"Independent-{i:02}" if layout=="en" else f"独立 工具-{i:02}")
  folder.mkdir()
  (folder/"pyproject.toml").write_text('[project]\nname="inert"')
  (folder/"server.py").write_text("# inert, never run")
 nested=tools/"inner-group";nested.mkdir();app=nested/"another";app.mkdir();(app/"pyproject.toml").write_text('[project]\nname="nested"');(app/"server.py").write_text("# inert")
 p=old/"neighbor";p.mkdir();(p/"pyproject.toml").write_text('[project]\nname="neighbor"');(p/"server.py").write_text("# inert")
 script=tools/"standalone.py";script.write_text("# inert standalone")
 rid=n.call("root","add",root,"--depth","32")["root_id"];sc=n.call("discovery","scan",rid,"--confirm");sid=sc["session_id"]
 intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":n.rev()},"action":"accept"}
 pr=n.call("review","preview",j(intent));assert pr["eligible_before_disk_check"]==26,pr
 done=n.call("review","apply",j(intent|{"digest":pr["digest"],"confirm":True}));assert len(done["succeeded"])==26
 p={"display_name":"Independent script","kind":"cli_tool","delivery_form":"single_file","root_path":str(script),"entrypoint":str(script)}
 pr=n.call("asset","manual-preview",j(p));n.call("asset","create-manual",j(p|{"expected_revision":pr["expected_revision"],"digest":pr["digest"],"confirm":True}))
 assert n.call("search")["total_assets"]==27
 return n,root,tools,old,app
def verify(n,root,tools,old,app):
 before=snapshot(n);rev=n.rev();loc=browse(n,directory=str(tools),page_size=10)
 assert loc["total_assets_in_view"]==26 and loc["total_main_assets"]==26 and loc["total_matching_deployments"]==26 and loc["total_child_assets"]==0,loc
 assert loc["filesystem_access"]==False and loc["scanned"]==False and loc["current_availability_verified"]==False
 pages=[browse(n,directory=str(tools),page=x,page_size=10,expected_revision=rev) for x in (1,2,3)]
 ids=[r["asset_id"] for p in pages for r in p["items"]];assert len(ids)==len(set(ids))==26
 direct={x["directory"] for page in (1,2,3) for x in browse(n,directory=str(tools),page_size=10,directory_page=page)["directories"]}
 assert len(direct)==25 and str(tools/"standalone.py") not in direct and str(tools/"inner-group") in direct
 b=browse(n,directory=str(root));assert b["total_main_assets"]==27 and {v["directory"] for v in b["directories"]}=={str(tools),str(old)}
 assert browse(n,directory=str(old))["total_main_assets"]==1
 assert browse(n,directory=str(app))["total_main_assets"]==1
 assert browse(n,directory=str(tools)+"-nonexistent")["status"]=="empty"
 for bad in ["relative","https://host/a","//host/share","C:/a/../b","C:/bad:stream","C:/NUL.txt"]:
  assert not n.invoke("asset","browse-locations",j({"directory":bad}))["ok"]
 for bad in [{"directory":str(tools),"expected_revision":rev+1},{"directory":str(tools),"unlocated":True},{"page":0},{"page_size":101},{"open_files":True}]:
  assert not n.invoke("asset","browse-locations",j(bad))["ok"]
 assert snapshot(n)==before
 # No filesystem revalidation: actual directory is renamed after registration,
 # read must report exactly same historical records and run zero scans/tasks.
 moved=tools.with_name(tools.name+"-moved-actual");tools.rename(moved)
 try: assert browse(n,directory=str(tools),page_size=10)==loc
 finally:moved.rename(tools)
 assert snapshot(n)==before
 # Stale revision on new real metadata edit. Browse itself still zero writes.
 aid=ids[0];a=n.call("asset","show",aid);n.call("asset","edit",aid,a["revision"],j({"quick_note":"new personal note"}))
 edited=snapshot(n);assert not n.invoke("asset","browse-locations",j({"directory":str(tools),"expected_revision":rev}))["ok"] and snapshot(n)==edited
 return {"production_registration":27,"directory_main_unique":26,"stable_pages":3,"immediate_subdirectories":25,"isolated_near_prefix":True,"nested_independent":True,"single_file_in_parent":True,"historical_after_rename":True,"invalid_path_refused":True,"stale_revision_refused":True,"zero_read_writes":True}
def historical(exe,base,layout):
 n=Driver(exe,base);db=n.catalog/"catalog.sqlite3"
 names=["A","B","C","D","E","F","G","H","I"] if layout=="en" else ["甲","乙","丙","丁","戊","己","庚","辛","壬"]
 # Declared pre-existing historical ledger rows, not a scan/test of NTFS.
 # Seed deliberately conflicting normalized spellings and unlocated paths.
 with contextlib.closing(sqlite3.connect(db)) as c:
  c.execute("pragma foreign_keys=on")
  for i,name in enumerate(names):
   c.execute("INSERT INTO assets(id,slug,display_name,kind,archive_status,quick_note,tags_json,created_at,updated_at) VALUES(?,?,?,'app',?,?,?,'t','t')",(f"a{i}",f"a{i}",name,"archived" if i==7 else "active","preserve",'["personal"]'))
  group="SampleTools" if layout=="en" else "样例 工具"
  raw=[
   (0,"one",f"G:/{group}/app-v1",f"G:/{group}/app-v1","v","1","1.0","likely_usable",0),
   (0,"two",f"G:/{group}/app-v2",f"G:/{group}/app-v2","v","2","2.0","offline",0),
   (1,"unique",f"G:/{group}/independent",f"G:/{group}/independent","v","3","3.0","likely_usable",0),
   (2,"neighbor",f"G:/{group}-old/independent",f"G:/{group}-old/independent","v","4","old","suspected_remnant",0),
   (3,"case",f"G:/{group.lower()}/other" if layout=="en" else "G:/CASE/other",None,"v","5",None,"likely_usable",0),
   (4,"wrong",f"G:/{group}/changed","G:/different-folder/changed","v","6",None,"offline",0),
   (5,"collision",f"G:/{group}/collision",f"G:/{group}/collision","v","7",None,"offline",0),
   (6,"collision",f"g:\\{group}\\collision",f"g:\\{group}\\collision","other-volume","9",None,"likely_usable",0),
   (7,"archived",f"G:/{group}/archive",f"G:/{group}/archive","v","8","0.1","not_deployed",1),
  ]
  for i,(a,label,r,cp,vol,fid,ver,h,arc) in enumerate(raw):
   c.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,version,health_status,is_archived,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'installed',?,?,?,'t','t')",(f"d{i}",f"a{a}",label,r,cp,vol,fid,ver,h,arc))
   c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,created_at,updated_at) VALUES(?,?,?,'primary','executable',?,1,'t','t')",(f"e{i}",f"d{i}","inert",r+"/main.exe"))
  c.commit()
 before=snapshot(n);x=browse(n,directory=f"G:/{group}");assert x["total_main_assets"]==2 and x["total_matching_deployments"]==3,x
 a=next(v for v in x["items"] if v["asset_id"]=="a0");assert a["matching_deployment_count"]==2 and {d["version"] for d in a["deployments"]}=={"1.0","2.0"} and any(d["health_status"]=="offline" for d in a["deployments"])
 assert browse(n,directory=f"G:/{group}-old")["total_main_assets"]==1
 if layout=="en":
  assert x["case_variant_not_merged"]==True and browse(n,directory="G:/SAMPLETOOLS")["status"]=="spelling_unverified"
  assert browse(n,directory="g:/sampletools")["total_main_assets"]==1
 else:assert browse(n,directory="G:/case")["status"]=="spelling_unverified"
 unknown=browse(n,unlocated=True);assert unknown["total_assets_in_view"]==4 and unknown["unlocated_deployments"]==3,unknown
 assert {r["asset_id"] for r in unknown["items"]}=={"a4","a5","a6","a8"}
 assert {d["path_issue"] for r in unknown["items"] for d in r["deployments"]}=={"unverified_path","conflicting_registered_identity"}
 hist=browse(n,directory=f"G:/{group}",include_archived=True);assert hist["total_archived_assets"]==1 and hist["total_main_assets"]==2 and hist["total_matching_deployments"]==4
 assert snapshot(n)==before
 return {"historical_rows_only_not_ntfs":True,"two_versions_one_main_asset":True,"offline_visible":True,"case_variant_not_merged":True,"both_conflicting_volumes_unlocated":True,"root_canonical_disagreement_unlocated":True,"asset_without_location_visible":True,"archived_opt_in":True,"zero_writes":True}
if __name__=="__main__":
 exe=Path(sys.argv[1]).absolute()
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v94a-location-") as t:
   n,root,tools,old,app=fixture(exe,Path(t),layout);print(j({"layout":layout,**verify(n,root,tools,old,app)}),flush=True)
  with tempfile.TemporaryDirectory(prefix="pd-v94a-history-") as t:print(j({"layout":layout,**historical(exe,Path(t),layout)}),flush=True)
 print(j({"passed":4}),flush=True)

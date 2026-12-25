import tempfile,sqlite3,subprocess,json,sys
from pathlib import Path
exe=Path(sys.argv[1]).absolute()
with tempfile.TemporaryDirectory(prefix="pd-v60-") as t:
 tmp=Path(t);r=tmp/"scope";r.mkdir();db=tmp/"db";db.mkdir()
 for title,sub in [("Renderer","linked"),("渲染 工具","关联_库")]:
  root=r/title;root.mkdir();(root/"main.cpp").write_text("int main() {return 0;}")
  (root/"CMakeLists.txt").write_text(f"project(Test)\nadd_subdirectory(libs/{sub})\nadd_subdirectory(libs/unlinked)\nadd_executable(Test main.cpp)\ntarget_link_libraries(Test PRIVATE Math)\n")
  for child,body in [(sub,"add_library(Math STATIC file.cpp)"),("unlinked","add_library(Other STATIC file.cpp)"),("independent","add_executable(Other file.cpp)")]:
   d=root/"libs"/child;d.mkdir(parents=True);(d/"CMakeLists.txt").write_text(body+"\n");(d/"file.cpp").write_text("// inert")
  e=root/"tools";e.mkdir();(e/"tool.exe").write_bytes(b"MZ inert")
 def call(*a,ok=True):
  p=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,a)],capture_output=True,text=True,timeout=90);v=json.loads(p.stdout)
  if ok:assert v["ok"],v;return v["data"]
  return v
 def sql(q,*a):
  with sqlite3.connect(db/"catalog.sqlite3") as c:return c.execute(q,a).fetchall()
 call("init");rid=call("root","add",r,"--depth",12)["root_id"]
 def scan():
  j=call("discovery","prepare",rid,"--confirm")["task_id"];v=call("discovery","run",j);assert v["status"]=="completed",v;return v["results"][0]["session_id"]
 def candidate(sid):
  return {json.loads(data)["path"]:(json.loads(data),tier,cid) for data,tier,cid in sql("select proposed_asset_json,tier,id from discovery_candidates where scan_id=?",sid)}
 sid=scan();rows=candidate(sid)
 for title,sub in [("Renderer","linked"),("渲染 工具","关联_库")]:
  data,tier,cid=rows[title+"/libs/"+sub];assert data["kind"]=="component" and data["owner"]==title and tier=="excluded_log" and data["verified_component_projection"],data
  assert int(data["identity"]["file_id"],16)==(r/title/"libs"/sub).stat().st_ino and data["entries"]==[]
  for child in ("unlinked","independent","tools/tool.exe"):
   v=rows.get(title+"/"+("libs/" if "/" not in child else "")+child);assert not v or not v[0]["owner"],v
 p=call("discovery","query",json.dumps({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"include_local_labels":True}}}))
 mapped={x["id"]:x for x in p["items"]};data,tier,cid=rows["Renderer/libs/linked"];dto=mapped[cid];assert dto["reviewable"]==False and dto["membership"]=="child"
 x=call("discovery","query",json.dumps({"method":"discovery.relations","params":{"root_id":rid,"session_id":sid,"location_ref":dto["location_ref"],"include_local_labels":True,"page":1,"page_size":100}}));assert x["total_matches"]==1 and x["items"][0]["kind"]=="bundled_component"
 filt={"kind":"component","include_local_labels":True};sel={"session_id":sid,"root_id":rid,"filter":filt,"expected_revision":p["revision"],"include_ids":[cid]}
 rev=call("review","preview",json.dumps({"selection":sel,"action":"accept"}),ok=False);assert not rev["ok"] or rev["data"]["eligible_before_disk_check"]==0
 assert sql("select count(*) from assets")==[(0,)]
 pin={"scan_id":sid,"candidate_id":cid,"kind":"project","independent":True,"expected_revision":p["revision"]}
 plan=call("review","pin-preview",json.dumps(pin));deny=call("review","pin-apply",json.dumps(pin|{"digest":plan["digest"],"confirm":False}),ok=False);assert not deny["ok"]
 call("review","pin-apply",json.dumps(pin|{"digest":plan["digest"],"confirm":True}));assert sql("select count(*) from user_overrides")==[(1,)] and sql("select count(*) from assets")==[(0,)]
 sid2=scan();after,tier,_=candidate(sid2)["Renderer/libs/linked"];assert after["kind"]=="project" and after["owner"] is None and after["manual_decision"]["state"]=="retained_same_identity" and after["manual_decision"]["independent"] and tier=="pending_review",(after,tier)
 pth=r/"Renderer/libs/linked";pth.rename(tmp/"old-physical");pth.mkdir();(pth/"CMakeLists.txt").write_text("add_library(Math STATIC file.cpp)\n");(pth/"file.cpp").write_text("// different inert file")
 sid3=scan();fresh=candidate(sid3)["Renderer/libs/linked"][0];assert fresh["identity"]!=after["identity"] and fresh["manual_decision"]["state"]=="prior_path_identity_changed" and fresh["manual_decision"].get("independent")!=True,fresh
 assert sql("select count(*) from assets")==[(0,)] and sql("select count(*) from user_overrides")==[(1,)]
 print(json.dumps({"literal_cmake_linked_component_projections":2,"distinct_physical_id_verified":True,"not_linked_same_folder_no_owner":True,"independent_executable_no_owner":True,"same_named_tools_not_guessed":True,"read_dto_nonreviewable":True,"typed_relation_visible":True,"manual_pin_explicit_confirmation":True,"same_identity_correction_retained":True,"replacement_no_inherited_independence":True,"zero_auto_registrations":True},ensure_ascii=False))

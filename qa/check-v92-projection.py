"""Actual production CLI+SQLite: standard Windows image shape on engineering
host is not Windows provider or runtime verification."""
import argparse,importlib.util,json,tempfile,hashlib
from pathlib import Path
def mod(name):
 p=Path(__file__).with_name(name+".py");s=importlib.util.spec_from_file_location(name,p);m=importlib.util.module_from_spec(s);s.loader.exec_module(m);return m
f=mod("make-v92-jpackage-fixtures");a=mod("check-at-lib-02")
def run(exe,base,layout):
 n=a.Driver(exe,base);root=base/"scope";root.mkdir();paths,truth=f.fixture(root,layout)
 oracle=Path(__file__).with_name("v92-fixture-oracle.json").read_bytes();assert hashlib.sha256(oracle).hexdigest()=="af356eda4acd554ac9c990ab5e2141cb38a877fe39452d1581e16c89ed3e2ea3" and json.loads(oracle)[layout]==truth
 rid=n.call("root","add",root,"--depth","32")["root_id"];sc=n.call("discovery","scan",rid,"--confirm");assert sc["staging"]["baseline_advanced"],sc;sid=sc["session_id"]
 raw=n.sql("select summary_json from scan_sessions where id=?",[sid])[0][0];projection=json.loads(raw)["jpackage_runtime_evidence_v92"];assert projection["state"]=="observed",projection
 expected={Path(paths[k]["root"]).relative_to(root).as_posix() for k,v in truth.items() if v in ("complete_layout_only","complete_layout_conflict")}
 actual={v["image_root"] for v in projection["items"]};assert actual==expected,(projection,expected)
 assert all(v["configuration_contents_read"] is False and v["launcher_runtime_selection_known"] is False and v["runtime_verified"] is False for v in projection["items"])
 for x in projection["items"]:
  if x["image_root"]==Path(paths["optional_java"]["root"]).relative_to(root).as_posix():assert len(x["optional_members"])==3
  if x["image_root"]==Path(paths["plain"]["root"]).relative_to(root).as_posix():assert x["optional_members"]==[]
  if x["image_root"]==Path(paths["multi"]["root"]).relative_to(root).as_posix():assert len(x["other_runtime_layouts"])==1
 assert f.CONFIG_SENTINEL not in raw
 public=n.query("discovery.overview",{"root_id":rid,"session_id":sid});assert "jpackage_runtime_evidence_v92" not in a.j(public)
 assert all(n.rows(t)==[] for t in ("assets","environments","entrypoints","asset_relations","review_batches"))
 return {"layout":layout,"actual_cli":True,"actual_sqlite":True,"complete_layout_candidates":len(actual),"not_native_windows_provider":True,"unknown_evidence":projection["unknown"],"cfg_payload_absent_from_summary":True,"private_projection_not_public":True,"no_formal_writes":True,"no_runtime_claim":True,"native_commands_optional":True,"optional_members_three":True,"hardlinked_optional_command_does_not_propose":True,"installed_xml_optional":True,"multiple_runtime_evidence":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);a0=p.parse_args()
 for lay in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v92-layout-") as x:print(a.j(run(a0.exe,Path(x),lay)),flush=True)

"""Actual formal import vs activation: valid simulation-only syntax remains disabled."""
import argparse,importlib.util,tempfile,json
from pathlib import Path
sp=importlib.util.spec_from_file_location("a",Path(__file__).with_name("check-at-dis-03.py"));a=importlib.util.module_from_spec(sp);sp.loader.exec_module(a)
def run(exe,base,layout):
 n,root,folder,rid,marker=a.fixture(exe,base,layout)
 cases={}
 shared=json.loads(a.pack("shared"));shared["rules"][0]["extract"]["shared_resources"]=[{"glob":["models/*.gguf"],"resource_type":"model"}]
 parent=json.loads(a.pack("parent"));parent["rules"].append(dict(parent["rules"][0],id="fixture.rule.child",when={"parent_has_rule_match":"fixture.rule.parent"}))
 for k,p,msg in [("shared",shared,"shared_resources"),("parent",parent,"parent_has_rule_match")]:
  id=a.import_pack(n,a.j(p));before=a.m.snapshot(n)
  v=n.invoke("rules","activation-preview",a.j({"id":id,"enabled":True}))
  assert not v["ok"] and v["error"]["code"]=="ERR_VALIDATION" and msg in v["error"]["message"],v
  v=n.invoke("rules","set-enabled",a.j({"id":id,"enabled":True,"expected_revision":n.rev(),"digest":"0"*64,"confirm":True}))
  assert not v["ok"] and v["error"]["code"]=="ERR_VALIDATION" and msg in v["error"]["message"] and a.m.snapshot(n)==before,v
  cases[k]=id
 # Explicit unsupported parent ID field cannot be silently imported; personal
 # namespace is reserved; declaring personal priority inside an imported pack
 # is safe only as externally-clamped pack (actual same scope behavior tested below).
 invalid=json.loads(a.pack("bad"));invalid["rules"][0]["parent_asset_id"]="other"
 v,_,_=a.m.request(n,"import-pack",{"yaml_content":a.j(invalid)});assert v["error"]["code"]=="ERR_VALIDATION"
 invalid=json.loads(a.pack("bad"));invalid["pack_id"]="personal.external"
 v,_,_=a.m.request(n,"import-pack",{"yaml_content":a.j(invalid)});assert v["error"]["code"]=="ERR_VALIDATION"
 good=a.import_pack(n,a.pack("supported"));a.toggle(n,good,True);sid=a.scan(n,rid)
 r=a.find(n,sid,folder);assert r[1]=="pending_review" and r[3]["kind"]=="package" and any(e["source"]=="pack" and e["pack_id"]=="fixture.supported" for e in r[4]),r
 assert n.sql("select pack_id,is_enabled from recognition_rule_packs order by pack_id")==[("fixture.parent",0),("fixture.shared",0),("fixture.supported",1)]
 assert not marker.exists() and n.sql("pragma foreign_key_check")==[]
 return {"layout":layout,"simulation_only_shared_and_parent_imported_disabled":True,"explicit_preview_and_apply_refuse":True,"parent_id_and_personal_namespace_rejected":True,"supported_formal_scan_actual_pack_tier":True,"no_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);args=p.parse_args();res=[]
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v86-rule-") as t:res.append(run(args.exe,Path(t),layout))
 print(a.j({"passed":len(res),"results":res}))

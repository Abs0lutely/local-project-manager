"""Actual extra positive/negative controls; no user file or candidate execution."""
import argparse,importlib.util,tempfile,json,os
from pathlib import Path
sp=importlib.util.spec_from_file_location("at03",Path(__file__).with_name("check-at-dis-03.py"));a=importlib.util.module_from_spec(sp);sp.loader.exec_module(a)
def case(exe,base,layout,mode):
 n,root,folder,rid,marker=a.fixture(exe,base,layout)
 p=a.pack("x")
 q=a.pack("y","package","repack",.90) if mode=="same" else a.pack("y","project","self_deployed",.77 if mode=="exact" else .76)
 x=a.import_pack(n,p);y=a.import_pack(n,q);a.toggle(n,x,True);a.toggle(n,y,True)
 sid=a.scan(n,rid);r=a.find(n,sid,folder)
 assert r[1]=="pending_review" and r[2]!="conflict" and r[3]["kind"]=="package" and len([e for e in r[4] if e["source"]=="pack"])==2,r
 # Newly discovered external entry with explicit formal registration.
 assert r[3]["entries"],r
 for e in r[3]["entries"]:assert e["requires_review"] and e["created_by"]=="rule_pack" and e["identity"]["file_id"],e
 assert not n.rows("assets") and not n.rows("entrypoints")
 sel={"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open"},"expected_revision":n.rev(),"include_ids":[r[0]],"manual_across_filter":True}
 prev=a.m.d.preview(n,sel);assert prev["eligible_before_disk_check"]==1,prev
 assert r[3]["kind"]=="package"
 done=a.m.d.apply(n,sel,prev);assert len(done["succeeded"])==1,done
 eps=n.sql("select role,requires_review,is_preferred,target_file_id,created_by,program_path from entrypoints")
 assert eps and all(v[1:3]==(1,0) and v[3] and v[4]=="rule_pack" and Path(v[5]).is_file() for v in eps),eps
 assets=n.rows("assets");entries=n.rows("entrypoints")
 a.toggle(n,y,False);assert n.rows("assets")==assets and n.rows("entrypoints")==entries
 # Duplicate rule id across two packs rejected on formal enable.
 dup=json.loads(a.pack("z"));dup["rules"][0]["id"]="fixture.rule.x";z=a.import_pack(n,a.j(dup))
 bad=n.invoke("rules","activation-preview",a.j({"id":z,"enabled":True}));assert bad["error"]["code"]=="ERR_VALIDATION",bad
 # Existing disabled same pack different version cannot both be enabled.
 ver=json.loads(p);ver["version"]="2.0.0";ver["rules"][0]["id"]="fixture.rule.x2";vid=a.import_pack(n,a.j(ver))
 bad=n.invoke("rules","activation-preview",a.j({"id":vid,"enabled":True}));assert bad["error"]["code"]=="ERR_VALIDATION",bad
 # Formal unsupported segmented scan refuses before preparation writes.
 oldtasks=n.rows("tasks");bad=n.invoke("discovery","prepare",rid,"--confirm","--segmented");assert bad["error"]["code"]=="ERR_VALIDATION" and n.rows("tasks")==oldtasks,bad
 assert not marker.exists() and not n.sql("pragma foreign_key_check")
 return {"layout":layout,"mode":mode,"two_pack_agree_or_threshold_no_conflict":True,"lock_entries_registered":len(eps),"created_by_rule_pack":True,"same_rule_id_and_version_conflicts_rejected":True,"segmented_fail_closed":True,"no_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);arg=p.parse_args();out=[]
 for layout in ("en","zh"):
  for mode in ("same","exact","above"):
   with tempfile.TemporaryDirectory(prefix="pd-v85-controls-") as t:out.append(case(arg.exe,Path(t),layout,mode))
 print(a.j({"passed":len(out),"results":out}))

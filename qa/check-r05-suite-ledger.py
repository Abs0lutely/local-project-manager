"""Actual frozen R05 EN/ZH plus R06/unsafe controls. No candidates executed."""
import sys,tempfile,json,hashlib,os,shutil
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate,v52_endpoints as b
def j(v):return json.dumps(v,ensure_ascii=False)
def reject(f):
 try:f()
 except ValueError:return True
 return False
def fixture(base,layout,number=5):
 root,f=b.exact_case(None,generate,base,layout,number,"fresh")
 for k,v in [('expect',f.expect),('provider',f.providers)]:assert v==json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R{number:02d}-{layout}-fresh-{k}.json').read_text())
 return root,f
def start(base,root,depth=32):
 n=audit.Native(exe,base/"db");rid=n.call("root","add",str(root),"--depth",str(depth))["root_id"];s,rows,_,_=n.cycle(rid);return n,rid,s["session_id"],rows
def args(n,rid,sid,f):return {"root_id":rid,"session_id":sid,"relative_path":f.expect["main"][0]["path"],"expected_revision":n.call("health")["global_revision"]}
def preview(n,p):return n.call("suite","preview",j(p))
def apply(n,p,pre,confirm=True):return n.call("suite","apply",j(p|{"digest":pre["digest"],"confirm":confirm}))
def undo(n,a):return n.call("review","undo",j({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}))
def counts(n):return [n.query("select count(*) from "+table)[0][0] for table in ("assets","deployments","entrypoints","shared_resources","environments","asset_relations")]
def scan_receipt(n,sid):return json.loads(n.query("select summary_json from scan_sessions where id=?",(sid,))[0][0])
def check(n,root,f,a):
 assert counts(n)==[5,5,5,1,1,12],counts(n)
 home=n.call("search");assert home["total_assets"]==1 and home["total_child_matches"]==4 and home["items"][0]["id"]==a["parent_asset_id"]
 paths={Path(p).relative_to(root).as_posix():(aid,did,fid) for aid,did,p,fid in n.query("select asset_id,id,canonical_path,root_dir_file_id from deployments")}
 assert len(paths)==5 and all(v[2] for v in paths.values())
 rootname=f.expect["main"][0]["path"];assert paths[rootname][0]==a["parent_asset_id"]
 model=next(v["target"] for v in f.expect["relations"] if v["kind"]=="uses_resource")
 modelrow=n.query("select s.id,s.canonical_path,i.file_index,i.observed_link_count from shared_resources s join resource_file_identities i on i.resource_id=s.id")[0]
 assert Path(modelrow[1]).relative_to(root).as_posix()==model and modelrow[3]==1
 if os.name!="nt":assert modelrow[2]==format((root/model).stat().st_ino,"x")
 assert n.query("select count(*) from resource_file_aliases")==[(1,)]
 expected=[];actual=[]
 for e in f.expect["relations"]:
  if e["kind"]=="parent_child":expected.append((paths[e["target"]][0],paths[e["source"]][0],"parent_child"))
  elif e["kind"]=="uses_resource":expected.append((paths[e["source"]][0],modelrow[0],"uses_resource"))
 for source,target,kind in n.query("select source_asset_id,coalesce(target_asset_id,target_resource_id),relation_type from asset_relations where relation_type in ('parent_child','uses_resource')"):actual.append((source,target,kind))
 assert sorted(expected)==sorted(actual)
 env=n.query("select root_path,metadata_json from environments")[0];met=json.loads(env[1]);assert met["source"]=="observed_environment_v66" and not met["runtime_verified"]
 assert n.query("select count(*) from asset_relations where relation_type='uses_env'")==[(4,)]
 for did,p,eid,fid,locked in n.query("select d.id,e.program_path,e.id,e.target_file_id,e.requires_review from deployments d join entrypoints e on e.deployment_id=d.id"):
  assert locked==1 and fid
  if os.name!="nt":assert fid==format(Path(p).stat().st_ino,"x")
 parent=n.call("asset","show",a["parent_asset_id"])
 assert len(parent["suite_members"])==4 and len(parent["suite_shared_resources"])==1
 modelview=parent["suite_shared_resources"][0];assert modelview["consumer_count"]==4 and {v["asset_id"] for v in modelview["consumers"]}=={paths[v["source"]][0] for v in f.expect["relations"] if v["kind"]=="uses_resource"}
 assert len(parent["suite_shared_environments"])==1
 for child in modelview["consumers"]:
  d=n.call("asset","show",child["asset_id"]);assert d["suite_members"][0]["parent_asset_id"]==a["parent_asset_id"] and d["suite_shared_resources"][0]["consumer_count"]==4
 assert n.query("pragma foreign_key_check")==[]
 return paths
result=[]
for layout in ("en","zh"):
 with tempfile.TemporaryDirectory(prefix="pd-r05-") as tmp:
  base=Path(tmp);root,f=fixture(base,layout);n,rid,sid,_=start(base,root)
  snapshot=scan_receipt(n,sid);assert snapshot["resource_evidence_v68"]["state"]=="complete" and len(snapshot["resource_evidence_v68"]["items"][0]["consumer_claims"])==4
  assert counts(n)==[0]*6
  p=args(n,rid,sid,f);pr=preview(n,p);assert pr["child_count"]==4 and pr["shared_resources"]==1 and pr["environments"]==1 and pr["launch_locked"]
  assert reject(lambda:apply(n,p,pr,False)) and reject(lambda:apply(n,p,pr|{"digest":"0"*64})) and counts(n)==[0]*6
  a=apply(n,p,pr);check(n,root,f,a);assert reject(lambda:apply(n,p,pr))
  undo(n,a);assert counts(n)==[0]*6
  p=args(n,rid,sid,f);a=apply(n,p,preview(n,p));paths=check(n,root,f,a)
  s,_,_,_=n.cycle(rid);sid=s["session_id"];assert check(n,root,f,a)==paths
  r=n.call("resource","status",j({"root_id":rid,"session_id":sid,"include_local_labels":True}))
  assert r["current_receipt"]=="complete" and r["items"][0]["status"]=="registered" and len(r["items"][0]["consumers"])==4
  p=args(n,rid,sid,f);assert reject(lambda:preview(n,p)) and reject(lambda:undo(n,a))
  # Replace same bytes at the exact old child path: the old physical/ledger record is never reassigned.
  child=next(e["source"] for e in f.expect["relations"] if e["kind"]=="parent_child");old=root/child;spare=old.with_name(old.name+"-old-inert");old.rename(spare);shutil.copytree(spare,old)
  s,_,_,_=n.cycle(rid);sid=s["session_id"];assert reject(lambda:preview(n,args(n,rid,sid,f)))
  assert counts(n)==[5,5,5,1,1,12] and n.query("pragma foreign_key_check")==[]
  result.append({"layout":layout,"original_frozen":True,"main_count":1,"child_assets":4,"physical_shared_model":1,"resource_reverse_consumers":4,"formal_environment":1,"environment_refs":4,"locked_entries":5,"undo_and_repeat":True,"old_identity_unchanged_after_replacement":True,"no_execution":True})
# Separate explicit negative controls; not modifications to original oracle.
neg=[]
for mode in ("r06","partial","doc_change","duplicate_config","child_replace","same_name_copy","existing_parent","existing_environment"):
 with tempfile.TemporaryDirectory(prefix="pd-r05-negative-") as tmp:
  base=Path(tmp);root,f=fixture(base,"en",6 if mode=="r06" else 5)
  if mode=="same_name_copy":
   other=root/"other-models";other.mkdir();source=root/next(e["target"] for e in f.expect["relations"] if e["kind"]=="uses_resource");(other/source.name).write_bytes(source.read_bytes())
  n,rid,sid,rows=start(base,root,1 if mode=="partial" else 32)
  p=args(n,rid,sid,f)
  if mode in ("r06","partial"):
   assert reject(lambda:preview(n,p)) and counts(n)==[0]*6,mode
   if mode=="r06":assert len([v for v in rows if v["tier"]=="auto_recommended" and v["owner"] is None])==4
  elif mode=="existing_parent":
   intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"package","include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
   pr=n.call("review","preview",j(intent));n.call("review","apply",j(intent|{"confirm":True,"digest":pr["digest"]}));assert counts(n)[0]==1
   p=args(n,rid,sid,f);pr=preview(n,p);assert not pr["creates_parent"]
   a=apply(n,p,pr);check(n,root,f,a);undo(n,a);assert counts(n)==[1,1,1,0,0,0]
  elif mode=="existing_environment":
   st=n.call("environment","status",j({"root_id":rid,"session_id":sid,"include_local_labels":True}));it=st["items"][0]
   ep={"root_id":rid,"session_id":sid,"location_ref":it["location_ref"],"expected_revision":st["revision"]}
   ev=n.call("environment","preview",j(ep));n.call("environment","apply",j(ep|{"confirm":True,"digest":ev["digest"]}));assert counts(n)==[0,0,0,0,1,0]
   p=args(n,rid,sid,f);a=apply(n,p,preview(n,p));assert a["created_environment_count"]==0;check(n,root,f,a);undo(n,a);assert counts(n)==[0,0,0,0,1,0]
  elif mode=="same_name_copy":
   a=apply(n,p,preview(n,p));check(n,root,f,a);assert n.query("select count(*) from shared_resources")==[(1,)]
   assert other.exists()
  else:
   pr=preview(n,p);suite=root/f.expect["main"][0]["path"];child=root/next(e["source"] for e in f.expect["relations"] if e["kind"]=="parent_child")
   if mode=="doc_change":(suite/"README.md").write_text("Discussion only. Not a distribution.",encoding="utf-8")
   elif mode=="duplicate_config":(child/"settings.json").write_text('{"model":"../models/shared.gguf","model":"../models/shared.gguf","environment":"../environment"}',encoding="utf-8")
   elif mode=="child_replace":spare=child.with_name(child.name+"-old");child.rename(spare);shutil.copytree(spare,child)
   assert reject(lambda:apply(n,p,pr)) and counts(n)==[0]*6
  neg.append(mode)
print(j({"passed":len(result),"cases":result,"controls":neg}))

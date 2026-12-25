import tempfile,sys,json,hashlib,sqlite3,shutil,os
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(fn):
 try:fn()
 except ValueError:return True
 return False
out=[]
for layout in ("en","zh"):
 with tempfile.TemporaryDirectory(prefix="pd-r16-") as t:
  base=Path(t);r,f=b.exact_case(None,generate,base,layout,16,"fresh");n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  x=f.expect["checks"];hard=x["hard_links"];copy=x["copy_independent"];trained=x["user_trained"];projects={a["path"] for a in f.expect["main"]}
  assert (r/hard[0]).stat().st_ino==(r/hard[1]).stat().st_ino and (r/copy).stat().st_ino!=(r/hard[0]).stat().st_ino and (r/copy).read_bytes()==(r/hard[0]).read_bytes()
  assert (r/hard[0]).stat().st_nlink==2
  def status(s,labels=True):return n.call("resource","status",json.dumps({"root_id":rid,"session_id":s,"include_local_labels":labels}))
  def counts():return [n.query("select count(*) from "+table)[0][0] for table in ("assets","shared_resources","resource_file_identities","resource_file_aliases","asset_relations")]
  s,rows,_,panel=n.cycle(rid);sid=s["session_id"];assert counts()==[0,0,0,0,0]
  assert {a["path"] for a in rows if a["tier"]=="auto_recommended"}==projects
  st=status(sid);assert st["current_receipt"]=="complete" and len(st["items"])==3 and not st["can_register"],st
  assert st["distinct_logical_bytes"]==sum((r/y).stat().st_size for y in (hard[0],copy,trained)) and st["reclaimable_bytes"] is None
  paths={tuple(sorted(a["aliases"])):a for a in st["items"]};a=paths[tuple(sorted(hard))]
  assert a["alias_count"]==2 and a["observed_link_count"]==2 and len(a["consumers"])==2 and not a["model_format_verified"]
  assert paths[(trained,)]["user_trained"] and paths[(copy,)]["alias_count"]==1
  i={"root_id":rid,"session_id":sid,"expected_revision":st["revision"]};assert reject(lambda:n.call("resource","preview",json.dumps(i)))
  intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":st["revision"]},"action":"accept"}
  p=n.call("review","preview",json.dumps(intent));assert p["eligible_before_disk_check"]==2
  n.call("review","apply",json.dumps(intent|{"digest":p["digest"],"confirm":True}));assert counts()==[2,0,0,0,0]
  st=status(sid);assert st["can_register"]
  def pre(s):
   j={"root_id":rid,"session_id":s,"expected_revision":status(s)["revision"]}
   p=n.call("resource","preview",json.dumps(j));assert p["new_resources"]==3 and p["new_relations"]==2 and p["new_assets"]==0;return j,p
  def apply(j,p,confirm):return n.call("resource","apply",json.dumps(j|{"digest":p["digest"],"confirm":confirm}))
  j,p=pre(sid);assert reject(lambda:apply(j,p,False)) and reject(lambda:apply(j,p|{"digest":"0"*64},True)) and counts()==[2,0,0,0,0]
  a=apply(j,p,True);assert counts()==[2,3,3,4,2] and reject(lambda:apply(j,p,True))
  undone=n.call("review","undo",json.dumps({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}));assert undone["restored_resources"]==3 and counts()==[2,0,0,0,0] and all((r/y).is_file() for y in hard+[copy,trained])
  j,p=pre(sid);a=apply(j,p,True);assert counts()==[2,3,3,4,2]
  # Actual formal table join: three physical identities; two aliases one ID;
  # two different assets reference that same resource.
  ledger=n.query("SELECT s.id,s.canonical_path,s.resource_type,s.file_size_bytes,s.origin_type,s.protection_level,i.file_index,i.observed_link_count FROM shared_resources s JOIN resource_file_identities i ON s.id=i.resource_id ORDER BY s.id")
  aliases=n.query("SELECT resource_id,relative_path FROM resource_file_aliases ORDER BY relative_path");mapping={p:id for id,p in aliases};assert mapping[hard[0]]==mapping[hard[1]] and mapping[copy]!=mapping[hard[0]] and mapping[trained]!=mapping[hard[0]]
  train=next(q for q in ledger if q[0]==mapping[trained]);assert train[4:6]==("user_trained","user_trained")
  assert {v[6] for v in ledger}=={format((r/p).stat().st_ino,"x") for p in [hard[0],copy,trained]}
  assert sum(v[3] for v in ledger)==st["distinct_logical_bytes"] and all(v[2]=="model" for v in ledger)
  edges=n.query("SELECT a.display_name,l.target_resource_id,l.link_mechanism,l.relation_type FROM asset_relations l JOIN assets a ON a.id=l.source_asset_id ORDER BY a.display_name")
  assert len(edges)==2 and all(y[1:]==(mapping[hard[0]],"config_ref","uses_resource") for y in edges)
  s2,*_=n.cycle(rid);sid2=s2["session_id"];st2=status(sid2);assert not st2["can_register"] and all(v["status"]=="registered" for v in st2["items"]) and not st2["historical"],st2
  assert n.query("SELECT resource_id,relative_path FROM resource_file_aliases ORDER BY relative_path")==aliases and counts()==[2,3,3,4,2]
  assert reject(lambda:n.call("resource","undo",json.dumps({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True})))
  # Same physical data can have a changed config claim; do not rewrite prior relation.
  proj=r/sorted(projects)[0];(proj/"settings.json").write_text(json.dumps({"model":"../model-copy/copy.safetensors"}))
  # Chinese fixture projects can be nested; compute a correct relative path rather than altering oracle.
  rel=os.path.relpath(r/copy,proj).replace(os.sep,"/");(proj/"settings.json").write_text(json.dumps({"model":rel}))
  s3,*_=n.cycle(rid);sid3=s3["session_id"];st3=status(sid3);assert not st3["can_register"] and any(v["status"]=="conflict" for v in st3["items"]) and counts()==[2,3,3,4,2],st3
  assert n.query("SELECT a.display_name,l.target_resource_id,l.link_mechanism,l.relation_type FROM asset_relations l JOIN assets a ON a.id=l.source_asset_id ORDER BY a.display_name")==edges
  # Scope goes partial; preserve all formal records and mark evidence unknown.
  n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[str(Path(trained).parent)],"expected_revision":st3["revision"],"confirm":True}))
  s4,*_=n.cycle(rid);sid4=s4["session_id"];st4=status(sid4,False)
  assert not st4["can_register"] and len(st4["historical"])==3 and all(v["name"] is None for v in st4["historical"]) and counts()==[2,3,3,4,2]
  assert b.baseline(n,rid)==sid3
  out.append({"layout":layout,"original_linux_hardlinks_actual":True,"three_formal_resources":True,"four_aliases":True,"two_consumers_same_resource":True,"independent_equal_copy":True,"logical_bytes_unique_identity":True,"trained_protected":True,"no_model_hash_or_execution":True,"explicit_confirm_undo":True,"same_scan_reopen_and_rescan_stable":True,"changed_config_conflicts_prior_preserved":True,"partial_unknown_prior_preserved":True,"physical_allocated_or_reclaimable_not_claimed":True})
print(json.dumps({"passed":len(out),"cases":out,"platform":"Linux, actual POSIX physical links; NTFS not run"},ensure_ascii=False,indent=2))

"""Frozen original R02 layouts, explicit manual relation rather than automatic recognition."""
import tempfile,sys,json,hashlib,os
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(f):
 try:f()
 except ValueError:return True
 return False
def j(v):return json.dumps(v,ensure_ascii=False)
out=[]
for layout in ('en','zh'):
 with tempfile.TemporaryDirectory(prefix="pd-r02-") as t:
  base=Path(t);root,f=b.exact_case(None,generate,base,layout,2,"fresh")
  for what,value in [('expect',f.expect),('provider',f.providers)]:
   assert value==json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R02-{layout}-fresh-{what}.json').read_text())
  n=audit.Native(exe,base/"db");rid=n.call("root","add",str(root),"--depth","32")["root_id"];scan,rows,cov,panel=n.cycle(rid);sid=scan["session_id"]
  assert n.query("select count(*) from assets")==[(0,)]
  assert {r["path"] for r in rows if r["tier"]=="auto_recommended"}=={r["path"] for r in f.expect["main"]}
  assert len(f.expect["relations"])==2
  def accept(kind):
   p={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":kind,"include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
   plan=n.call("review","preview",j(p));n.call("review","apply",j(p|{"digest":plan["digest"],"confirm":True}))
  accept("project");accept("cli_tool")
  assert n.call("search")["total_assets"]==3
  ids={str(Path(p).relative_to(root)): (aid,did) for aid,did,p in n.query("SELECT asset_id,id,root_path FROM deployments")}
  def choices(rel):return n.call("asset","component-choices",j({"scan_id":sid,"relative_path":rel}))
  def args(rel,parent):return {"action":"mark_bundled","scan_id":sid,"relative_path":rel,"parent_asset_id":ids[parent][0],"parent_deployment_id":ids[parent][1]}
  def preview(p):return n.call("asset","relation-preview",j(p))
  def apply(p,pre,confirm=True):return n.call("asset","adjust-relation",j(p|{"expected_revision":pre["expected_revision"],"digest":pre["digest"],"confirm":confirm}))
  def undo(x):return n.call("review","undo",j({"batch_id":x["batch_id"],"expected_revision":x["global_revision"],"confirm":True}))
  links=f.expect["relations"];first=links[0];second=links[1]
  for edge in links:
   p=choices(edge["source"]);assert p["ownership_inferred"] is False and len(p["choices"])==1
   assert p["choices"][0]["asset_id"]==ids[edge["target"]][0]
  # Wrong parent; independent copy already registered; absent target.
  assert reject(lambda:preview(args(first["source"],second["target"])))
  assert reject(lambda:choices(first["source"]+".exe"))
  standalone=next(x["path"] for x in f.expect["main"] if x["kind"]=="cli_tool")
  assert reject(lambda:choices(standalone+"/ffmpeg.exe"))
  # Existing explicit independent lock must win; reversible manual correction only.
  targets=n.call("review","pin-targets",j({"scan_id":sid,"query":"ffmpeg","page":0,"include_local_labels":True}))
  target=next(v for v in targets["items"] if v["relative_path"]==first["source"])
  pin={"scan_id":sid,"candidate_id":target.get("id",target.get("candidate_id")),"kind":"cli_tool","independent":True,"expected_revision":targets["expected_revision"]}
  pp=n.call("review","pin-preview",j(pin))
  pa=n.call("review","pin-apply",j(pin|{"confirm":True,"digest":pp["digest"]}))
  assert reject(lambda:choices(first["source"])) and n.query("select count(*) from user_overrides")==[(1,)]
  undo(pa);assert n.query("select count(*) from user_overrides")==[(0,)]
  # Physical hard-link alias makes ownership potentially shared: refuse.
  alias=root/"external-alias.bin";os.link(root/first["source"],alias)
  assert reject(lambda:choices(first["source"]));alias.unlink()
  x=args(first["source"],first["target"]);pre=preview(x)
  assert reject(lambda:apply(x,pre,False)) and reject(lambda:apply(x,pre|{"digest":"0"*64}))
  assert n.query("select count(*) from asset_relations")==[(0,)]
  a=apply(x,pre);assert reject(lambda:apply(x,pre))
  # Formal undo recreates no duplicate and does not touch bytes.
  undo(a);assert n.query("select count(*) from assets")==[(3,)] and n.query("select count(*) from asset_relations")==[(0,)]
  a=apply(x,preview(x))
  assert reject(lambda:preview(args(first["source"],second["target"]))) and reject(lambda:choices(first["source"]))
  y=args(second["source"],second["target"]);z=apply(y,preview(y))
  assert reject(lambda:undo(a))
  # 5 physical asset records, exactly 3 visible main items; same filename retained.
  assert n.query("select count(*) from assets")==[(5,)] and n.query("select count(*) from asset_relations")==[(2,)] and n.call("search")["total_assets"]==3
  exact=n.query("SELECT p.id,c.id,pd.root_path,cd.root_path,cd.root_dir_file_id,e.target_file_id,e.requires_review,r.evidence_json FROM asset_relations r JOIN assets p ON p.id=r.source_asset_id JOIN assets c ON c.id=r.target_asset_id JOIN deployments pd ON pd.asset_id=p.id JOIN deployments cd ON cd.asset_id=c.id JOIN entrypoints e ON e.deployment_id=cd.id WHERE r.relation_type='bundled_component' ORDER BY cd.root_path")
  assert len(exact)==2
  for row in exact:
   e=json.loads(row[7]); assert row[4]==row[5] and row[6]==1 and e["basis"]=="explicit_user_selection" and not e["runtime_verified"]
   if os.name!="nt":assert row[4]==format(Path(row[3]).stat().st_ino,"x")
   expected=next(v for v in links if v["source"]==Path(row[3]).relative_to(root).as_posix());assert row[0]==ids[expected["target"]][0]
   assert n.call("asset","show",row[0])["component_relations"][0]["child_asset_id"]==row[1]
   assert n.call("asset","show",row[1])["component_relations"][0]["parent_asset_id"]==row[0]
  search=n.call("search","ffmpeg");assert search["total_assets"]==3 and search["total_child_matches"]==2,search
  # Explicit detach keeps child record and raises main count; undo restores.
  d={"action":"unassign_parent","relation_id":z["relation_id"]}
  removed=apply(d,preview(d));assert n.query("select count(*) from assets")==[(5,)] and n.call("search")["total_assets"]==4
  undo(removed);assert n.call("search")["total_assets"]==3
  # A deliberate re-assignment of an explicitly detached same physical file
  # reuses the old asset rather than creating duplicate records.
  removed=apply(d,preview(d));z2=apply(y,preview(y));assert z2["child_asset_id"]==z["child_asset_id"] and n.query("select count(*) from assets")==[(5,)]
  assert n.call("search")["total_assets"]==3
  # Same physical identity rescan retains exact recorded relation evidence.
  scan2,rows2,cov2,panel2=n.cycle(rid);sid=scan2["session_id"]
  assert n.query("select count(*) from asset_relations")==[(2,)] and n.call("search")["total_assets"]==3
  assert reject(lambda:choices(first["source"]))
  # Existing old physical object remains assigned; replacement is not inherited.
  file=root/first["source"];before=file.read_bytes();old=file.with_name("old-inert-ffmpeg.bin");file.rename(old);file.write_bytes(before)
  scan3,rows3,cov3,panel3=n.cycle(rid);sid=scan3["session_id"];assert reject(lambda:choices(first["source"]))
  assert n.query("select count(*) from asset_relations")==[(2,)]
  assert n.call("search")["total_assets"]==3 and n.query("pragma foreign_key_check")==[]
  assert file.read_bytes()==before and old.read_bytes()==before
  out.append({"layout":layout,"frozen_original":True,"automatic_r02_not_claimed":True,"two_explicit_relations":True,"five_records_three_mains":True,"independent_same_name_preserved":True,"physical_id_and_locked_entry":True,"wrong_parent_duplicate_unconfirmed_forged_rejected":True,"attachment_and_detach_undo":True,"existing_lock_and_hardlink_refused":True,"detach_and_explicit_reattach_same_child":True,"rescan_and_same_bytes_replacement_not_inherited":True,"no_execution":True})
with tempfile.TemporaryDirectory(prefix="pd-r02-shallow-") as t:
 base=Path(t);root,f=b.exact_case(None,generate,base,"en",2,"fresh");n=audit.Native(exe,base/"db")
 rid=n.call("root","add",str(root),"--depth","1")["root_id"];scan,_,_,_=n.cycle(rid);sid=scan["session_id"]
 rel=f.expect["relations"][0]["source"];assert reject(lambda:n.call("asset","component-choices",j({"scan_id":sid,"relative_path":rel})))
 assert n.query("select count(*) from assets")==[(0,)] and n.query("select count(*) from asset_relations")==[(0,)]
print(j({"passed":len(out),"cases":out,"shallow_scope_rejected":True}))

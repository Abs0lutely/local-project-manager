"""Explicit limited merge of already registered physical locations. Real CLI/SQLite."""
import json,sys,hashlib,tempfile,sqlite3,os
from pathlib import Path
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def setup(base,layout,app=False):
 root=base/"fixture";root.mkdir();names=["旧 版本","现用版本"] if layout=="zh" else ["Older edition","Current edition"]
 if app:
  for name in names:
   p=root/name;p.mkdir();(p/"Main.exe").write_bytes(b"MZ inert synthetic never execute")
   (p/"README.md").write_text("官方便携版，由发布方直接分发；解压后运行 Main.exe。" if layout=="zh" else "Official portable edition distributed directly by the publisher; unzip and run Main.exe.",encoding="utf8")
 else:
  names=[name+".bat" for name in names]
  for name in names:(root/name).write_text("REM inert fixture; never execute")
 n,rid,sid,_=start(base,root)
 if app:
  for name in names:
   q=n.query("select id from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(sid,name))
   assert len(q)==1
   selection={"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True},"expected_revision":n.call("health")["global_revision"],"include_ids":[q[0][0]],"manual_across_filter":True}
   a={"selection":selection,"action":"accept"};pre=n.call("review","preview",j(a))
   res=n.call("review","apply",j(a|{"digest":pre["digest"],"confirm":True}));assert len(res["succeeded"])==1,res
 else:
  for name in names:
   p=str(root/name);a=dict(display_name=name,kind="cli_tool",delivery_form="single_file",root_path=p,entrypoint=p)
   pr=n.call("asset","manual-preview",j(a));res=n.call("asset","create-manual",j(a|dict(digest=pr["digest"],expected_revision=pr["expected_revision"],confirm=True)));assert res["asset_id"]
 rows=n.query("select id,display_name,kind from assets");ids=[next(r[0] for r in rows if r[1]==name) for name in names]
 return n,root,rid,sid,*ids
def args(n,a,b,preferred=None):return dict(action="merge_assets",source_asset_id=a,target_asset_id=b,preferred_deployment_id=preferred,expected_revision=n.call("health")["global_revision"])
def preview(n,a):return n.call("asset","relation-preview",j(a))
def confirm(n,a,p,yes=True):return n.call("asset","adjust-relation",j(a|dict(confirm_token=p["confirm_token"],confirm=yes)))
def undo(n,r,rev=None):return n.call("review","undo",j(dict(batch_id=r["batch_id"],expected_revision=r["global_revision"] if rev is None else rev,confirm=True)))
def edit(n,aid,patch):rev=n.query("select revision from assets where id=?",(aid,))[0][0];return n.call("asset","edit",aid,str(rev),j(patch))
def mutate(n,sql,params):
 with sqlite3.connect(n.d/"catalog.sqlite3") as c:c.execute(sql,params)
def snapshot(n):
 return n.query("select id,asset_id,canonical_path,root_dir_file_id,source_origin_json,is_preferred from deployments order by id"), n.query("select id,deployment_id,program_path,target_file_id,requires_review,role from entrypoints order by id"), n.query("select id,target_asset_id,review_state,proposed_asset_json,evidence_json from discovery_candidates order by id")
for layout in ("en","zh"):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,rid,sid,a,b=setup(base,layout)
 before=snapshot(n);files={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir()}
 edit(n,a,{"quick_note":"source note","tags":["shared","old"],"is_favorite":True})
 edit(n,b,{"tags":["shared","current"],"primary_purpose":"target purpose","is_pinned":True})
 selected=n.query("select id from deployments where asset_id=?",(b,))[0][0]
 req=args(n,a,b,selected);c=n.call("asset","merge-choices",j({"source_asset_id":a}));assert c["supported"] and c["items"][0]["id"]==b
 assert reject(lambda:preview(n,req|{"target_asset_id":a})) and reject(lambda:preview(n,req|{"preferred_deployment_id":"nonexistent"}))
 # Conflicting nonempty notes: refuse with no change.
 edit(n,b,{"quick_note":"other note"});assert reject(lambda:preview(n,args(n,a,b,selected)));assert snapshot(n)==before
 edit(n,b,{"quick_note":""});req=args(n,a,b,selected)
 p=preview(n,req);assert p["expires_in_seconds"]==900 and len(bytes.fromhex(p["confirm_token"]))==32;assert counts(n)==[2,2,2,0,0,0] and p["metadata_preserved"] and (set(p["final_tags"])=={"shared","old","current"})
 assert reject(lambda:confirm(n,req,p,False)) and reject(lambda:confirm(n,req|{"preferred_deployment_id":None},p))
 expiry=hashlib.sha256(p["confirm_token"].encode()).hexdigest()
 assert n.query("select operation_type,actor_kind,preview_revision,consumed_at,expires_at=datetime(created_at,'+900 seconds') from confirm_tokens where token_hash=?",(expiry,))==[("merge_assets","cli",req["expected_revision"],None,1)]
 mutate(n,"update confirm_tokens set operation_type='cleanup' where token_hash=?",(expiry,));assert reject(lambda:confirm(n,req,p))
 mutate(n,"update confirm_tokens set operation_type='merge_assets',actor_kind='gui' where token_hash=?",(expiry,))
 # Issuer actor is audit only under REQ-API-05; expired token still cannot be used.
 mutate(n,"update confirm_tokens set created_at=datetime('now','-901 seconds'),expires_at=datetime('now','-1 second') where token_hash=?",(expiry,));assert reject(lambda:confirm(n,req,p));assert snapshot(n)==before
 p=preview(n,req);r=confirm(n,req,p)
 assert n.query("select consumed_at is not null from confirm_tokens where token_hash=?",(hashlib.sha256(p["confirm_token"].encode()).hexdigest(),))==[(1,)]
 assert counts(n)==[1,2,2,0,0,0] and n.call("search")["total_assets"]==1 and n.call("asset","show",b)["location_count"]==2
 assert n.query("select quick_note,tags_json,is_favorite,is_pinned,primary_purpose from assets")==[("source note",'["shared","current","old"]',1,1,"target purpose")]
 current=snapshot(n);assert current[1]==before[1];assert all(x[1]==b for x in current[0]);assert [(x[0],*x[2:5]) for x in current[0]]==[(x[0],*x[2:5]) for x in before[0]];assert next(x for x in current[0] if x[0]==selected)[5]==1
 assert reject(lambda:confirm(n,req,p))
 u=undo(n,r);assert snapshot(n)==before and counts(n)==[2,2,2,0,0,0]
 assert n.query("select quick_note from assets where id=?",(a,))==[("source note",)] and n.query("select quick_note from assets where id=?",(b,))==[("",)]
 req=args(n,a,b,selected);r=confirm(n,req,preview(n,req));edit(n,b,{"quick_note":"new user edit after merge"})
 assert reject(lambda:undo(n,r,n.call("health")["global_revision"]));assert n.query("select quick_note from assets")==[("new user edit after merge",)]
 assert {p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir()}==files
 print(j({"layout":layout,"actual_cli_sqlite":True,"2_assets_to_1_preserved_2_locations_2_entries":True,"tags_note_purpose_flags_preserved":True,"explicit_preferred":True,"expired_and_changed_selection_and_no_confirm_rejected":True,"undo_restored_original_assets_deployments_entries":True,"new_note_old_undo_refused":True,"files_unchanged":True}),flush=True)
# Accepted discovery records are not deleted; their exact asset references
# are moved and restored. No pinned rules or formal history are erased.
base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,rid,sid,a,b=setup(base,"en",app=True)
before=snapshot(n);hashes={str(f.relative_to(root)):hashlib.sha256(f.read_bytes()).hexdigest() for f in root.rglob("*") if f.is_file()};req=args(n,a,b);p=preview(n,req);r=confirm(n,req,p);actual=snapshot(n)
assert len([q for q in actual[2] if q[1]==b and q[2]=="accepted"])==2
assert [q[0] for q in actual[2]]==[q[0] for q in before[2]] and actual[1]==before[1]
undo(n,r);assert snapshot(n)==before and {str(f.relative_to(root)):hashlib.sha256(f.read_bytes()).hexdigest() for f in root.rglob("*") if f.is_file()}==hashes;print(j({"actual_discovered_apps":True,"accepted_candidate_history_retargeted_and_restored":True}),flush=True)
# Prohibit relation ambiguity, existing lock, replacement identity, and reuse.
for mode in ("relation","knowledge","workflow","saved_view","old_group","different_kind","old_pin","replaced_file","stale_metadata"):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,rid,sid,a,b=setup(base,"en");req=args(n,a,b)
 if mode=="relation":
  mutate(n,"insert into asset_relations(id,source_asset_id,target_asset_id,relation_type,created_by,created_at) VALUES('test',?,?,'bundled_component','user',datetime('now'))",(a,b));assert reject(lambda:preview(n,req))
 elif mode=="knowledge":
  mutate(n,"insert into kb_documents(id,asset_id,doc_type,title,content_md,created_at,updated_at) VALUES('test-doc',?,'quick_note','private fixture','note',datetime('now'),datetime('now'))",(a,));assert reject(lambda:preview(n,req))
 elif mode=="workflow":
  mutate(n,"insert into kb_workflows values('wf','test','goal',?,datetime('now'))",(j([{"asset_id":a}]),));assert reject(lambda:preview(n,req))
 elif mode=="saved_view":
  mutate(n,"insert into saved_views values('sv','test',?,'{}',datetime('now'))",(j({"asset_id":a}),));assert reject(lambda:preview(n,req))
 elif mode=="old_group":
  mutate(n,"update deployments set source_origin_json=? where asset_id=?",(j({"source":"manual_pe_versions_v118","explicit_user_confirmed_group":True}),a));assert reject(lambda:preview(n,req))
 elif mode=="different_kind":
  mutate(n,"update assets set kind='app' where id=?",(a,));assert reject(lambda:preview(n,req))
 elif mode=="stale_metadata":
  p=preview(n,req);edit(n,b,{"quick_note":"new note before confirmation"});assert reject(lambda:confirm(n,req,p));assert n.query("select quick_note from assets where id=?",(b,))==[("new note before confirmation",)]
 elif mode=="old_pin":
  f=n.query("select canonical_path from deployments where asset_id=?",(a,))[0][0]
  d=n.call("review","pin-targets",j({"scan_id":sid,"query":Path(f).name,"page":0,"include_local_labels":True}))
  pp=dict(scan_id=sid,candidate_id=d["items"][0]["candidate_id"],kind="cli_tool",independent=True,expected_revision=n.call("health")["global_revision"])
  x=n.call("review","pin-preview",j(pp));n.call("review","pin-apply",j(pp|dict(digest=x["digest"],confirm=True)));assert reject(lambda:preview(n,args(n,a,b)))
 else:
  p=preview(n,req);f=Path(n.query("select canonical_path from deployments where asset_id=?",(a,))[0][0]);content=f.read_bytes();f.rename(f.with_suffix(".saved"));f.write_bytes(content);assert reject(lambda:confirm(n,req,p))
 assert counts(n)[0]==2
 print(j({"case":mode,"blocked":True,"main_rows":2}),flush=True)
from concurrent.futures import ThreadPoolExecutor
base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,rid,sid,a,b=setup(base,"en");req=args(n,a,b);p=preview(n,req)
def once(x):
 try:return confirm(n,req,p)
 except ValueError:return None
with ThreadPoolExecutor(max_workers=2) as pool:success=[r for r in pool.map(once,range(2)) if r]
assert len(success)==1 and counts(n)==[1,2,2,0,0,0]
undo(n,success[0]);assert counts(n)==[2,2,2,0,0,0]
print(j({"same_token_concurrent_successes":1,"undo_restored":True}),flush=True)

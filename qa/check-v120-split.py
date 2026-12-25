"""Actual CLI+SQLite, synthetic inert directories, no candidate execution."""
from pathlib import Path
import sys,tempfile,sqlite3,hashlib,json,shutil
h=Path(__file__).with_name("check-v119-registered-merge.py")
exec(compile(h.read_text().split('for layout in ("en","zh"):',1)[0],str(h),"exec"))
def group(layout,apps=False):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,rid,sid,a,b=setup(base,layout,app=apps)
 d=n.query("select id from deployments where asset_id=?",(a,))[0][0]
 g=args(n,a,b,d);receipt=confirm(n,g,preview(n,g))
 assert counts(n)==[1,2,2,0,0,0]
 return n,root,rid,sid,b,d
def request(n,source,dep,remaining=None):
 return dict(action="split_deployment",source_asset_id=source,deployment_id=dep,new_name="Independent 软件",remaining_preferred_deployment_id=remaining,metadata_policy="keep_on_source",expected_revision=n.call("health")["global_revision"])
def filehash(root):return {str(f.relative_to(root)):hashlib.sha256(f.read_bytes()).hexdigest() for f in root.rglob("*") if f.is_file()}
def notes(n,aid):return n.query("select quick_note,tags_json,primary_purpose,is_favorite,is_pinned from assets where id=?",(aid,))[0]
for layout in ("en","zh"):
 for apps in (False,True):
  n,root,rid,sid,source,dep=group(layout,apps)
  edit(n,source,{"quick_note":"keep original","tags":["user tag"],"primary_purpose":"original purpose","is_favorite":True,"is_pinned":True})
  remain=n.query("select id from deployments where asset_id=? and id<>?",(source,dep))[0][0]
  req=request(n,source,dep,remain);before=snapshot(n);files=filehash(root);own=notes(n,source)
  ch=n.call("asset","split-choices",j({"source_asset_id":source}));assert ch["supported"] and len(ch["locations"])==2 and ch["source_metadata"]["quick_note"]=="keep original"
  assert reject(lambda:preview(n,req|{"remaining_preferred_deployment_id":dep}))
  assert reject(lambda:preview(n,req|{"metadata_policy":"copy_all"}))
  assert reject(lambda:preview(n,req|{"new_name":ch["source_name"]}))
  p=preview(n,req);assert p["expires_in_seconds"]==900 and p["new_asset_metadata_empty"] and p["metadata"]["note"]=="keep original"
  assert p["candidate_history_count"]==int(apps)
  assert reject(lambda:confirm(n,req,p,False)) and reject(lambda:confirm(n,req|{"new_name":"another"},p)) and snapshot(n)==before
  assert len(bytes.fromhex(p["confirm_token"]))==32
  tokenhash=hashlib.sha256(p["confirm_token"].encode()).hexdigest()
  assert n.query("select operation_type,consumed_at,expires_at=datetime(created_at,'+900 seconds') from confirm_tokens where token_hash=?",(tokenhash,))==[("split_deployment",None,1)]
  mutate(n,"update confirm_tokens set operation_type='merge_assets' where token_hash=?",(tokenhash,));assert reject(lambda:confirm(n,req,p))
  mutate(n,"update confirm_tokens set operation_type='split_deployment',created_at=datetime('now','-901 seconds'),expires_at=datetime('now','-1 second') where token_hash=?",(tokenhash,));assert reject(lambda:confirm(n,req,p));assert snapshot(n)==before
  p=preview(n,req);r=confirm(n,req,p);new=r["new_asset_id"];current=snapshot(n)
  assert counts(n)==[2,2,2,0,0,0] and current[1]==before[1] and notes(n,source)==own and notes(n,new)==("",'[]',"",0,0)
  assert n.query("select asset_id,is_preferred from deployments where id=?",(dep,))==[(new,1)]
  assert n.query("select asset_id,is_preferred from deployments where id=?",(remain,))==[(source,1)]
  assert [x[0] for x in current[2]]==[x[0] for x in before[2]]
  if apps:assert sum(x[1]==new for x in current[2] if x[2]=="accepted")==1
  assert filehash(root)==files and not r["disk_mutation"] and not r["personal_rule_created"]
  assert reject(lambda:confirm(n,req,p)) and reject(lambda:preview(n,request(n,new,dep)))
  undo(n,r);assert snapshot(n)==before and notes(n,source)==own and counts(n)==[1,2,2,0,0,0]
  req=request(n,source,dep,None);r=confirm(n,req,preview(n,req));edit(n,r["new_asset_id"],{"quick_note":"new independent note"})
  assert reject(lambda:undo(n,r,n.call("health")["global_revision"])) and notes(n,r["new_asset_id"])[0]=="new independent note" and filehash(root)==files
  print(j({"layout":layout,"discovery_apps":apps,"split_two_main_one_location_each":True,"explicit_both_preferred":True,"all_old_metadata_stays_original":True,"accepted_history_retarget_count":int(apps),"undo_exact":True,"new_note_refuses_old_undo":True,"files_unchanged":True}),flush=True)
for mode in ("old_group","relation","workflow","pin","candidate_wrong_identity","candidate_wrong_root","disk_replaced","db_copy","stale_revision"):
 apps=mode.startswith("candidate")
 n,root,rid,sid,source,dep=group("en",apps);req=request(n,source,dep)
 if mode=="old_group":
  mutate(n,"update deployments set source_origin_json=? where id=?",(j({"source":"manual_pe_versions_v118"}),dep))
 elif mode=="relation":
  # Explicit unrelated asset relation references original source.
  mutate(n,"insert into assets(id,slug,display_name,kind,created_at,updated_at) values('fixture-other','fixture-other','Other','cli_tool',datetime('now'),datetime('now'))",())
  mutate(n,"insert into asset_relations(id,source_asset_id,target_asset_id,relation_type,created_by,created_at) values('fixture-link',?,'fixture-other','bundled_component','user',datetime('now'))",(source,))
 elif mode=="workflow":
  mutate(n,"insert into kb_workflows values('wf','title','goal',?,datetime('now'))",(j([{"deployment_id":dep}]),))
 elif mode=="pin":
  path=n.query("select canonical_path from deployments where id=?",(dep,))[0][0];d=n.call("review","pin-targets",j({"scan_id":sid,"query":Path(path).name,"page":0,"include_local_labels":True}))
  pp=dict(scan_id=sid,candidate_id=d["items"][0]["candidate_id"],kind="cli_tool",independent=True,expected_revision=n.call("health")["global_revision"])
  x=n.call("review","pin-preview",j(pp));n.call("review","pin-apply",j(pp|dict(digest=x["digest"],confirm=True)));req=request(n,source,dep)
 elif apps:
  cid=n.query("select id from discovery_candidates where target_asset_id=? limit 1",(source,))[0][0]
  mutate(n, "update discovery_candidates set proposed_asset_json=json_set(proposed_asset_json,?,?) where id=?",(("$.identity.file_id" if mode.endswith("identity") else "$.root_id"),"wrong",cid))
 else:
  p=preview(n,req)
  if mode=="disk_replaced":
   f=Path(n.query("select canonical_path from deployments where id=?",(dep,))[0][0]);b=f.read_bytes();f.rename(f.with_suffix(".old"));f.write_bytes(b)
  elif mode=="stale_revision":edit(n,source,{"quick_note":"new"})
  else:
   # Copy full committed catalog incl valid token into a distinct physical file. Keep original real fixture paths unchanged.
   original=n.d;copied=original.parent/"copied";copied.mkdir()
   with sqlite3.connect(original/"catalog.sqlite3") as s,sqlite3.connect(copied/"catalog.sqlite3") as t:s.backup(t)
   n.d=copied;assert reject(lambda:confirm(n,req,p));n.d=original
   assert counts(n)==[1,2,2,0,0,0]
   print(j({"case":mode,"physical_catalog_token_not_transferable":True}),flush=True)
   continue
  assert reject(lambda:confirm(n,req,p))
  print(j({"case":mode,"blocked":True}),flush=True);continue
 assert reject(lambda:preview(n,req));print(j({"case":mode,"blocked":True}),flush=True)
from concurrent.futures import ThreadPoolExecutor
n,root,rid,sid,source,dep=group("en");req=request(n,source,dep);p=preview(n,req)
def once(x):
 try:return confirm(n,req,p)
 except ValueError:return None
with ThreadPoolExecutor(max_workers=2) as pool:good=[r for r in pool.map(once,range(2)) if r]
assert len(good)==1 and counts(n)==[2,2,2,0,0,0];undo(n,good[0]);assert counts(n)==[1,2,2,0,0,0]
print(j({"same_split_token_concurrent_successes":1,"undo_restored":True}),flush=True)
# Two independent software items may each have one preferred location.
# The database uniqueness rule must not depend on deployment ID sort order.
n,root,rid,sid,a,b=setup(Path(tempfile.mkdtemp(dir=sys.argv[3])),"en")
d=n.query("select id from deployments where asset_id=?",(a,))[0][0]
mutate(n,"update deployments set is_preferred=1 where asset_id in (?,?)",(a,b));before=snapshot(n)
q=args(n,a,b,d);r=confirm(n,q,preview(n,q));assert counts(n)==[1,2,2,0,0,0] and n.query("select id from deployments where is_preferred=1")==[(d,)]
undo(n,r);assert snapshot(n)==before
print(j({"both_independent_preferred_locations_merge_and_undo":True}),flush=True)

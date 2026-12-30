"""Real CLI/production GUI RPC dispatch with a disposable 25 catalog (no file execution).
Run: python qa/check-remove-catalog.py CANDIDATE_CLI EXACT24_CLI GUI_BRIDGE OUTPUT
The synthetic sqlite rows exercise relationships for which user-facing create APIs
aren't available. Actual scans, registrations, edits, remove/undo use production.
"""
import argparse,hashlib,json,os,sqlite3,subprocess
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
for name in ("cli","old_cli","bridge","output"):
 p.add_argument(name,type=Path)
a=p.parse_args()
cli=a.cli.resolve(strict=True);old=a.old_cli.resolve(strict=True);bridge=a.bridge.resolve(strict=True)
out=a.output.resolve();out.mkdir(exist_ok=False)
trace=[]
def j(o):return json.dumps(o,ensure_ascii=True)
def call(db,*args,code=None,binary=cli):
 words=[j(x) if isinstance(x,dict) else str(x) for x in args]
 r=subprocess.run([str(binary),"--json","--data-dir",str(db),*words],capture_output=True,text=True,encoding="utf8",timeout=90)
 v=json.loads(r.stdout)
 trace.append(dict(binary=binary.name,db=db.name,args=words,result=v,returncode=r.returncode,stderr=r.stderr))
 if code:
  assert r.returncode and v["error"]["code"]==code,(words,v,r.returncode)
  if code in ("ERR_CONFIRM_REQUIRED","ERR_STALE_REVISION"):assert r.returncode=={"ERR_CONFIRM_REQUIRED":5,"ERR_STALE_REVISION":4}[code]
  return v
 assert r.returncode==0 and v["ok"],(words,v,r.returncode)
 return v["data"]
def gui(db,method,params,code=None):
 req=dict(jsonrpc="2.0",id=len(trace)+1,method=method,params=params)
 r=subprocess.run([str(bridge),str(db)],input=j(req),capture_output=True,text=True,encoding="utf8",timeout=90)
 assert r.returncode==0,r.stderr
 v=json.loads(r.stdout)
 trace.append(dict(binary=bridge.name,db=db.name,request=req,result=v,returncode=r.returncode,stderr=r.stderr))
 if code:assert v["error"]["data"]["internal_code"]==code,v;return v
 assert "result" in v,v
 return v["result"]
def dbconn(db):
 c=sqlite3.connect(db/"catalog.sqlite3");c.execute("PRAGMA foreign_keys=ON");return c
def mutate(db,sql,args=()):
 with dbconn(db) as c:c.execute(sql,args)
def select(db,sql,args=()):
 with dbconn(db) as c:
  c.row_factory=sqlite3.Row
  return [dict(r) for r in c.execute(sql,args)]
def health(db):return call(db,"health")
def revision(db):return health(db)["global_revision"]
def count(db):return call(db,"search")["total_assets"]
def all_rows(db):
 with dbconn(db) as c:
  c.row_factory=sqlite3.Row
  tables=["assets","deployments","entrypoints","entry_runtime_intent","deployment_files","deployment_size_observations","deployment_size_members","discovery_candidates","kb_documents","kb_revisions","kb_doc_attachments","kb_attachments","user_overrides","asset_relations","recognition_rule_packs"]
  return {t:[dict(r) for r in c.execute(f"SELECT * FROM {t} ORDER BY rowid")] for t in tables}
def canonical(v):return {t:sorted(rows,key=j) for t,rows in v.items()}
def file_receipt():
 return {str(f.relative_to(tree)):dict(sha256=hashlib.sha256(f.read_bytes()).hexdigest(),dev=f.stat().st_dev,ino=f.stat().st_ino,size=f.stat().st_size,mtime_ns=f.stat().st_mtime_ns) for f in tree.rglob("*") if f.is_file()}
def check(db):
 with dbconn(db) as c:assert c.execute("PRAGMA quick_check").fetchone()==("ok",);assert not c.execute("PRAGMA foreign_key_check").fetchall()
def token_key(t):return hashlib.sha256(t.encode()).hexdigest()
def tok_state(db,t,table="remove_catalog_tokens"):
 return select(db,f"SELECT * FROM {table} WHERE token_hash=?",(token_key(t),))
def preview(db,asset,**extra):
 return call(db,"asset","remove-preview",dict(asset_ids=[asset],**extra))
def apply(db,receipt,**extra):
 return call(db,"asset","remove-apply",dict(asset_ids=[receipt["asset_id"]],expected_revision=receipt["expected_revision"],confirm_token=receipt["confirm_token"],confirm=True)|extra)
def undo(db,receipt,code=None):
 return call(db,"review","undo",dict(batch_id=receipt["batch_id"],expected_revision=receipt["global_revision"],confirm=True),code=code)
def scan(db,binary=cli):
 return call(db,"discovery","scan",rid,"--confirm",binary=binary)
def accept(db,binary,sid,paths):
 found=select(db,"SELECT id,json_extract(proposed_asset_json,'$.path') AS path FROM discovery_candidates WHERE scan_id=?",(sid,))
 chosen=[r["id"] for r in found if r["path"] in paths]
 assert len(chosen)==len(paths),found
 request=dict(action="accept",selection=dict(root_id=rid,session_id=sid,expected_revision=call(db,"health",binary=binary)["global_revision"],filter={"include_local_labels":True},include_ids=chosen,manual_across_filter=True))
 pre=call(db,"review","preview",request,binary=binary)
 result=call(db,"review","apply",request|dict(digest=pre["digest"],confirm=True),binary=binary)
 assert len(result["succeeded"])==len(paths),result
 return result
tree=out/"tree";tree.mkdir()
def inert_exe():
 if os.name!="nt":return b"MZ inert fixture, never executed"
 b=bytearray(512);b[:2]=b"MZ";b[60:64]=(64).to_bytes(4,"little");b[64:68]=b"PE\0\0"
 for o,v in [(68,0x8664),(70,1),(84,112),(86,0x22),(88,0x20b),(156,2)]:b[o:o+2]=v.to_bytes(2,"little")
 return bytes(b)
for name in ("PhotoKit","OtherTool"):
 d=tree/name;d.mkdir();(d/(name+".exe")).write_bytes(inert_exe())
 (d/"README.md").write_text(f"{name} 官方便携版，解压后运行 {name}.exe。",encoding="utf8")
physical=file_receipt()
db=out/"ledger";db.mkdir()
# Register both assets through exact parent's real native scan and review.
assert call(db,"init",binary=old)["schema_version"]==24
rid=call(db,"root","add",tree,"--depth",4,binary=old)["root_id"]
s=scan(db,old);assert s["coverage_complete"]
accepted=accept(db,old,s["session_id"],["PhotoKit","OtherTool"])
records=select(db,"SELECT a.id,a.display_name,d.id AS deployment,e.id AS entry,d.canonical_path,d.volume_id,d.root_dir_file_id,d.delivery_form,d.revision AS d_revision FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id ORDER BY a.display_name")
assert len(records)==2,records
x=next(r for r in records if Path(r["canonical_path"]).name=="PhotoKit")
y=next(r for r in records if r!=x);asset=x["id"];other=y["id"]
call(db,"asset","edit",asset,1,dict(quick_note="测试笔记，必须保留",tags=["学习","测试"],primary_purpose="本地试验",is_favorite=True),binary=old)
# Old tokens, including dedicated parent receipts, must survive additive upgrade.
mutate(db,"INSERT INTO confirm_tokens VALUES('old-token','merge_assets','cli',1,'old-digest',1,'{}',datetime('now','+900 seconds'),NULL,datetime('now'))")
mutate(db,"INSERT INTO assign_parent_tokens VALUES(?,'gui',1,?,?,1,datetime('now'),datetime('now','+900 seconds'),NULL)",["a"*64,"b"*64,"c"*64])
old_tokens=select(db,"SELECT * FROM confirm_tokens");old_parent_tokens=select(db,"SELECT * FROM assign_parent_tokens")
before_upgrade=canonical(all_rows(db));assert health(db)["migration_pending"] is True
call(db,"asset","remove","preview",asset,code="ERR_DB_INCOMPATIBLE")
call(db,"asset","remove","preview",asset,code="ERR_VALIDATION",binary=old)
migration=call(db,"upgrade","--confirm");assert health(db)["schema_version"]==25
assert canonical(all_rows(db))==before_upgrade
assert select(db,"SELECT * FROM confirm_tokens")==old_tokens and select(db,"SELECT * FROM assign_parent_tokens")==old_parent_tokens
call(db,"health",binary=old,code="ERR_DB_INCOMPATIBLE");check(db)
# Synthetic legitimate owned auxiliary rows and knowledge document. Content,
# revisions and attachment links must survive removal, and links restore.
mutate(db,"INSERT INTO kb_attachments VALUES('attach','hash-test','test.txt','external_ref','missing fixture path',0,'t')")
mutate(db,"UPDATE assets SET icon_attachment_id='attach' WHERE id=?",(asset,))
mutate(db,"INSERT INTO kb_documents(id,asset_id,deployment_id,entrypoint_id,doc_type,title,content_md,created_at,updated_at) VALUES('doc',?,?,?,'quick_note','fixture doc','保留原始资料','t','t')",(asset,x["deployment"],x["entry"]))
mutate(db,"INSERT INTO kb_revisions(id,doc_id,revision,content_md,change_note,created_at) VALUES('dr','doc',1,'旧内容','fixture','t')")
mutate(db,"INSERT INTO kb_doc_attachments(doc_id,attachment_id,display_order) VALUES('doc','attach',0)")
mutate(db,"INSERT INTO deployment_files(id,deployment_id,volume_id,file_index,relative_path,size_bytes,category) VALUES('file',?,'v','f','data.txt',2,'user_output')",(x["deployment"],))
mutate(db,"INSERT INTO deployment_size_observations VALUES(?,?,?,?,?,?,NULL,'t','complete',NULL,2,1,0,1)",(x["deployment"],x["canonical_path"],x["root_dir_file_id"],x["volume_id"],x["delivery_form"],x["d_revision"]))
mutate(db,"INSERT INTO deployment_size_members VALUES(?,'v','f',2,1,1)",(x["deployment"],))
mutate(db,"INSERT INTO entry_runtime_intent(entrypoint_id,review_json,reviewed_at) VALUES(?,'{}','t')",(x["entry"],))
complete=canonical(all_rows(db));stamp=revision(db);assert count(db)==2
# Fresh preview in actual desktop dispatch; cancel by not consuming. Preview
# changes only receipt metadata, not business rows or revision.
canceled=gui(db,"assets.remove_preview",dict(asset_ids=[asset],expected_revision=stamp))
assert canceled["knowledge_count"]==1 and canceled["entry_count"]==1 and canceled["candidate_count"]>=1
assert canceled["disk_mutation"] is False and canceled["personal_rule_created"] is False
assert canceled["expires_in_seconds"]==900 and len(bytes.fromhex(canceled["confirm_token"]))==32
assert tok_state(db,canceled["confirm_token"])[0]["actor_kind"]=="gui"
assert canonical(all_rows(db))==complete and revision(db)==stamp and count(db)==2
for ids in ([],[asset,other]):
 call(db,"asset","remove-preview",dict(asset_ids=ids),code="ERR_VALIDATION")
# GUI -> CLI across actor kinds. Expiry accurately checked, wrong target and
# forged digest don't consume; cloned catalog with same receipt rejects too.
t=canceled["confirm_token"]
call(db,"asset","remove","apply","a"*64,code="ERR_CONFIRM_REQUIRED")
call(db,"asset","remove","apply",canceled["digest"],code="ERR_CONFIRM_REQUIRED")
call(db,"asset","remove-apply",dict(asset_ids=[other],confirm_token=t,confirm=True),code="ERR_CONFIRM_REQUIRED")
call(db,"asset","remove-apply",dict(asset_ids=[asset],confirm_token=t,confirm=False),code="ERR_CONFIRM_REQUIRED")
call(db,"asset","remove-apply",dict(asset_ids=[asset],confirm_token=t,confirm=True,expected_revision=stamp+1),code="ERR_STALE_REVISION")
clone=out/"clone";clone.mkdir()
with dbconn(db) as source, sqlite3.connect(clone/"catalog.sqlite3") as dest:source.backup(dest)
assert tok_state(clone,t)==tok_state(db,t)
call(clone,"asset","remove","apply",t,code="ERR_CONFIRM_REQUIRED")
expired=preview(db,asset)
mutate(db,"UPDATE remove_catalog_tokens SET created_at=datetime('now','-901 seconds'),expires_at=datetime('now','-1 second') WHERE token_hash=?",(token_key(expired["confirm_token"]),))
call(db,"asset","remove","apply",expired["confirm_token"],code="ERR_CONFIRM_REQUIRED")
assert tok_state(db,t)[0]["consumed_at"] is None and canonical(all_rows(db))==complete
# Complex dependencies with real FK and explicit JSON. Each is independently
# installed in the disposable test DB, preview fails, then removed by QA.
cases=[
 ("relation","INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,created_by,created_at) VALUES('edge',?,?,'parent_child','user','t')",(other,asset),"DELETE FROM asset_relations WHERE id='edge'"),
 ("cross_knowledge","UPDATE kb_documents SET asset_id=? WHERE id='doc'",(other,),"UPDATE kb_documents SET asset_id="+repr(asset)+" WHERE id='doc'"),
 ("workflow","INSERT INTO kb_workflows VALUES('flow','name','goal',?,'t')",(j([{"asset_id":asset}]),),"DELETE FROM kb_workflows WHERE id='flow'"),
 ("saved_view","INSERT INTO saved_views VALUES('view','name',?,'{}','t')",(j({"entry_id":x["entry"]}),),"DELETE FROM saved_views WHERE id='view'"),
 ("scheduled","INSERT INTO scheduled_tasks(id,task_type,cron_or_interval,target_json,run_mode) VALUES('sched','scan','daily',?,'on_demand_remind')",(j({"asset_id":asset}),),"DELETE FROM scheduled_tasks WHERE id='sched'"),
 ("permission","INSERT INTO mcp_clients(id,client_name,token_hash,allowed_assets_json,created_at) VALUES('mcp','fixture','hash',?,'t')",(j([asset]),),"DELETE FROM mcp_clients WHERE id='mcp'"),
 ("runtime","INSERT INTO runtime_instances(id,entrypoint_id,pid,process_start_time,cmdline_fingerprint,status,started_at) VALUES('run',?,0,0,'inert','exited','t')",(x["entry"],),"DELETE FROM runtime_instances WHERE id='run'"),
]
for label,sql,args,cleanup in cases:
 mutate(db,sql,args)
 call(db,"asset","remove","preview",asset,code="ERR_DEPENDENCY_CONFLICT")
 mutate(db,cleanup)
 assert canonical(all_rows(db))==complete and revision(db)==stamp,label
# Changes after preview that don't have a valid global bump must still
# invalidate payload, not remove the edited data.
mutate(db,"UPDATE assets SET quick_note='not the same' WHERE id=?",(asset,))
call(db,"asset","remove","apply",t,code="ERR_STALE_REVISION")
assert tok_state(db,t)[0]["consumed_at"] is None
mutate(db,"UPDATE assets SET quick_note=? WHERE id=?",("测试笔记，必须保留",asset))
assert canonical(all_rows(db))==complete
# Force rollback AFTER consumption and deletion at actual batch INSERT.
mutate(db,"CREATE TRIGGER qa_batch_failure BEFORE INSERT ON review_batches BEGIN SELECT RAISE(ABORT,'qa controlled rollback'); END")
call(db,"asset","remove","apply",t,code="ERR_DB_INCOMPATIBLE")
assert canonical(all_rows(db))==complete and tok_state(db,t)[0]["consumed_at"] is None and revision(db)==stamp
mutate(db,"DROP TRIGGER qa_batch_failure")
removed=call(db,"asset","remove","apply",t)
assert count(db)==1 and removed["disk_mutation"] is False and tok_state(db,t)[0]["consumed_at"] is not None
assert select(db,"SELECT * FROM assets WHERE id=?",(asset,))==[]
assert select(db,"SELECT * FROM deployments WHERE id=?",(x["deployment"],))==[]
assert select(db,"SELECT * FROM entrypoints WHERE id=?",(x["entry"],))==[]
assert select(db,"SELECT * FROM discovery_candidates WHERE id IN(SELECT value FROM json_each(?))",(j([r["id"] for r in complete["discovery_candidates"] if r["target_asset_id"]==asset]),))[0]["review_state"]=="unreviewed"
doc=select(db,"SELECT * FROM kb_documents WHERE id='doc'")[0]
assert doc["asset_id"] is None and doc["deployment_id"] is None and doc["entrypoint_id"] is None and doc["content_md"]=="保留原始资料"
assert select(db,"SELECT * FROM kb_revisions")==complete["kb_revisions"]
assert select(db,"SELECT * FROM user_overrides")==complete["user_overrides"]
assert file_receipt()==physical;check(db)
call(db,"asset","remove","apply",t,code="ERR_CONFIRM_REQUIRED")
# Reopening the CLI process and GUI dispatch readback preserve one visible
# registered main; undo via GUI using persisted receipt, exact rows restored.
assert gui(db,"assets.search",{})["total_assets"]==1
recent=gui(db,"assets.remove_recent",{})["recent"];assert recent["batch_id"]==removed["batch_id"]
restored=gui(db,"review.undo_batch",dict(batch_id=recent["batch_id"],expected_revision=recent["global_revision"],confirm=True))
assert restored["restored_asset_id"]==asset and count(db)==2
assert canonical(all_rows(db))==complete and file_receipt()==physical
assert call(db,"asset","remove","recent")["recent"] is None
undo(db,removed,code="ERR_STALE_REVISION");check(db)
# CLI -> GUI also works; no check of missing/offline physical paths.
# Change the other item's note after removal; old undo must be refused.
pre=preview(db,asset);receipt=gui(db,"assets.remove_from_catalog",dict(asset_ids=[asset],expected_revision=pre["expected_revision"],confirm_token=pre["confirm_token"],confirm=True))
assert count(db)==1
other_before=call(db,"asset","show",other)
call(db,"asset","edit",other,other_before["revision"],dict(quick_note="new note after removal"))
undo(db,receipt,code="ERR_STALE_REVISION")
assert call(db,"asset","show",other)["quick_note"]=="new note after removal"
assert call(db,"asset","remove","recent")["recent"] is None
# New actual scan can find and user-confirm the same physical folder again.
# It is not silently re-registered, not hidden, not duplicated.
refreshed=scan(db);assert refreshed["coverage_complete"]
assert count(db)==1
found=select(db,"SELECT id,review_state,target_asset_id,json_extract(proposed_asset_json,'$.path') AS path FROM discovery_candidates WHERE scan_id=? AND json_extract(proposed_asset_json,'$.path')='PhotoKit'",(refreshed["session_id"],))
assert len(found)==1 and found[0]["review_state"]=="unreviewed" and found[0]["target_asset_id"] is None,found
again=accept(db,cli,refreshed["session_id"],["PhotoKit"])
new_id=again["succeeded"][0]["asset_id"];assert new_id!=asset and count(db)==2
assert select(db,"SELECT * FROM user_overrides")==complete["user_overrides"] and file_receipt()==physical;check(db)
# Now make target directory unavailable with an actual rename in the QA
# fixture only: removal must be purely logical; no destination traversal.
missing=tree/"PhotoKit";temporary=tree/"OfflinePhotoKit"
try:
 missing.rename(temporary)
 probe=preview(db,new_id);offline=apply(db,probe);assert count(db)==1
 assert not missing.exists() and temporary.is_dir()
 assert undo(db,offline)["restored_asset_id"]==new_id and count(db)==2
 assert temporary.is_dir() and not missing.exists()
finally:
 if temporary.exists():temporary.rename(missing)
assert file_receipt()==physical;check(db)
summary=dict(old_sha=hashlib.sha256(old.read_bytes()).hexdigest(),new_sha=hashlib.sha256(cli.read_bytes()).hexdigest(),bridge_sha=hashlib.sha256(bridge.read_bytes()).hexdigest(),migration=migration,records=records,original=complete,removed=removed,restored=restored,after_rediscovery=again,offline=offline,physical=physical,physical_after=file_receipt(),fixture_executions=0,final=canonical(all_rows(db)),renderer_native=False)
(out/"summary.json").write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding="utf8")
(out/"trace.json").write_text(json.dumps(trace,ensure_ascii=False,indent=2),encoding="utf8")
print("PASS exact 24->25, old receipts, physical checks, CLI and actual desktop bridge, cross actor, 7 complex relations, expiry/replay/foreign catalog, atomic rollback, 2->1->2, stale undo/new note, re-scan re-confirm, unavailable target restore")

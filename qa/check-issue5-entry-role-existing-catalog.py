"""Explicit review in isolated catalogs; no fixture execution.
Checks baseline/candidate role change, key drift, preserved manual decision,
no duplicate formal asset, and fresh registration only of a named known entry.
"""
import argparse,json,sqlite3,subprocess,hashlib
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
for n in ("base","candidate","output"):p.add_argument(n,type=Path)
a=p.parse_args();base=a.base.resolve(strict=True);new=a.candidate.resolve(strict=True);out=a.output.resolve()
out.mkdir(exist_ok=False);root=out/"tree";root.mkdir()
for name,entry in [("SortEarly","zeta.exe"),("Pinned","Pin.exe")]:
 d=root/name;d.mkdir();(d/entry).touch();(d/"aaa-launch.cmd").write_text(f"{entry} --portable",encoding="utf8")
 (d/"README.md").write_text(f"{entry[:-4]} 官方便携版，解压后运行 {entry}。",encoding="utf8")
def call(binary,db,*args):
 args=[json.dumps(x,ensure_ascii=True) if isinstance(x,dict) else str(x) for x in args]
 r=subprocess.run([str(binary),"--json","--data-dir",str(db),*args],capture_output=True,timeout=120)
 v=json.loads(r.stdout);assert r.returncode==0 and v["ok"],(args,v);return v["data"]
def catalog_rows(db,sid):
 with sqlite3.connect((db/"catalog.sqlite3").as_uri()+"?mode=ro",uri=True) as c:
  c.row_factory=sqlite3.Row
  rows=[dict(r) for r in c.execute("select id,candidate_key,change_type,review_state,target_asset_id,proposed_asset_json from discovery_candidates where scan_id=?",(sid,))]
 return {json.loads(r["proposed_asset_json"])["path"]:r|{"proposal":json.loads(r["proposed_asset_json"])} for r in rows}
def ledger(db):
 with sqlite3.connect((db/"catalog.sqlite3").as_uri()+"?mode=ro",uri=True) as c:
  assets=c.execute("select id,kind,quick_note from assets order by id").fetchall()
  deploy=c.execute("select id,asset_id,canonical_path,root_dir_file_id,delivery_form from deployments order by id").fetchall()
  entries=c.execute("select deployment_id,program_path,role,kind,target_file_id,requires_review,is_preferred from entrypoints order by program_path").fetchall()
 return {"assets":assets,"deployments":deploy,"entries":entries}
def scan(binary,db,rid):
 s=call(binary,db,"discovery","scan",rid,"--confirm");assert s["coverage_complete"]
 return s["session_id"],catalog_rows(db,s["session_id"])
def init(binary,db):
 db.mkdir();call(binary,db,"init");return call(binary,db,"root","add",root,"--depth",4)["root_id"]
def accept(binary,db,rid,sid,row):
 req=dict(action="accept",selection=dict(session_id=sid,root_id=rid,expected_revision=call(binary,db,"health")["global_revision"],filter={"include_local_labels":True},manual_across_filter=True,include_ids=[row["id"]]))
 pr=call(binary,db,"review","preview",req)
 if not pr["eligible_before_disk_check"]:return {"preview":pr,"apply":None}
 applied=call(binary,db,"review","apply",req|dict(digest=pr["digest"],confirm=True))
 return {"preview":pr,"apply":applied}
db=out/"upgrade-ledger";rid=init(base,db);sid,old=scan(base,db,rid)
assert all(e["role"]=="primary" for e in old["SortEarly"]["proposal"]["entries"])
decision=accept(base,db,rid,sid,old["SortEarly"]);assert decision["apply"]["succeeded"]
rev=call(base,db,"health")["global_revision"]
pin=dict(scan_id=sid,candidate_id=old["Pinned"]["id"],kind="app",independent=True,expected_revision=rev)
pre=call(base,db,"review","pin-preview",pin)
call(base,db,"review","pin-apply",pin|dict(digest=pre["digest"],confirm=True))
before=ledger(db);assert len(before["assets"])==1 and len(before["entries"])==2 and all(e[-2:]==(1,0) for e in before["entries"])
sid,newrows=scan(new,db,rid)
roles={Path(e["path"]).name:e["role"] for e in newrows["SortEarly"]["proposal"]["entries"]};assert roles=={"aaa-launch.cmd":"unknown","zeta.exe":"primary"}
assert newrows["SortEarly"]["candidate_key"]!=old["SortEarly"]["candidate_key"],"historical primary guess changed the key"
assert newrows["SortEarly"]["proposal"]["identity"]==old["SortEarly"]["proposal"]["identity"]
assert newrows["Pinned"]["proposal"]["manual_decision"]["independent"] and newrows["Pinned"]["proposal"]["manual_decision"]["state"]=="retained_same_identity"
assert ledger(db)==before,"a scan cannot rewrite registered/locked entries"
again=accept(new,db,rid,sid,newrows["SortEarly"])
after=ledger(db);assert after==before,"re-review of same path must not duplicate asset or rewrite existing entries"
# Fresh candidate registration is intentionally user confirmed. Unknown entries
# remain visible review candidates, not automatically registered as daily entries.
fresh=out/"new-ledger";rid2=init(new,fresh);sid2,rows=scan(new,fresh,rid2)
assert {Path(e["path"]).name:e["role"] for e in rows["SortEarly"]["proposal"]["entries"]}==roles
fresh_review=accept(new,fresh,rid2,sid2,rows["SortEarly"]);assert fresh_review["apply"]["succeeded"]
registered=ledger(fresh)
assert len(registered["assets"])==len(registered["deployments"])==len(registered["entries"])==1 and registered["entries"][0][-2:]==(1,0)
assert Path(registered["entries"][0][1]).name=="zeta.exe" and registered["entries"][0][2]=="primary"
result={"base_sha256":hashlib.sha256(base.read_bytes()).hexdigest(),"candidate_sha256":hashlib.sha256(new.read_bytes()).hexdigest(),
 "old_candidates":old,"rescan_candidates":newrows,"baseline_registered":decision,"existing_review":again,
 "before":before,"after":after,"fresh_review":fresh_review,"fresh_registered":registered,"native_windows":False,"fixture_executions":0}
(out/"receipt.json").write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding="utf-8")
print(json.dumps({"historical_key":old["SortEarly"]["candidate_key"],"corrected_key":newrows["SortEarly"]["candidate_key"],
 "change_type":newrows["SortEarly"]["change_type"],"prior_locked_entries":len(before["entries"]),"after_locked_entries":len(after["entries"]),
 "fresh_locked_entries":len(registered["entries"]),"re_review_succeeded":len((again["apply"] or {}).get("succeeded",[])),"manual_pin_retained":True,"fixture_executions":0}))

"""Production rules import, explicit activation, scanner, SQLite. No execution."""
import argparse,contextlib,hashlib,importlib.util,json,sqlite3,struct,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location("at05",Path(__file__).with_name("check-at-dis-05.py"));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
j=m.j
def pack(label,kind="package",delivery="repack",confidence=.92,marker="Marker.fixture"):
 p=m.manifest("fixture."+label);r=p["rules"][0];r.update(id="fixture.rule."+label,target_kind=kind,target_delivery=delivery,confidence=confidence,when={"file_exists_any":[marker]});p["name"]="Rule "+label;return j(p)
def import_pack(n,raw):
 p=m.request(n,"import-preview",{"yaml_content":raw})[0];assert p["ok"],p
 v=m.pack_apply(n,raw,p["data"])[0];assert v["ok"],v
 return v["data"]["id"]
def preview(n,id,enabled):
 return n.call("rules","activation-preview",j({"id":id,"enabled":enabled}))
def set_enabled(n,id,enabled,p=None,**kw):
 p=p or preview(n,id,enabled)
 return n.invoke("rules","set-enabled",j({"id":id,"enabled":enabled,"expected_revision":p["expected_revision"],"digest":p["digest"],"confirm":True,**kw}))
def toggle(n,id,enabled):
 v=set_enabled(n,id,enabled);assert v["ok"],v;return v["data"]
def fixture(exe,base,layout):
 n=m.d.Driver(exe,base);root=base/("scope" if layout=="en" else "中文 资料/深层 目录")
 folder=root/("Workshop" if layout=="en" else "合成 工坊");folder.mkdir(parents=True)
 (folder/"Marker.fixture").write_text("inert")
 inert=bytearray(128);inert[:2]=b"MZ";struct.pack_into("<I",inert,60,88);inert[88:92]=b"PE\0\0"
 (folder/"Launch.exe").write_bytes(inert+b"\nFICTIONAL STUB, NEVER EXECUTE\n")
 # Strong builtin project positive on same actual directory ensures pack
 # priority above builtin and physical manual lock can later be retained.
 (folder/"pyproject.toml").write_text('[project]\nname="fixture"\nversion="1.0.0"\n')
 marker=base/"UNEXPECTED_EXECUTION"
 (folder/"server.py").write_text("from pathlib import Path\nPath("+repr(str(marker))+").write_text('unexpected')\n")
 rid=n.call("root","add",root,"--depth","32")["root_id"]
 return n,root,folder,rid,marker
def find(n,sid,folder):
 rows=n.sql("SELECT id,tier,change_type,proposed_asset_json,evidence_json FROM discovery_candidates WHERE scan_id=?",(sid,))
 rr=[(id,t,ch,json.loads(p),json.loads(e)) for id,t,ch,p,e in rows if json.loads(p)["path"]==folder.name]
 assert len(rr)==1,(rows,folder)
 return rr[0]
def scan(n,rid,prepared=True):
 if not prepared:return n.call("discovery","scan",rid,"--confirm")["session_id"]
 job=n.call("discovery","prepare",rid,"--confirm","--expected-revision",n.rev())
 out=n.call("discovery","run",job["task_id"]);assert out["status"]=="completed",out
 return out["results"][0]["session_id"]
def pin(n,sid,id):
 p={"scan_id":sid,"candidate_id":id,"kind":"cli_tool","independent":True,"expected_revision":n.rev()}
 pv=n.call("review","pin-preview",j(p));n.call("review","pin-apply",j(dict(p,digest=pv["digest"],confirm=True)))
def check_conflict(n,sid,folder,rid):
 id,t,ch,p,e=find(n,sid,folder);assert t=="pending_review" and ch=="conflict" and p["rule_conflict"] is True,(t,ch,p,e)
 assert p["kind"]=="unknown" and p["entries"]==[],p
 evidence=[x for x in e if x["source"]=="pack"]
 assert {(x["pack_id"],x["kind"],x["delivery"],x["confidence"]) for x in evidence}=={("fixture.a","package","repack",.92),("fixture.b","project","self_deployed",.90)},e
 public=[x for x in n.page(rid,sid,size=100)["items"] if x["id"]==id][0]
 assert public["rule_conflict"] and public["change_type"]=="conflict" and len([x for x in public["candidate_evidence"] if x["source_kind"]=="pack"])==2,public
 assert not n.rows("assets") and not n.rows("entrypoints")
 return id,evidence,p
def run_case(exe,base,layout,reverse):
 n,root,folder,rid,marker=fixture(exe,base,layout)
 baseline=scan(n,rid,False);old=find(n,baseline,folder)
 assert old[3]["kind"]=="project",old
 old_rows=n.candidate_rows(baseline)
 raw={"a":pack("a"),"b":pack("b","project","self_deployed",.90)}
 ids={key:import_pack(n,raw[key]) for key in (["b","a"] if reverse else ["a","b"])}
 assert n.candidate_rows(baseline)==old_rows and len(n.rows("scan_sessions"))==1
 # valid preview has no writes, forged revision/digest denied.
 p=preview(n,ids["a"],True);snap=m.snapshot(n)
 for kw,code in [(dict(confirm=False),"ERR_CONFIRM_REQUIRED"),(dict(expected_revision=p["expected_revision"]+1),"ERR_STALE_REVISION"),(dict(digest="0"*64),"ERR_STALE_REVISION")]:
  assert set_enabled(n,ids["a"],True,p,**kw)["error"]["code"]==code and m.snapshot(n)==snap
 for key in (["b","a"] if reverse else ["a","b"]):toggle(n,ids[key],True)
 assert n.candidate_rows(baseline)==old_rows and len(n.rows("scan_sessions"))==1
 sid=scan(n,rid);id,evidence,p=check_conflict(n,sid,folder,rid)
 hashvalue=n.sql("select rule_engine_hash from scan_sessions where id=?",(sid,))[0][0]
 receipt=json.loads(n.sql("select summary_json from scan_sessions where id=?",(sid,))[0][0])["rule_snapshot_v85"]
 assert receipt["hash"]==hashvalue
 for ev in evidence:assert ev["manifest_sha256"]==hashlib.sha256(raw[ev["pack_id"][-1]].encode()).hexdigest()
 # Mutating configuration during a queued scan is blocked by public API.
 job=n.call("discovery","prepare",rid,"--confirm");p=preview(n,ids["a"],False)
 assert set_enabled(n,ids["a"],False,p)["error"]["code"]=="ERR_STALE_REVISION"
 n.call("discovery","cancel",job["task_id"])
 # Stop one side; next actual scan resolves to external proposal, not registration.
 toggle(n,ids["b"],False)
 sid2=scan(n,rid);r=find(n,sid2,folder)
 assert r[1]=="pending_review" and r[2]!="conflict" and r[3]["kind"]=="package",r
 assert not n.rows("assets")
 # Old conflict session preserved. Existing explicit pin should retain same ID
 # and effective kind while conflicting suggestions are still pending.
 pin(n,sid2,r[0]);locks=n.rows("user_overrides")
 toggle(n,ids["b"],True);sid3=scan(n,rid);r3=find(n,sid3,folder)
 assert r3[1]=="pending_review" and r3[2]=="conflict" and r3[3]["manual_decision"]["kind"]=="cli_tool" and r3[3]["kind"]=="cli_tool",r3
 assert n.rows("user_overrides")==locks
 # A deliberate unsupported direct database change of bytes after prepare
 # must not cause enumeration. No SQL enable or fabricated candidates.
 job=n.call("discovery","prepare",rid,"--confirm")
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update recognition_rule_packs set manifest_yaml=? where id=?",(raw["a"]+" ",ids["a"]));c.commit()
 oldcount=len(n.rows("scan_sessions"));oldbase=n.sql("select last_baseline_scan_id from scan_roots")
 fail=n.invoke("discovery","run",job["task_id"]);assert not fail["ok"] and fail["error"]["code"]=="ERR_STALE_REVISION",fail
 assert n.sql("select progress_done,status from tasks where id=?",(job["task_id"],))==[(0,"failed")] and len(n.rows("scan_sessions"))==oldcount and n.sql("select last_baseline_scan_id from scan_roots")==oldbase
 # The altered bytes are now present *before* prepare; do not treat them
 # as approved. Explicitly disabling that pack can safely recover the other.
 tasks=n.rows("tasks")
 early=n.invoke("discovery","prepare",rid,"--confirm")
 assert not early["ok"] and early["error"]["code"]=="ERR_STALE_REVISION" and n.rows("tasks")==tasks
 direct=n.invoke("discovery","scan",rid,"--confirm");assert direct["error"]["code"]=="ERR_STALE_REVISION"
 toggle(n,ids["a"],False)
 assert n.sql("select is_enabled from recognition_rule_packs where id=?",(ids["a"],))==[(0,)]
 assert not marker.exists() and n.sql("pragma foreign_key_check")==[] and not n.rows("assets")
 return {"layout":layout,"reverse":reverse,"hash":hashvalue,"two_pack_conflict":True,"explicit_enable_disable":True,"old_and_user_lock_unchanged":True,"stale_pack_zero_entries":True,"unapproved_bytes_before_prepare_rejected":True,"explicit_disable_recovers":True,"no_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);args=p.parse_args();results=[]
 for layout in ("en","zh"):
  for reverse in (False,True):
   with tempfile.TemporaryDirectory(prefix="pd-v85-conflict-") as tmp:results.append(run_case(args.exe,Path(tmp),layout,reverse))
 assert len({r["hash"] for r in results})==1,results
 print(j({"passes":len(results),"results":results}))

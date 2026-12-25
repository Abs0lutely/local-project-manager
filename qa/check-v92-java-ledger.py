"""Production CLI/SQLite positive for explicitly registered portable app on
a Windows-format inert engineering fixture. Not a real Windows install API.
No SQL writes for positive registration, no program execution."""
import argparse,importlib.util,json,tempfile,shutil,os
from pathlib import Path
def mod(name):
 s=importlib.util.spec_from_file_location(name,Path(__file__).with_name(name+".py"));m=importlib.util.module_from_spec(s);s.loader.exec_module(m);return m
f=mod("make-v92-jpackage-fixtures");a=mod("check-at-lib-02");rules=mod("check-at-dis-03")
j=a.j
def scan(n,rid):
 x=n.call("discovery","scan",rid,"--confirm");assert x["staging"]["baseline_advanced"],x;return x["session_id"]
def register(n,root,rid,pack,path):
 (Path(path)/"Marker.fixture").write_text("Explicit synthetic portable classification",encoding="utf-8")
 rules.toggle(n,pack,True);sid=scan(n,rid)
 rel=Path(path).relative_to(root).as_posix()
 rows=[(cid,json.loads(raw)) for cid,raw in n.sql("select id,proposed_asset_json from discovery_candidates where scan_id=?",(sid,)) if json.loads(raw)["path"]==rel]
 assert len(rows)==1 and rows[0][1]["kind"]=="app" and rows[0][1]["delivery_form"]=="portable",rows
 cid=rows[0][0];p={"selection":{"session_id":sid,"root_id":rid,"filter":{"review_state":"open","include_local_labels":True},"expected_revision":n.rev(),"include_ids":[cid],"manual_across_filter":True},"action":"accept"}
 pv=n.call("review","preview",j(p));ap=n.call("review","apply",j(p|{"digest":pv["digest"],"confirm":True}));assert len(ap["succeeded"])==1,ap
 aid=ap["succeeded"][0]["asset_id"];rootrow=n.sql("select delivery_form,root_dir_file_id from deployments where asset_id=?",(aid,));assert rootrow[0][0]=="portable" and rootrow[0][1]
 ep=n.sql("select e.target_file_id,e.requires_review,e.env_id,e.role,e.kind from entrypoints e join deployments d on d.id=e.deployment_id where d.asset_id=?",(aid,));assert len(ep)==1 and ep[0][0] and ep[0][1:]==(1,None,"primary","executable"),ep
 rules.toggle(n,pack,False);sid=scan(n,rid);return aid,sid
def fixture(exe,base,layout):
 n=a.Driver(exe,base);root=base/"scope";root.mkdir();paths,truth=f.fixture(root,layout)
 rid=n.call("root","add",root,"--depth","32")["root_id"]
 pack=rules.import_pack(n,rules.pack("jpackage-fixture","app","portable",.92))
 aid,sid=register(n,root,rid,pack,paths["plain"]["root"]);return n,root,paths,rid,sid,pack,aid
def status(n,rid,sid):return n.call("java-runtime","status",j({"root_id":rid,"session_id":sid,"include_local_labels":True}))
def candidate(n,rid,sid,path):
 q=status(n,rid,sid);assert q["state"]=="observed",q
 outcome=[r for r in q["items"] if r["image_path"]==str(path).replace("\\","/")];assert len(outcome)==1,q;return outcome[0]
def args(n,rid,sid,case):
 p=case["parent"];return {"action":"attach","root_id":rid,"session_id":sid,"proposal_id":case["proposal_id"],"asset_id":p["asset_id"],"deployment_id":p["deployment_id"],"entrypoint_id":p["entrypoint"]["entrypoint_id"],"expected_revision":n.rev()}
def preview(n,p):return n.call("java-runtime","preview",j(p))
def apply(n,p,v):return n.call("java-runtime","apply",j(p|{"digest":v["digest"],"confirm":True}))
def fail(n,act,p,code=None):
 r=n.invoke("java-runtime",act,j(p));assert not r["ok"] and (code is None or r["error"]["code"]==code),(act,p,r);return r["error"]["code"]
def undo(n,receipt,expected=None):return n.invoke("review","undo",j({"batch_id":receipt["batch_id"],"expected_revision":receipt["global_revision"] if expected is None else expected,"confirm":True}))
def protected(n):return {k:n.rows(k) for k in ("assets","deployments","entrypoints","user_overrides","shared_resources")}|{"entry_runtime_intent":n.sql("select * from entry_runtime_intent order by entrypoint_id")}
def relationships(n):return {k:n.rows(k) for k in ("environments","asset_relations")}
def check(n,aid,expected):
 assert n.call("search")["total_assets"]==expected
 detail=n.call("asset","show",aid)
 assert len(detail["bundled_java_environments"])==1 and not detail["suite_shared_environments"],detail
 back=n.call("java-runtime","environment",j({"environment_id":detail["bundled_java_environments"][0]["environment_id"],"include_local_labels":True}));assert len(back["parents"])==1 and back["parents"][0]["asset_id"]==aid and back["parents"][0]["deployment_id"]==detail["bundled_java_environments"][0]["deployment_id"] and back["runtime_verified"] is False,back
 env=n.sql("select name,env_type,managed_by,version,interpreter_path,metadata_json from environments order by id")
 assert all(e[1:5]==("java","bundled","21.0.5",None) and json.loads(e[5])["runtime_verified"] is False and json.loads(e[5])["launcher_runtime_selection_known"] is False for e in env)
 rel=n.sql("select relation_type,target_asset_id,target_env_id,evidence_json from asset_relations")
 assert all(r[0]=="uses_env" and r[1] is None and r[2] and json.loads(r[3])["binding_intent_changed"] is False for r in rel)
 assert n.sql("pragma foreign_key_check")==[]
def run(exe,base,layout):
 n,root,paths,rid,sid,pack,aid=fixture(exe,base,layout)
 original=protected(n);empty=relationships(n);assert n.call("search")["total_assets"]==1 and all(not v for v in empty.values())
 cand=candidate(n,rid,sid,paths["plain"]["root"]);assert cand["can_confirm"] and cand["parent"]["anchor_basis"]["source"]=="explicit_registered_portable_locked_entry",cand
 unknown=candidate(n,rid,sid,paths["optional_java"]["root"]);assert unknown["can_confirm"] is False
 p=args(n,rid,sid,cand);v=preview(n,p);assert protected(n)==original and relationships(n)==empty
 negatives=[(p|{"expected_revision":n.rev()-1},"ERR_STALE_REVISION"),(p|{"proposal_id":"0"*64},"ERR_STALE_REVISION"),(p|{"deployment_id":"wrong-deployment"},"ERR_STALE_REVISION"),(p|{"entrypoint_id":"wrong-entry"},"ERR_STALE_REVISION"),(p|{"session_id":"wrong-session"},None)]
 for z,code in negatives:fail(n,"preview",z,code)
 fail(n,"apply",p|{"confirm":False,"digest":v["digest"]},"ERR_CONFIRM_REQUIRED")
 fail(n,"apply",p|{"confirm":True,"digest":"0"*64},"ERR_STALE_REVISION")
 release=Path(paths["plain"]["release"]);old=release.read_bytes();st=release.stat();release.write_bytes(old.replace(b"21.0.5",b"21.0.6"));os.utime(release,ns=(st.st_atime_ns,st.st_mtime_ns))
 fail(n,"apply",p|{"confirm":True,"digest":v["digest"]},"ERR_STALE_REVISION");release.write_bytes(old);os.utime(release,ns=(st.st_atime_ns,st.st_mtime_ns))
 jvm=Path(paths["plain"]["jvm"]);hold=base/"hold-jvm";jvm.rename(hold);shutil.copy2(hold,jvm);fail(n,"apply",p|{"confirm":True,"digest":v["digest"]},"ERR_STALE_REVISION");jvm.unlink();hold.rename(jvm);sid=scan(n,rid);p=args(n,rid,sid,candidate(n,rid,sid,paths["plain"]["root"]));v=preview(n,p)
 assert protected(n)==original and relationships(n)==empty
 # A new possible runtime in an existing child directory must invalidate an
 # already previewed association without scanning or reading that new release.
 parent=Path(paths["plain"]["root"]);late=parent/"new-runtime";shutil.copytree(paths["plain"]["runtime"],late)
 fail(n,"apply",p|{"confirm":True,"digest":v["digest"]},"ERR_STALE_REVISION")
 shutil.rmtree(late);sid=scan(n,rid);p=args(n,rid,sid,candidate(n,rid,sid,paths["plain"]["root"]));v=preview(n,p)
 first=apply(n,p,v);check(n,aid,1);assert protected(n)==original
 pair=relationships(n);assert undo(n,first)["ok"] and protected(n)==original and relationships(n)==empty
 p=args(n,rid,sid,candidate(n,rid,sid,paths["plain"]["root"]));again=apply(n,p,preview(n,p));pair=relationships(n)
 de={"action":"detach","relation_id":again["relation_id"],"expected_revision":n.rev()};dv=preview(n,de);assert relationships(n)==pair
 removed=apply(n,de,dv);assert relationships(n)==empty and protected(n)==original;assert undo(n,removed)["ok"] and relationships(n)==pair
 # Actual new user note makes older undo refuse; newer note remains.
 ar=n.call("asset","show",aid);n.call("asset","edit",aid,ar["revision"],j({"quick_note":"Synthetic retained comment"}));after_note=protected(n);assert not undo(n,again,expected=n.rev())["ok"] and protected(n)==after_note and relationships(n)==pair
 # Loss/replacement of physical JVM rechecks as unknown; old formal rows remain.
 jvm.rename(hold);shutil.copy2(hold,jvm);q=candidate(n,rid,sid,paths["plain"]["root"]);assert q["state"]=="unknown_changed" and q["can_confirm"] is False
 sid_new=scan(n,rid);q=candidate(n,rid,sid_new,paths["plain"]["root"]);assert q["state"]=="conflict",q;assert relationships(n)==pair
 jvm.unlink();hold.rename(jvm);sid=scan(n,rid);assert candidate(n,rid,sid,paths["plain"]["root"])["state"]=="registered"
 # Explicit independent second app, same-byte JVM physically distinct, user
 # classification lock on runtime java.exe must prevent attaching until undone.
 aid2,sid=register(n,root,rid,pack,paths["optional_java"]["root"]);t=Path(paths["optional_java"]["runtime"])/"bin"/"java.exe";pinned=n.call("review","pin-targets",j({"scan_id":sid,"query":"java.exe","include_local_labels":True}))
 pick=next(x for x in pinned["items"] if x["relative_path"]==t.relative_to(root).as_posix());z={"scan_id":sid,"candidate_id":pick["candidate_id"],"kind":"cli_tool","independent":True,"expected_revision":n.rev()};w=n.call("review","pin-preview",j(z));pin=n.call("review","pin-apply",j(z|{"digest":w["digest"],"confirm":True}));b=candidate(n,rid,sid,paths["optional_java"]["root"]);assert b["state"]=="conflict" and not b["can_confirm"],b
 assert undo(n,pin)["ok"];sid=scan(n,rid);b=candidate(n,rid,sid,paths["optional_java"]["root"]);assert b["can_confirm"]
 p2=args(n,rid,sid,b);before=protected(n);two=apply(n,p2,preview(n,p2));check(n,aid2,2);assert len(n.rows("environments"))==2 and protected(n)==before
 assert Path(paths["plain"]["jvm"]).read_bytes()==Path(paths["optional_java"]["jvm"]).read_bytes() and Path(paths["plain"]["jvm"]).stat().st_ino!=Path(paths["optional_java"]["jvm"]).stat().st_ino
 aid3,sid=register(n,root,rid,pack,paths["multi"]["root"]);b=candidate(n,rid,sid,paths["multi"]["root"]);assert b["state"]=="conflict" and not b["can_confirm"];assert n.call("search")["total_assets"]==3 and len(n.rows("environments"))==2
 # Independent JDK's native java.exe remains an independent explicitly
 # selected tool; this standard layout adapter creates no parent relation for it.
 independent=Path(paths["independent"]["root"])/"bin"/"java.exe";items=n.call("review","pin-targets",j({"scan_id":sid,"query":"java.exe","include_local_labels":True}))
 pinrow=next(x for x in items["items"] if x["relative_path"]==independent.relative_to(root).as_posix())
 z={"scan_id":sid,"candidate_id":pinrow["candidate_id"],"kind":"cli_tool","independent":True,"expected_revision":n.rev()};pr=n.call("review","pin-preview",j(z));n.call("review","pin-apply",j(z|{"digest":pr["digest"],"confirm":True}));sid=scan(n,rid)
 cand=[(cid,json.loads(raw)) for cid,raw in n.sql("select id,proposed_asset_json from discovery_candidates where scan_id=?",[sid]) if json.loads(raw)["path"]==independent.relative_to(root).as_posix()]
 assert len(cand)==1 and cand[0][1]["kind"]=="cli_tool",cand
 p={"selection":{"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open"},"expected_revision":n.rev(),"include_ids":[cand[0][0]],"manual_across_filter":True},"action":"accept"}
 vr=n.call("review","preview",j(p));v2=n.call("review","apply",j(p|{"digest":vr["digest"],"confirm":True}));assert len(v2["succeeded"])==1
 independent_id=v2["succeeded"][0]["asset_id"];assert not n.call("asset","show",independent_id)["bundled_java_environments"] and n.call("search")["total_assets"]==4 and len(n.rows("environments"))==2

 return {"layout":layout,"actual_production_cli_sqlite_portable_engineering":True,"windows_native_install_not_tested":True,"explicit_parent_and_env_relation":True,"main_counts": [1,1,2,3,4],"no_entry_or_intent_change":True,"cancel_preview_no_write":True,"forged_stale_scope_or_endpoint_refused":True,"equal_size_restored_mtime_release_refused":True,"same_byte_replacement_refused":True,"detach_and_undo_exact":True,"new_note_protection":True,"rescan_old_relation_preserved":True,"independent_pin_protected":True,"same_bytes_different_physical_envs":True,"multiple_runtime_conflict":True,"late_sibling_root_rejected":True,"unregistered_parent_read_only":True,"independent_jdk_formal_cli_kept":True,"actual_environment_reverse_lookup":True,"no_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);a0=p.parse_args()
 for lay in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v92-ledger-") as x:print(j(run(a0.exe,Path(x),lay)),flush=True)

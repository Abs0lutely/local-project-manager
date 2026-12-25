"""Production CLI/SQLite priority questions over real synthetic scans.
No actual candidates run; adversarial direct SQL only on own fixture."""
import argparse,contextlib,hashlib,importlib.util,json,os,shutil,sqlite3,struct,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location("rules",Path(__file__).with_name("check-at-dis-03.py"));rules=importlib.util.module_from_spec(sp);sp.loader.exec_module(rules)
j=rules.j
def snapshot(n):
 return rules.m.snapshot(n)|{k:n.rows(k) for k in ("review_batches","backup_records","restore_points","saved_views","runtime_instances","launch_logs")}
def mutate(n,sql,args=()):
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:c.execute("pragma foreign_keys=on");c.execute(sql,args);c.commit()
def stub(p):
 p.parent.mkdir(parents=True,exist_ok=True);b=bytearray(128);b[:2]=b"MZ";struct.pack_into("<I",b,60,88);b[88:92]=b"PE\0\0";p.write_bytes(b+b'\nSYNTHETIC, NEVER EXECUTE\n')
def fixture(exe,base,layout,scan=True):
 n,root,folder,rid,marker=rules.fixture(exe,base,layout)
 for i in range(12):
  p=root/(f"course-{i:02}" if layout=="en" else f"课程-{i:02}");p.mkdir();(p/"README.md").write_text("Course syllabus: chapter and exercise.\n");q=p/"review";q.mkdir();(q/"exercise.md").write_text("Chapter exercise: draw a vector.")
 # R07-like actual multi-launcher unknown delivery: no positive distribution declaration.
 multi=root/("PlainDrawing" if layout=="en" else "普通 绘图");stub(multi/"Draw.exe");(multi/"launch.bat").write_text("@echo off\nDraw.exe\n");stub(multi/"runtime"/"python.exe")
 # Strongly evidenced independent item, not part of priority questions.
 good=root/("StandalonePortable" if layout=="en" else "独立 便携");stub(good/"Draw.exe");(good/"launch.bat").write_text("@echo off\nDraw.exe\n");(good/"README.md").write_text("Official portable edition distributed directly by the publisher; unzip and run Draw.exe.\n")
 # Real same-name different physical children have no inferred ownership.
 for a in ["ContainerA","ContainerB"]:
  p=root/a/"SameName";p.mkdir(parents=True);(p/"pyproject.toml").write_text("[project]\nname='inert'");(p/"server.py").write_text("# never execute")
 # Real known suite, four members: later replace one physically to get an
 # actual conflict with same-scan owner/parent relationship evidence.
 suite=root/("SharedSuite" if layout=="en" else "共享 合集");suite.mkdir()
 (suite/"README.md").write_text("One integrated suite distributed together by Fictional Studio; use the shared launch-all.cmd to choose one of four tools. Shared model and Python environment are supplied for every tool.")
 (suite/"launch-all.cmd").write_text("@rem inert")
 for i in range(4):
  p=suite/f"Tool-{i}";p.mkdir();(p/"pyproject.toml").write_text("[project]\nname='inert'");(p/"server.py").write_text("# never execute")
 a=rules.import_pack(n,rules.pack("a"));b=rules.import_pack(n,rules.pack("b","project","self_deployed",.90));rules.toggle(n,a,True);rules.toggle(n,b,True)
 sid=rules.scan(n,rid) if scan else None
 return n,root,folder,multi,good,rid,sid,marker
def queue(n,rid,sid,page=1,size=100,local=True,**kw):
 p={"root_id":rid,"session_id":sid,"expected_revision":n.rev(),"include_local_labels":local,"page":page,"page_size":size}|kw
 return n.query("discovery.review_questions",p)
def validate(n,rid,sid,q,**kw):
 p={"root_id":rid,"session_id":sid,"expected_revision":n.rev(),"include_local_labels":True,"question_id":q["question_id"],"receipt_digest":q["receipt_digest"]}|kw
 return n.invoke("discovery","query",j({"method":"discovery.question_validate","params":p}))
def pin(n,sid,q,kind="cli_tool",ind=True):
 p={"scan_id":sid,"candidate_id":q["candidate_id"],"kind":kind,"independent":ind,"expected_revision":n.rev()}
 pv=n.call("review","pin-preview",j(p));return p,pv
def apply(n,p,pv):return n.call("review","pin-apply",j(p|{"digest":pv["digest"],"confirm":True}))
def undo(n,r):return n.call("review","undo",j({"batch_id":r["batch_id"],"expected_revision":r["global_revision"],"confirm":True}))
def check(exe,base,layout):
 n,root,folder,multi,good,rid,sid,marker=fixture(exe,base,layout)
 before=snapshot(n);q=queue(n,rid,sid);assert q["state"]=="complete" and q["pure_read"] and not q["auto_create_rule"] and q["learning_suggestions"]=="separate_read_only_query",q
 item=q["items"];assert item[0]["candidate"]["relative_path"]==folder.name and item[0]["priority_band"]==1
 assert any(x["candidate"]["relative_path"]==multi.name and x["priority_band"]==2 and "multiple_entry_hints" in x["why_priority"] for x in item),[(x["candidate"]["relative_path"],x["priority_band"]) for x in item]
 assert not any(x["candidate"]["relative_path"]==good.name for x in item) and q["counts"]["ordinary_recommended_not_asked"]>=1
 assert len([v for v in item if v["priority_band"]==3])>=12
 assert all(x["ownership_confirmed"] is False for x in item)
 assert len([e for e in item[0]["candidate"]["candidate_evidence"] if e["source_kind"]=="pack"])==2
 assert item==sorted(item,key=lambda x:(x["priority_band"],-x["related_candidate_count"],x["candidate_id"]))
 pages=[queue(n,rid,sid,i,5) for i in range(1,(len(item)+4)//5+1)]
 assert [x["question_id"] for p in pages for x in p["items"]]==[x["question_id"] for x in item]
 anonymous=queue(n,rid,sid,local=False);assert all(x["candidate"]["display_name"] is None and x["candidate"]["relative_path"] is None for x in anonymous["items"]);assert str(root) not in j(anonymous) and folder.name not in j(anonymous)
 assert [v["question_id"] for v in anonymous["items"]]==[v["question_id"] for v in item]
 assert snapshot(n)==before
 first=item[0]
 assert validate(n,rid,sid,first)["ok"] and snapshot(n)==before
 for kw in ({"receipt_digest":"0"*64},{"question_id":"0"*64},{"expected_revision":n.rev()-1},{"root_id":"fake-root"}):
  assert not validate(n,rid,sid,first,**kw)["ok"] and snapshot(n)==before
 p,pv=pin(n,sid,first);assert snapshot(n)==before
 assert not n.invoke("review","pin-apply",j(p|{"digest":pv["digest"],"confirm":False}))["ok"];assert snapshot(n)==before
 result=apply(n,p,pv);assert n.sql("select count(*) from user_overrides")==[(1,)] and not n.rows("assets")
 assert not validate(n,rid,sid,first,expected_revision=p["expected_revision"])["ok"]
 q2=queue(n,rid,sid);assert not any(x["question_id"]==first["question_id"] for x in q2["items"]) and q2["counts"]["answered_or_locked"]==1
 # Malformed old manual lock is not counted as answered/hidden.
 row=n.rows("user_overrides")[0];oldraw=n.sql("select payload_json from user_overrides")[0][0];bad=json.loads(oldraw);bad["path"]="not-absolute"
 mutate(n,"update user_overrides set payload_json=?",[j(bad)]);before_bad=snapshot(n);fail=queue(n,rid,sid);assert fail["state"]=="needs_rescan" and fail["reason"]=="manual_lock_evidence_unavailable" and not fail["items"];assert snapshot(n)==before_bad
 mutate(n,"update user_overrides set payload_json=?",[oldraw]);undo(n,result);q3=queue(n,rid,sid);assert any(x["question_id"]==first["question_id"] for x in q3["items"]);assert not n.rows("user_overrides")
 # Direct actual pin guard rechecks selected physical identity at user apply.
 candidate=next(x for x in q3["items"] if x["priority_band"]==2);target=root/candidate["candidate"]["relative_path"];p2,pv2=pin(n,sid,candidate)
 moved=base/"kept-original-multi";target.rename(moved);shutil.copytree(moved,target)
 r=n.invoke("review","pin-apply",j(p2|{"digest":pv2["digest"],"confirm":True}));assert not r["ok"] and not n.rows("user_overrides"),r
 shutil.rmtree(target);moved.rename(target)
 # Actual user intentionally answers, then path replaced with another directory.
 first=next(x for x in queue(n,rid,sid)["items"] if x["candidate"]["relative_path"]==folder.name);p,pv=pin(n,sid,first);oldpin=apply(n,p,pv);old_locks=n.rows("user_overrides")
 same=rules.scan(n,rid);same_q=queue(n,rid,same);assert not any(x["candidate"]["relative_path"]==folder.name for x in same_q["items"]) and n.rows("user_overrides")==old_locks
 oldid=json.loads(n.sql("select proposed_asset_json from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",[same,folder.name])[0][0])["identity"]
 original=base/"kept-workshop";folder.rename(original);shutil.copytree(original,folder)
 suite=root/("SharedSuite" if layout=="en" else "共享 合集");child=suite/"Tool-0";preserved_child=base/"kept-suite-child";child.rename(preserved_child);shutil.copytree(preserved_child,child)
 sid2=rules.scan(n,rid);q4=queue(n,rid,sid2)
 changed=next(x for x in q4["items"] if x["candidate"]["relative_path"]==folder.name)
 newid=json.loads(n.sql("select proposed_asset_json from discovery_candidates where id=?",[changed["candidate_id"]])[0][0])["identity"]
 assert newid!=oldid and newid["volume_id"]==oldid["volume_id"]
 assert changed["priority_band"]==1 and "old_path_new_physical_object" in changed["why_priority"] and n.rows("user_overrides")==old_locks
 linked=next(x for x in q4["items"] if x["candidate"]["relative_path"]==suite.name+"/Tool-0")
 assert linked["priority_band"]==1 and any(e["label"]==suite.name and e["kind"] in ("parent_child","candidate_owner_hint") for e in linked["related"]),linked
 assert linked["related_candidate_count"]>=1 and all(not e["user_confirmed"] for e in linked["related"])
 assert queue(n,rid,sid)["state"]=="needs_rescan" and not validate(n,rid,sid,first)["ok"]
 # Explicitly rejected one low-confidence candidate is no longer asked (never used for skip).
 low=next(x for x in q4["items"] if x["priority_band"]==3)
 sel={"session_id":sid2,"root_id":rid,"filter":{"review_state":"open","include_local_labels":True},"expected_revision":n.rev(),"include_ids":[low["candidate_id"]],"manual_across_filter":True}
 rp={"selection":sel,"action":"reject"};rv=n.call("review","preview",j(rp));n.call("review","apply",j(rp|{"digest":rv["digest"],"confirm":True}));assert not any(x["candidate_id"]==low["candidate_id"] for x in queue(n,rid,sid2)["items"])
 # Adversarial synthesized alias explosion: only controlled SQL on own fixture.
 raw=n.sql("select candidate_key,proposed_asset_json,evidence_json,confidence from discovery_candidates where id=?",[changed["candidate_id"]])[0];v=json.loads(raw[1]);v.pop("manual_decision",None);v.pop("suggestion_diff",None);v.pop("rule_conflict",None)
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  for i in range(330):
   id=hashlib.sha256(f"alias-{i}".encode()).hexdigest();v["path"]=f"BudgetAlias-{i:04d}";c.execute("insert into discovery_candidates(id,scan_id,candidate_key,change_type,proposed_asset_json,confidence,tier,evidence_json,created_at) values(?,?,?,'new',?,?,'pending_review',?,datetime('now'))",(id,sid2,id,j(v),raw[3],raw[2]))
  c.commit()
 before=snapshot(n);limit=queue(n,rid,sid2);assert limit["state"]=="budget_limited" and limit["reason"]=="relation_aggregation_over_budget" and not limit["items"];assert snapshot(n)==before
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  for i in range(330):c.execute("delete from discovery_candidates where id=?",[hashlib.sha256(f"alias-{i}".encode()).hexdigest()])
  c.commit()
 # Real partially covered new root cannot supply deterministic questions.
 deep=base/"partial";(deep/"layer"/"deeper").mkdir(parents=True);(deep/"layer"/"deeper"/"never-read.txt").write_text("inert")
 rid3=n.call("root","add",deep,"--depth","1")["root_id"];rs=n.call("discovery","scan",rid3,"--confirm");sid3=rs["session_id"]
 before=snapshot(n);partial=queue(n,rid3,sid3);assert partial["state"]=="needs_rescan" and not partial["items"] and snapshot(n)==before
 assert not marker.exists() and not n.rows("assets") and not n.rows("runtime_instances") and not n.rows("launch_logs") and not n.sql("pragma foreign_key_check")
 return {"layout":layout,"naturally_staged_priority_1_2_3":True,"separate_recommended_not_asked":True,"questions":len(item),"complete_pagination_no_dupes":True,"anonymous_no_paths":True,"read_zero_writes":True,"wrong_scope_revision_or_digest_rejected":True,"actual_pin_suppressed_and_undo_returns":True,"malformed_lock_fail_closed":True,"same_identity_rescan_lock_not_reasked":True,"old_path_new_identity_reasked":True,"actual_current_owner_link_context_no_inference":True,"explicit_reject_not_skip":True,"physical_swap_actual_apply_rejected":True,"adversarial_alias_budget_fail_closed":True,"partial_scope_no_question":True,"no_rule_autocreate_or_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);a=p.parse_args();res=[]
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v99-questions-") as t:res.append(check(a.exe,Path(t),layout))
 print(j({"passed":len(res),"cases":res}))

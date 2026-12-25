"""Actual V76 -> V100 -> V101 -> active V102 production scan sidecar.
All files inert synthetic fixtures. No candidate execution."""
import importlib.util,json,shutil,sys,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location("v101",Path(__file__).with_name("check-v101-personal-drafts.py"));v=importlib.util.module_from_spec(sp);sp.loader.exec_module(v)
u=v.v;j=v.j
def setup(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,_=v.setup(exe,q,base,layout)
 p=v.req(n,rid,sid);saved=v.save(n,p,v.preview(n,p));return n,root,f,rid,sid,ids,names,saved["id"]
def req(n,id,rid,sid,enabled):return {"id":id,"root_id":rid,"session_id":sid,"expected_revision":u.rev(n),"enabled":enabled}
def tp(n,p):return v.call(n,"personal-advice-preview",p)
def ta(n,p,plan,confirm=True):return v.call(n,"personal-advice-apply",p|{"digest":plan["digest"],"confirm":confirm})
def toggle(n,id,rid,sid,enabled):
 p=req(n,id,rid,sid,enabled);return ta(n,p,tp(n,p))
def advice(n,rid,sid,local=True,**kw):return n.formal("discovery.personal_advice",{"root_id":rid,"session_id":sid,"expected_revision":u.rev(n),"include_local_labels":local}|kw)
def sidecar(n,sid):return json.loads(n.query("select json_extract(summary_json,'$.personal_relation_evidence_v102') from scan_sessions where id=?",(sid,))[0][0] or 'null')
def protected(n):return {k:n.query('select * from "'+k+'" order by id') for k in ("assets","deployments","entrypoints","asset_relations","user_overrides","environments","shared_resources")}
def scan(n,rid,*flags):
 root,_,_,_=n.cycle(rid,*flags);return root["session_id"]
def generic_accept(n,rid,sid,name):
 p={"selection":{"session_id":sid,"root_id":rid,"filter":{"query":name,"kind":"project","include_local_labels":True},"expected_revision":u.rev(n)},"action":"accept"}
 plan=n.call("review","preview",j(p));n.call("review","apply",j(p|{"digest":plan["digest"],"confirm":True}))
def check(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,aid=setup(exe,q,base,layout)
 outside=base/"different-root";shutil.copytree(root/names[0],outside)
 other=n.call("root","add",str(outside),"--depth","32")["root_id"]
 p=req(n,aid,rid,sid,True);before=u.snap(n);plan=tp(n,p)
 assert plan["mode"]=="pending_relationship_advice_only" and plan["ordinary_single_root_only"] and not plan["actual_t3_precedence_engine"]
 assert plan["simulation"]["counts"]["proposed_unknown"]==1 and before==u.snap(n)
 for bad in (p|{"root_id":other},p|{"session_id":"old"},p|{"expected_revision":p["expected_revision"]-1},p|{"manifest":{"anything":1}}):assert u.reject(lambda:tp(n,bad))
 assert u.reject(lambda:ta(n,p,plan,False)) and u.reject(lambda:ta(n,p,plan|{"digest":"0"*64})) and before==u.snap(n)
 on=ta(n,p,plan);after=u.snap(n);v.assert_only(before,after,{"recognition_rule_packs","operation_journal","catalog_meta"})
 assert on["is_enabled"] and not on["scanned"] and on["rule_snapshot"]["packs"]==[]
 assert n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",1)]
 assert v.call(n,"personal-list")["items"][0]["state"]=="enabled_advice"
 assert u.reject(lambda:ta(n,p,plan))
 assert u.reject(lambda:n.prepare(rid,"--segmented")) and u.reject(lambda:n.call("discovery","prepare",rid,other,"--confirm"))
 assert advice(n,rid,sid)["state"]!="complete"
 prior=protected(n);current=scan(n,rid);assert protected(n)==prior
 receipt=sidecar(n,current);r=advice(n,rid,current)
 assert r["state"]=="complete" and r["pending_count"]==1 and receipt["pending_count"]==1,r
 assert r["counts"]=={"confirmed":2,"conflict":1,"different_structure":1,"existing_lock":1,"pending_review":1,"withheld":0},r
 pending=[x for x in r["items"] if x["state"]=="pending_review"]
 assert pending[0]["parent_path"]==names[0] and pending[0]["child_path"]==names[0]+"/tools/ffmpeg.exe" and pending[0]["can_review_manually"]
 assert not n.query("select id from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(current,pending[0]["child_path"]))
 selection={"session_id":current,"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open"},"expected_revision":u.rev(n),"include_ids":[pending[0]["location_ref"]],"recommended_union":False,"manual_across_filter":True}
 before=u.snap(n);assert u.reject(lambda:n.call("review","preview",j({"selection":selection,"action":"accept"})));assert before==u.snap(n)
 anon=advice(n,rid,current,False);assert anon["pending_count"]==1 and all(x["parent_path"] is None and x["child_path"] is None and not x["can_review_manually"] for x in anon["items"])
 assert before==u.snap(n) and u.reject(lambda:advice(n,rid,current,expected_revision=u.rev(n)-1))
 osid=scan(n,other);assert sidecar(n,osid)["state"]=="out_of_scope" and advice(n,other,osid)["pending_count"]==0 and protected(n)==prior
 assert advice(n,rid,current)["state"]!="complete"
 newname="NewProject" if layout=="en" else "新独立项目"
 shutil.copytree(root/names[0],root/newname)
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==1
 generic_accept(n,rid,current,newname);assert advice(n,rid,current)["state"]!="complete";post_register=protected(n)
 current=scan(n,rid);r=advice(n,rid,current)
 assert r["pending_count"]==2 and {x["parent_path"] for x in r["items"] if x["state"]=="pending_review"}=={names[0],newname},r
 assert protected(n)==post_register
 edge={"source":names[0]+"/tools/ffmpeg.exe","target":names[0]};args=u.args(current,ids,edge)
 choices=n.call("asset","component-choices",j({"scan_id":current,"relative_path":edge["source"]}))
 assert len(choices["choices"])==1 and choices["choices"][0]["asset_id"]==ids[names[0]][0]
 u.confirmed(n,args);assert n.query("select count(*) from asset_relations")==[(3,)]
 assert advice(n,rid,current)["state"]!="complete"
 after=protected(n);disabled=toggle(n,aid,rid,sid,False);assert disabled["is_enabled"]==False and protected(n)==after
 assert advice(n,rid,current)["state"]=="not_enabled"
 final=scan(n,rid);assert sidecar(n,final) is None and advice(n,rid,final)["pending_count"]==0 and protected(n)==after
 print(j({"layout":layout,"real_v76_v100_v101_to_enabled":True,"actual_scan_pending_advice":True,"T4_alias_structure_protected":True,"no_generic_accept_or_owner_write":True,"ordinary_independent_accept_under_current_approval":True,"novel_registered_parent_review_only":True,"outside_root_no_advice":True,"explicit_v76_confirmation_only":True,"disabled_rescan_zero":True,"actual_t3_precedence_engine":False}))
def failures(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,aid=setup(exe,q,base,layout);toggle(n,aid,rid,sid,True);prior=protected(n)
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==1
 target=root/names[0]/"tools"/"ffmpeg.exe";old=base/"kept-target";target.rename(old);shutil.copy2(old,target)
 assert advice(n,rid,current)["pending_count"]==0 and protected(n)==prior
 current=scan(n,rid);r=advice(n,rid,current);assert r["state"]=="complete" and r["pending_count"]==0 and r["counts"]["withheld"]==1,r
 sample=root/f.expect["relations"][0]["source"];old2=base/"kept-source";sample.rename(old2);shutil.copy2(old2,sample)
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==0 and sidecar(n,current)["state"]=="unavailable" and protected(n)==prior
 assert not toggle(n,aid,rid,sid,False)["is_enabled"]
 print(j({"layout":layout,"same_bytes_target_replacement_after_scan_hidden":True,"same_path_new_object_rescan_withheld":True,"source_sample_replacement_pauses_advice":True,"disable_even_stale_source":True}))
def revocation_and_scope(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,aid=setup(exe,q,base,layout);toggle(n,aid,rid,sid,True)
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==1
 limited=scan(n,rid,"--root-budgets",j([{"root_id":rid,"max_entries":2,"max_ms":15000}]))
 assert sidecar(n,limited) is None or sidecar(n,limited)["state"]!="complete"
 assert advice(n,rid,limited)["pending_count"]==0 and advice(n,rid,current)["pending_count"]==0
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==1
 relation=n.query("select id from asset_relations where relation_type='bundled_component' order by id")[0][0]
 u.confirmed(n,{"action":"unassign_parent","relation_id":relation});before=protected(n)
 current=scan(n,rid);assert sidecar(n,current)["state"]=="unavailable" and advice(n,rid,current)["pending_count"]==0 and protected(n)==before
 task=n.prepare(rid);jr,raw=n.query("select id,detail_json from operation_journal where operation_type='rules.personal_advice_toggle' order by rowid desc limit 1")[0]
 u.mutate(n,"update operation_journal set detail_json=? where id=?",[raw+" ",jr]);assert u.reject(lambda:n.call("discovery","run",task))
 assert n.query("select status,progress_done from tasks where id=?",(task,))==[("failed",0)]
 u.mutate(n,"update operation_journal set detail_json=? where id=?",[raw,jr]);toggle(n,aid,rid,sid,False)
 print(j({"layout":layout,"actual_partial_scan_no_advice":True,"source_formal_unassign_stops_advice":True,"queued_approval_tamper_zero_enumeration":True}))
def mutual_exclusion(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,aid=setup(exe,q,base,layout)
 spec=importlib.util.spec_from_file_location("r",Path(__file__).with_name("check-at-dis-03.py"));r=importlib.util.module_from_spec(spec);spec.loader.exec_module(r)
 file=base/"fixture-rule.json";file.write_text(r.pack("external"))
 prev=n.call("rules","import-preview",str(file))
 imported=n.call("rules","import",str(file),"--revision",str(prev["expected_revision"]),"--digest",prev["digest"],"--confirm")["id"]
 p=n.call("rules","activation-preview",j({"id":imported,"enabled":True}))
 n.call("rules","set-enabled",j({"id":imported,"enabled":True,"expected_revision":p["expected_revision"],"digest":p["digest"],"confirm":True}))
 before=u.snap(n);assert u.reject(lambda:tp(n,req(n,aid,rid,sid,True))) and before==u.snap(n)
 p=n.call("rules","activation-preview",j({"id":imported,"enabled":False}));n.call("rules","set-enabled",j({"id":imported,"enabled":False,"expected_revision":p["expected_revision"],"digest":p["digest"],"confirm":True}))
 toggle(n,aid,rid,sid,True);before=u.snap(n)
 assert u.reject(lambda:n.call("rules","activation-preview",j({"id":imported,"enabled":True}))) and before==u.snap(n)
 print(j({"layout":layout,"T2_then_personal_refused":True,"personal_then_T2_refused":True,"no_claim_same_axis_precedence":True}))
def root_replacement(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,aid=setup(exe,q,base,layout);toggle(n,aid,rid,sid,True);prior=protected(n)
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==1
 old=base/"preserved-old-root";root.rename(old);shutil.copytree(old,root)
 assert advice(n,rid,current)["pending_count"]==0
 # Ordinary CLI explicit scope can still enumerate the new root, but the
 # enabled personal approval's root identity cannot be silently inherited.
 current=scan(n,rid);assert sidecar(n,current)["state"]=="unavailable" and advice(n,rid,current)["pending_count"]==0 and protected(n)==prior
 toggle(n,aid,rid,sid,False)
 print(j({"layout":layout,"same_path_new_physical_root_no_rule_inheritance":True}))

def existing_shared_consumer(exe,q,base,layout):
 detached="Detached" if layout=="en" else "已独立工具项目"
 consumer="Consumer" if layout=="en" else "另一个消费项目"
 def modify(root,f):
  origin=root/f.expect["relations"][0]["target"]
  shutil.copytree(origin,root/detached)
  shutil.copytree(origin,root/consumer)
  shutil.rmtree(root/consumer/"tools")
 n,root,f,rid,sid,ids=u.setup(exe,q,base,layout,modify)
 # Formal existing independent deployment comes from a real previous
 # mark_bundled then explicit unassign, not fabricated by SQL.
 attached=u.confirmed(n,u.args(sid,ids,{"source":detached+"/tools/ffmpeg.exe","target":detached}))
 u.confirmed(n,{"action":"unassign_parent","relation_id":attached["relation_id"]})
 child=attached["child_asset_id"]
 def choose(aid):
  r=n.call("asset","shared-dependency-choices",j({"asset_id":aid,"query":"","page":1}))
  actual=[x["selection"] for x in r["items"] if x["selection"]["root_id"]==rid]
  assert len(actual)==1,r
  return actual[0]
 src=choose(ids[consumer][0]);dst=choose(child)
 p={"action":"mark_shared_dependency","source":src,"target":dst,"expected_revision":u.rev(n)}
 pv=n.call("asset","relation-preview",j(p))
 n.call("asset","adjust-relation",j(p|{"digest":pv["digest"],"confirm":True}))
 assert n.query("select count(*) from asset_relations where relation_type='shared_dependency'")==[(1,)]
 # Exact two consecutive fresh source corrections after unrelated history.
 for edge in f.expect["relations"]:u.confirmed(n,u.args(sid,ids,edge))
 p=v.req(n,rid,sid);saved=v.save(n,p,v.preview(n,p))
 toggle(n,saved["id"],rid,sid,True)
 before=protected(n);current=scan(n,rid);r=advice(n,rid,current)
 assert r["state"]=="complete",r
 actual=next(x for x in r["items"] if x["parent_path"]==detached)
 assert actual["state"]=="conflict" and not actual["can_review_manually"] and r["pending_count"]==0,r
 assert before==protected(n) and n.query("select count(*) from asset_relations where relation_type='shared_dependency'")==[(1,)]
 print(j({"layout":layout,"actual_prior_independent_deployment_preserved":True,"actual_shared_consumer_relation_not_guessed_into_component":True,"bounded_advice_only":True}))

def latest_attempt(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,aid=setup(exe,q,base,layout);toggle(n,aid,rid,sid,True)
 # A cancellation in another selected scope does not revoke current root evidence.
 otherpath=base/"other-root";otherpath.mkdir();other=n.call("root","add",str(otherpath),"--depth","32")["root_id"]
 current=scan(n,rid);assert advice(n,rid,current)["pending_count"]==1
 prior=protected(n);r0=u.rev(n);otherjob=n.prepare(other);n.call("discovery","cancel",otherjob)
 assert u.rev(n)==r0 and advice(n,rid,current)["pending_count"]==1
 p=req(n,aid,rid,sid,False);plan=tp(n,p);job=n.prepare(rid);busy=u.snap(n)
 assert advice(n,rid,current)["state"]=="needs_rescan"
 assert u.reject(lambda:tp(n,p)) and u.reject(lambda:ta(n,p,plan)) and busy==u.snap(n)
 count=n.query("select count(*) from scan_sessions");res=n.call("discovery","cancel",job)
 assert res["status"]=="canceled" and n.query("select count(*) from scan_sessions")==count and u.rev(n)==r0
 r=advice(n,rid,current);assert r["state"]=="needs_rescan" and r["reason"]=="newer_root_scan_attempt" and r["pending_count"]==0,r
 assert sidecar(n,current)["pending_count"]==1 and protected(n)==prior
 fresh=scan(n,rid);assert advice(n,rid,fresh)["pending_count"]==1
 limited=scan(n,rid,"--root-budgets",j([{"root_id":rid,"max_entries":2,"max_ms":15000}]))
 assert advice(n,rid,limited)["pending_count"]==0 and advice(n,rid,fresh)["pending_count"]==0 and protected(n)==prior
 assert toggle(n,aid,rid,sid,False)["is_enabled"]==False
 print(j({"layout":layout,"different_root_canceled_does_not_revoke":True,"queued_disable_preview_apply_rejected_zero_writes":True,"same_root_cancel_zero_sessions_zero_revision_invalidates_old_advice":True,"new_complete_scan_restores_advice":True,"partial_scan_no_advice":True,"historical_sidecar_and_formal_ledger_preserved":True}))

if __name__=="__main__":
 exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();v.load_helpers(q)
 for layout in ('en','zh'):
  for test in (check,failures,revocation_and_scope,mutual_exclusion,root_replacement,existing_shared_consumer,latest_attempt):
   with tempfile.TemporaryDirectory(prefix="pd-v102-") as t:test(exe,q,Path(t),layout)

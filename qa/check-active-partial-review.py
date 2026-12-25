import json,subprocess,tempfile,sqlite3,sys,os
from pathlib import Path
exe=Path(sys.argv[1]).absolute()
with tempfile.TemporaryDirectory(prefix="pd-v59-") as td:
 t=Path(td); db=t/"db";db.mkdir();r=t/"scope";r.mkdir()
 def project(name):
  d=r/name;d.mkdir(parents=True);(d/"pyproject.toml").write_text("[project]\nname='test'");(d/"server.py").write_text("# inert");return d
 good=project("healthy");blocked=project("denied");ex=project("ignored");bad=project("container/dependent")
 # cross-branch owner unknown: an outer workspace and local references to inaccessible sibling
 (r/"container"/"settings.json").write_text('{"model":"../denied/model.gguf"}');(blocked/"model.gguf").write_text("inert")
 def call(*a,ok=True):
  p=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,a)],capture_output=True,text=True,timeout=90);v=json.loads(p.stdout)
  if ok:assert v["ok"],v;return v["data"]
  return v
 def read(q,*a):
  with sqlite3.connect(db/"catalog.sqlite3") as c:return c.execute(q,a).fetchall()
 count=lambda x:read("select count(*) from "+x)[0][0]
 call("init");rid=call("root","add",r,"--depth","12")["root_id"]
 base=lambda:read("select last_baseline_scan_id from scan_roots where id=?",rid)[0][0]
 def new():return call("discovery","prepare",rid,"--segmented","--confirm")["task_id"]
 def end(j):
  for _ in range(40):
   q=call("discovery","step",j)
   if q["status"]!="paused" or q["segmented_progress"].get("awaiting_local_retry"):return q
  raise AssertionError("unbounded")
 assert end(new())["status"]=="completed";prior=base();before=count("scan_sessions")
 # Actual user pin from complete session: partial preview/retry must not mutate it.
 healthy_id=next(i for data,i in read("select proposed_asset_json,id from discovery_candidates where scan_id=?",prior) if json.loads(data)["path"]=="healthy")
 first_panel=call("discovery","query",json.dumps({"method":"discovery.list","params":{"session_id":prior,"root_id":rid,"filter":{"include_local_labels":True}}}))
 pin={"scan_id":prior,"candidate_id":healthy_id,"kind":"project","independent":False,"expected_revision":first_panel["revision"]}
 pr=call("review","pin-preview",json.dumps(pin));call("review","pin-apply",json.dumps(pin|{"digest":pr["digest"],"confirm":True}))
 pinned=read("select scope_type,scope_value,override_kind,payload_json from user_overrides");assert pinned
 # Positive: OS actually refuses this user; no synthetic status.
 blocked.chmod(0)
 try:
  try:list(blocked.iterdir());raise AssertionError("running as privileged user: not a real denied fixture")
  except PermissionError:pass
  j=new();q=end(j);p=q["segmented_progress"];assert q["status"]=="paused" and p["awaiting_local_retry"]==True,q
  preview=call("discovery","scoped-preview",j);assert preview["available"] and preview["can_register"]==False and preview["owner_unknown"],preview
  names={x["path"] for x in preview["filesystem_only_candidate_preview"]["sample"]};assert "healthy" in names and "denied" not in names,names
  assert p["revalidation"]["coverage_boundaries"]["permission_denied"]==1
  assert base()==prior and count("scan_sessions")==before and count("assets")==0
  fake={"selection":{"session_id":j,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":0},"action":"accept"}
  actual=call("review","preview",json.dumps(fake),ok=False);assert not actual["ok"] and count("assets")==0
  print(json.dumps({"active_paused_partial_preview_task_not_reviewable":True}),flush=True)
  still=call("discovery","retry-local",j,"--confirm");assert still["segmented_progress"]["awaiting_local_retry"] and still["segmented_progress"]["local_retry_no_progress"],still
  assert base()==prior and count("scan_sessions")==before
  blocked.chmod(0o700)
  before_parts=read("select checkpoint_json from tasks where id=?",j)
  old= json.loads(before_parts[0][0])["segmented_private"]["parts"]
  q=call("discovery","retry-local",j,"--confirm");assert q["segmented_progress"]["reason"]=="permission_frontier_reopened",q
  assert q["segmented_progress"]["queued_directories"]==1 and base()==prior
  new_state=json.loads(read("select checkpoint_json from tasks where id=?",j)[0][0])["segmented_private"];assert new_state["cursor"]["pending"][0][0]=="denied"
  kept={x["directory"]:x for x in new_state["parts"]};assert all(kept[x["directory"]]==x for x in old if x["directory"]!=".")
  done=end(j);assert done["status"]=="completed",done
  assert base()!=prior and count("scan_sessions")==before+1 and count("assets")==0
  print(json.dumps({"real_permission_denied":True,"preview_candidates":len(names),"healthy_visible":True,"unknown_owner":True,"only_permission_branch_reopened":True,"unchanged_other_parts":len(old)-1,"formal_after_permission_restored":True,"no_auto_assets":True}),flush=True)
 finally:blocked.chmod(0o700)
 # Explicit exclusion is not a failure and not retried, a cycle is never followed.
 before=count("scan_sessions");prior=base();(r/"loop").symlink_to(r,target_is_directory=True);outside=t/"outside";outside.mkdir();(outside/"secret.txt").write_text("inert");(r/"external").symlink_to(outside,target_is_directory=True)
 exrev=call("root","exclusions",rid)["revision"];call("root","set-exclusions",json.dumps({"root_id":rid,"paths":["ignored"],"expected_revision":exrev,"confirm":True}))
 q=end(new());p=q["segmented_progress"];assert q["status"]=="failed" and p["reason"]=="scoped_boundary_preview",q
 j=q["task_id"];preview=call("discovery","scoped-preview",j)
 boundaries={x["relative_path"]:(x["status"],x["reason"]) for x in preview["local_boundaries"]}
 assert boundaries["ignored"]==("excluded","explicit_user_exclusion") and boundaries["loop"]==("skipped","symlink_or_reparse") and boundaries["external"]==("skipped","symlink_or_reparse"),boundaries
 names={x["path"] for x in preview["filesystem_only_candidate_preview"]["sample"]};assert "healthy" in names and "ignored" not in names and all("secret" not in x for x in names)
 assert preview["can_register"]==False and preview["owner_unknown"]
 assert base()==prior and count("scan_sessions")==before and count("assets")==0
 assert not q["segmented_progress"].get("awaiting_local_retry")
 print(json.dumps({"explicit_exclusion_separate":True,"cycle_and_outside_link_nonfollowed":True,"provisional_healthy_visible":True,"old_baseline":True,"no_registration":True,"unknown_owner_cross_scope":True}),flush=True)
 # Cancel after denied preview, and root unavailable: no new formal result.
 blocked.chmod(0)
 try:
  j=new();q=end(j);assert q["segmented_progress"]["awaiting_local_retry"];assert call("discovery","cancel",j)["status"]=="canceled";assert not call("discovery","scoped-preview",j)["available"]
  j=new();q=call("discovery","step",j);r.rename(t/"offline");q=end(j);assert q["status"]=="failed" and base()==prior,q;(t/"offline").rename(r)
  assert count("scan_sessions")==before and count("assets")==0
  print(json.dumps({"cancel_hides_preview":True,"root_offline_no_publish":True,"old_baseline_retained":True}),flush=True)
 finally:blocked.chmod(0o700)
 # No partial task/session can be used as a formal review selector. Explicit fresh
 # complete child scope then real review digest/confirmation is separate action.
 fake={"selection":{"session_id":j,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":0},"action":"accept"}
 rejected=call("review","preview",json.dumps(fake),ok=False);assert not rejected["ok"]
 child=r/"healthy-scope";child.mkdir();pj=child/"Independent-tool";pj.mkdir();(pj/"pyproject.toml").write_text("[project]\nname='independent'");(pj/"server.py").write_text("# inert")
 crid=call("root","add",child,"--depth","4")["root_id"]
 cjob=call("discovery","prepare",crid,"--confirm")["task_id"]
 full=call("discovery","run",cjob);assert full["status"]=="completed",full
 sid=full["results"][0]["session_id"];assert full["results"][0]["staging"]["baseline_advanced"] and count("assets")==0
 filt={"kind":"project","include_local_labels":True}
 panel=call("discovery","query",json.dumps({"method":"discovery.list","params":{"session_id":sid,"root_id":crid,"filter":filt}}));assert panel["total_matches"]==1,panel
 selection={"session_id":sid,"root_id":crid,"filter":filt,"expected_revision":panel["revision"]}
 intent={"selection":selection,"action":"accept"}
 plan=call("review","preview",json.dumps(intent));assert plan["eligible_before_disk_check"]==1 and count("assets")==0
 apply=call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":False}),ok=False);assert not apply["ok"] and count("assets")==0
 result=call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":True}));assert len(result["succeeded"])==1 and count("assets")==1 and base()==prior,result
 print(json.dumps({"partial_task_not_reviewable":True,"separate_healthy_scope_fully_scanned":True,"manual_confirmation_required":True,"only_one_manually_registered":True,"parent_old_baseline_preserved":True}),flush=True)

 # Existing registered asset and original lock remain untouched through a new mixed partial root scan.
 asset_snapshot=read("select * from assets");lock_snapshot=read("select scope_type,scope_value,override_kind,payload_json from user_overrides")
 assert lock_snapshot==pinned
 blocked.chmod(0)
 try:
  q=end(new());assert q["segmented_progress"]["awaiting_local_retry"],q
  assert read("select * from assets")==asset_snapshot and read("select scope_type,scope_value,override_kind,payload_json from user_overrides")==lock_snapshot
  assert base()==prior
  call("discovery","cancel",q["task_id"])
 finally:blocked.chmod(0o700)
 print(json.dumps({"real_manual_lock_survives":True,"existing_asset_unchanged_through_partial":True}),flush=True)

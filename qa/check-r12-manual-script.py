import tempfile,sys,json,hashlib
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(f):
 try:f()
 except ValueError:return True
 return False
out=[]
for layout in ('en','zh'):
 with tempfile.TemporaryDirectory(prefix="pd-r12-") as t:
  base=Path(t);r,f=b.exact_case(None,generate,base,layout,12,"fresh");n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  expect=f.expect;script=next(x["path"] for x in expect["main"] if x["kind"]=="script");path=r/script
  projects={x["path"] for x in expect["main"] if x["kind"]=="project"};config=expect["checks"]["must_not_main"][0]
  s,rows,cov,panel=n.cycle(rid);sid=s["session_id"]
  assert {x["path"] for x in rows if x["tier"]=="auto_recommended"}==projects and all(not list((r/x).rglob("*.exe")) for x in projects)
  assert n.query("select count(*) from assets")==[(0,)]
  excluded=n.formal("discovery.exclusions",{"session_id":sid,"root_id":rid,"include_local_labels":True,"page":1,"page_size":100})
  assert any(x["relative_path"]==config and x["status"]=="excluded_log" and x["reason"] in ("configuration_without_project_evidence","no_positive_rule") for x in excluded["items"]),excluded
  targets=n.call("review","pin-targets",json.dumps({"scan_id":sid,"query":path.name,"page":0,"include_local_labels":True}))
  assert any(x["relative_path"]==script for x in targets["items"]) and {x["path"] for x in rows}==projects
  args={"display_name":path.name,"kind":"cli_tool","delivery_form":"single_file","root_path":str(path),"entrypoint":str(path)}
  def preview():return n.call("asset","manual-preview",json.dumps(args))
  def apply(p,confirm):return n.call("asset","create-manual",json.dumps(args|{"expected_revision":p["expected_revision"],"digest":p["digest"],"confirm":confirm}))
  def undo(a,confirm):return n.call("review","undo",json.dumps({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":confirm}))
  p=preview();assert p["entrypoint_kind"]=="script" and p["new_assets"]==1 and p["launch_locked"]
  assert reject(lambda:apply(p,False)) and reject(lambda:apply(p|{"digest":"0"*64},True)) and n.query("select count(*) from assets")==[(0,)]
  a=apply(p,True);assert n.query("select count(*) from assets")==[(1,)] and reject(lambda:apply(p,True)) and reject(lambda:undo(a,False))
  assert undo(a,True)["restored_manual_assets"]==1 and n.query("select count(*) from assets")==[(0,)] and path.exists()
  a=apply(preview(),True);assert reject(preview)
  st=n.query("SELECT a.id,a.kind,d.id,d.delivery_form,d.root_path,d.source_origin_json,d.health_status,e.id,e.kind,e.program_path,e.requires_review,e.created_by,e.env_id FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.id=?",(a["asset_id"],))
  assert len(st)==1;v=st[0];assert v[1]=="cli_tool" and v[3]=="single_file" and v[4]==str(path) and v[6]=="unknown" and v[8:]==("script",str(path),1,"user",None),v
  src=json.loads(v[5]);assert src["file_identity"]["file_id"]==format(path.stat().st_ino,"x") and src["observed_bytes_sha256"]==hashlib.sha256(path.read_bytes()).hexdigest() and src["source_session_id"]==sid and src["explicit_user_confirmation"] and not src["runtime_verified"]
  # Confirm the two independent project candidates, no config, no automatic script.
  rev=n.call("health")["global_revision"];intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":rev},"action":"accept"}
  plan=n.call("review","preview",json.dumps(intent));assert plan["eligible_before_disk_check"]==2
  n.call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":True}));assert n.call("search")["total_assets"]==3 and reject(lambda:undo(a,True))
  assert {v[0] for v in n.query("select root_path from deployments")}=={str(r/x) for x in projects|{script}}
  s2,rows2,_,_=n.cycle(rid);sid2=s2["session_id"];assert sid2!=sid and n.call("search")["total_assets"]==3
  later=n.query("SELECT a.id,a.kind,d.id,d.delivery_form,d.root_path,d.source_origin_json,d.health_status,e.id,e.kind,e.program_path,e.requires_review,e.created_by,e.env_id FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.id=?",(a["asset_id"],))
  assert later==st and reject(preview) and {x["path"] for x in rows2 if x["tier"]=="auto_recommended"}==projects
  assert n.query("select count(*) from operation_journal where operation_type='assets.create_manual'")==[(2,)]
  out.append({"layout":layout,"original_exact":True,"independent_no_exe_projects":2,"orphan_config_low_confidence_logged":True,"explicit_script_asset":1,"formal_schema_kind":"cli_tool","delivery_form":"single_file","formal_entrypoint_kind":"script","entrypoint_locked":True,"three_assets_after_explicit_confirm":True,"old_registration_preserved_next_actual_scan":True,"undo_replay_duplicate_rejected":True,"script_not_executed":True})
print(json.dumps({"passed":len(out),"cases":out},ensure_ascii=False,indent=2))

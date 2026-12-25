"""Read-only cleanup advice: actual three distinct cloud mount volume IDs with
small self-created registered fixtures; NOT Windows C/E/G or a positive 5GB AT.
No deletion, transfer, cleanup token or executor invoked."""
import contextlib,importlib.util,json,os,sqlite3,sys,tempfile,hashlib
from pathlib import Path
spec=importlib.util.spec_from_file_location("pt",Path(__file__).with_name("check-v105-protection.py"));pt=importlib.util.module_from_spec(spec);spec.loader.exec_module(pt);sp=pt.sp
j=sp.j
def all_tables(n):
 names=n.sql("select name from sqlite_master where type='table' and name not like 'sqlite_%' order by name")
 return {name:sorted(n.sql('select * from "'+name.replace('"','""')+'"'),key=repr) for name, in names}
def add_project(n,root,layout,name,bytes_count):
 d=root/(name if layout=="en" else {"cache":"缓存 实验","work":"资料 工程","model":"模型 资源"}[name]);d.mkdir()
 (d/"pyproject.toml").write_text('[project]\nname="'+name+'"\n');(d/"server.py").write_text("# inert\n")
 payload=d/(name+".data");payload.write_bytes(b"X"*bytes_count)
 rid=n.call("root","add",root,"--depth","32")["root_id"];sc=n.call("discovery","scan",rid,"--confirm");sid=sc["session_id"];items=n.page(rid,sid,size=100)["items"];assert len(items)==1,items
 sel={"session_id":sid,"root_id":rid,"expected_revision":n.rev(),"filter":{"include_local_labels":True,"review_state":"open"},"include_ids":[items[0]["id"]],"manual_across_filter":True}
 assert len(sp.m.apply(n,sel,sp.m.preview(n,sel))["succeeded"])==1
 match=n.sql("select asset_id,id,root_path,volume_id from deployments where canonical_path=?",(d.as_posix(),));assert len(match)==1,match
 return (*match[0],d,payload,sid,rid)
def selection(t,paths):return {"task_id":t["task_id"],"inventory_digest":t["result"]["file_inventory"]["inventory_digest"],"paths":paths}
def assert_no_effect(n,before,rev):assert all_tables(n)==before and n.rev()==rev
def reject(n,q):
 r=n.invoke("cleanup","advice",j(q));assert not r["ok"],r;return r["error"]["code"]
def case(exe,workspace,layout):
 with contextlib.ExitStack() as stack:
  a=Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="pd-v106-main-")))
  b=Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="pd-v106-other-",dir="/dev/shm")))
  c=Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="pd-v106-third-",dir=workspace)))
  assert len({v.stat().st_dev for v in (a,b,c)})==3
  n=sp.m.Driver(exe,a);root=a/"scope";root.mkdir()
  aa,ad,ap,av,dr,af,asc,ar=add_project(n,root,layout,"cache",5)
  ba,bd,bp,bv,br,bf,bsc,brt=add_project(n,b,layout,"work",60)
  ca,cd,cp,cv,cr,cf,csc,crt=add_project(n,c,layout,"model",20)
  assert len({av,bv,cv})==3
  # Actual 2 inside links + one external. User explicitly marks one as output
  # using production V105; do not infer CACHE from filename.
  os.link(af,dr/"alias.data");os.link(af,a/"outside.data")
  t=pt.analyze(n,ad,ap,"cache.data");q=pt.req(n,t,["cache.data"]);mark=pt.apply(n,q,pt.preview(n,q));assert mark["changed_path_rows"]==2
  # GIVEN historical classifications only for *negative* evidence: a cache
  # label does NOT prove rebuildability; external_ref path is protected;
  # an existing protected resource physical key is never a clearance.
  u=pt.analyze(n,bd,bp,"work.data");v=pt.analyze(n,cd,cp,"model.data")
  work_id=u["result"]["file_inventory"]["items"][0]["file_index"]
  model_id=v["result"]["file_inventory"]["items"][0]["file_index"]
  with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as db:
   db.execute("insert into deployment_files(id,deployment_id,volume_id,file_index,relative_path,size_bytes,category,is_user_protected,link_count) values('historical-cache-label',?,?,?,?,?,'cache',0,1)",(bd,bv,work_id,"work.data",60))
   db.execute("insert into kb_attachments values('synthetic-ref',?,'model.data','external_ref',?,20,datetime('now'))",(hashlib.sha256(b"X"*20).hexdigest(),cf.as_posix()))
   db.execute("insert into shared_resources(id,name,resource_type,canonical_path,volume_id,file_size_bytes,protection_level,origin_type,created_at,updated_at) values('training-key','synthetic historical key','model',?,?,20,'user_trained','user_trained',datetime('now'),datetime('now'))",(cf.as_posix(),cv))
   # identity from actual registered root and actual file observation, but
   # row is a test Given to prove the negative guard, not recognition.
   root_fileid=db.execute("select root_dir_file_id from deployments where id=?",(cd,)).fetchone()[0]
   db.execute("insert into resource_file_identities values('training-key',?,?,?,?,?,20,1)",(cv,model_id,crt,root_fileid,csc))
   db.execute("update catalog_meta set global_revision=global_revision+1");db.commit()
  t=pt.analyze(n,ad,ap,".data");u=pt.analyze(n,bd,bp,"work.data");v=pt.analyze(n,cd,cp,"model.data")
  choices=n.call("cleanup","volumes");assert len(choices["items"])==3 and choices["free_space_verified"] is False
  args={"target_volume_id":av,"mode":"recycle_bin","targets":[selection(t,["alias.data","cache.data"]),selection(u,["work.data"]),selection(v,["model.data"])],"expected_revision":n.rev()}
  before=all_tables(n);rev=n.rev()
  result=n.call("cleanup","advice",j(args));assert result["read_only_advice"] and result["official_plan"] is False and result["confirm_token"] is None and result["execution_available"] is False
  assert result["target_selected_linked_logical_bytes"]==5 and result["other_selected_linked_logical_bytes"]==80 and result["target_projected_net_bytes"]==0 and result["eligible_targets"]==0
  groups={x["volume_id"]:x for x in result["items"]};assert len(groups)==3 and groups[av]["actual_link_count"]==3 and groups[av]["selected_distinct_path_spellings"]==2 and groups[av]["reclaimable_contribution_if_links_remain"]==0
  assert "historical_output_protection_key" in groups[av]["risk_reasons"] and "other_hardlinks_remain" in groups[av]["risk_reasons"]
  assert "cache_label_not_rebuildability_evidence" in groups[bv]["risk_reasons"] and "registered_external_attachment_path" in groups[cv]["risk_reasons"] and "historical_protected_resource_key" in groups[cv]["risk_reasons"]
  assert all(x["eligible"] is False for x in groups.values());assert_no_effect(n,before,rev)
  # Same-volume isolation and cross-volume hypothetical net semantics.
  only={**args,"targets":[args["targets"][0]]}
  q=n.call("cleanup","advice",j({**only,"mode":"quarantine","quarantine_volume_id":av}));assert q["target_projected_net_bytes"]==0
  q=n.call("cleanup","advice",j({**only,"mode":"quarantine","quarantine_volume_id":bv}));assert q["target_projected_net_bytes"] is None and q["target_currently_actionable_net_bytes"]==0
  incoming=n.call("cleanup","advice",j({**only,"target_volume_id":bv,"mode":"quarantine","quarantine_volume_id":bv}));assert incoming["target_projected_net_bytes"] is None and incoming["target_selected_linked_logical_bytes"]==0
  unrelated=n.call("cleanup","advice",j({**only,"target_volume_id":cv,"mode":"quarantine","quarantine_volume_id":bv}));assert unrelated["target_projected_net_bytes"]==0 and unrelated["target_selected_linked_logical_bytes"]==0
  assert_no_effect(n,before,rev)
  negatives=[reject(n,{**args,"target_volume_id":"C:"}),reject(n,{**args,"mode":"permanent"}),reject(n,{**args,"mode":"official_uninstall"}),reject(n,{**args,"expected_revision":rev-1}),reject(n,{**args,"targets":[{**args["targets"][0],"paths":["../outside.data"]}]}),reject(n,{**args,"targets":[{**args["targets"][0],"inventory_digest":"0"*64}]}),reject(n,{**args,"targets":[args["targets"][0],args["targets"][0]]}),reject(n,{**args,"mode":"quarantine","quarantine_volume_id":"unregistered"})]
  # No production preview/token or executor route: fail closed even on explicit request.
  assert not n.invoke("cleanup","apply","pretend-token")["ok"]
  assert not n.invoke("cleanup","preview",j(args))["ok"];assert_no_effect(n,before,rev)
  # Current same path but changed physical object. Prior digest and chosen path stale.
  af.rename(dr/"old-cache.data");af.write_bytes(b"X"*5)
  negatives.append(reject(n,args));assert_no_effect(n,before,rev)
  assert af.exists() and (dr/"old-cache.data").exists() and bf.exists() and cf.exists()
  return {"layout":layout,"actual_distinct_mount_volumes":[av,bv,cv],"small_actual_logical_sizes":[5,60,20],"target_selected_linked":5,"other_selected_linked":80,"projected_same_volume_net":0,"target_cross_outgoing_unknown":True,"target_cross_incoming_unknown":True,"unrelated_target_zero":True,"actual_hardlink_dedup_and_external_zero":True,"protected_and_cache_label_and_external_ref_and_resource_blocked":True,"negatives":negatives,"zero_tokens_or_catalog_changes":True,"no_executor":True,"files_retained":True,"at_spc02_positive_5GB_not_verified":True}
if __name__=="__main__":
 exe=Path(sys.argv[1]).absolute();workspace=Path(sys.argv[2]).absolute()
 for l in ("en","zh"):print(j(case(exe,workspace,l)),flush=True)

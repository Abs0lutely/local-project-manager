"""Actual V90 CLI + SQLite; explicit metadata-only relations, no candidate launch.
Only synthetic directories created by this driver are changed."""
import argparse,importlib.util,json,os,shutil,struct,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location("driver",Path(__file__).with_name("check-at-lib-02.py"));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
j=m.j
def edges(n):return n.sql("select id,source_asset_id,target_asset_id,relation_type,link_mechanism,evidence_json,created_by,created_at from asset_relations order by id")
def protected(n):return {t:n.rows(t) for t in ("assets","deployments","entrypoints","user_overrides","environments","shared_resources","asset_relations")}
def command(n,cmd,p):return n.call("asset",cmd,j(p))
def fail(n,cmd,p,code=None):
 r=n.invoke("asset",cmd,j(p));assert not r["ok"] and (not code or r["error"]["code"]==code),(cmd,p,r);return r["error"]["code"]
def choices(n,aid=None,query=""):
 return command(n,"shared-dependency-choices",{"asset_id":aid,"query":query,"page":1})
def select(n,aid,root=None):
 q=choices(n,aid);opts=[v for v in q["items"] if root is None or v["selection"]["root_id"]==root]
 assert len(opts)==1,(aid,q,n.call("asset","show",aid))
 return opts[0]["selection"]
def args(n,src,dst):return {"action":"mark_shared_dependency","source":src,"target":dst,"expected_revision":n.rev()}
def preview(n,p):return command(n,"relation-preview",p)
def apply(n,p,v):return command(n,"adjust-relation",p|{"digest":v["digest"],"confirm":True})
def undo(n,v):return n.call("review","undo",j({"batch_id":v["batch_id"],"expected_revision":v["global_revision"],"confirm":True}))
def remove(n,id):return {"action":"remove_shared_dependency","relation_id":id,"expected_revision":n.rev()}
def scan(n,r):return n.call("discovery","scan",r,"--confirm")
def fixture(exe,base,layout):
 n=m.Driver(exe,base);marker=base/"UNEXPECTED_EXECUTION"
 names={"a":"Video work" if layout=="en" else "视频 工程","b":"Audio work" if layout=="en" else "声音 工程","t":"Shared tool" if layout=="en" else "共享 工具","copy":"Other copy" if layout=="en" else "独立 副本"}
 paths={};roots={};rids={};sids={};ids={}
 inert="from pathlib import Path\nPath("+repr(str(marker))+").write_text('unexpected')\n"
 for k in ("a","b"):
  root=base/("scope "+k if layout=="en" else "范围 "+k);root.mkdir();project=root/names[k];project.mkdir();paths[k]=project;roots[k]=root
  (project/"pyproject.toml").write_text('[project]\nname="inert"\nversion="1.0.0"\n');(project/"server.py").write_text(inert);(project/"requirements.txt").write_text("# inert fixture\n");(project/"README.md").write_text("Run `python server.py` to start this local service.\n")
  if k=="a":
   private=project/"tools"/"private-helper.exe";private.parent.mkdir();stub=bytearray(128);stub[:2]=b"MZ";struct.pack_into("<I",stub,60,88);stub[88:92]=b"PE\0\0";private.write_bytes(stub+b"\nFICTIONAL NON-EXECUTABLE TEST STUB\n")
  rid=n.call("root","add",root,"--depth","32")["root_id"];rids[k]=rid;sc=scan(n,rid);sid=sc["session_id"];sids[k]=sid;assert sc["staging"]["baseline_advanced"]
  p={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":n.rev()},"action":"accept"}
  v=n.call("review","preview",j(p));a=n.call("review","apply",j(p|{"digest":v["digest"],"confirm":True}));assert len(a["succeeded"])==1,a;ids[k]=a["succeeded"][0]["asset_id"]
 pool=base/("independent pool" if layout=="en" else "独立 工具池");pool.mkdir();roots["t"]=roots["copy"]=pool
 for k in ("t","copy"):
  dest=pool/names[k];dest.mkdir();f=dest/"helper.py";f.write_text(inert);paths[k]=f
 rid=n.call("root","add",pool,"--depth","32")["root_id"];sc=scan(n,rid);assert sc["staging"]["baseline_advanced"]
 for k in ("t","copy"):
  sids[k]=sc["session_id"];rids[k]=rid;p={"display_name":names[k],"kind":"cli_tool","delivery_form":"single_file","root_path":str(paths[k]),"entrypoint":str(paths[k])}
  v=command(n,"manual-preview",p);a=command(n,"create-manual",p|{"expected_revision":v["expected_revision"],"digest":v["digest"],"confirm":True});ids[k]=a["asset_id"]
 # Explicitly record a private bundled component (actual V76 formal transaction).
 d=n.sql("select id from deployments where asset_id=?",[ids["a"]])[0][0]
 ca={"action":"mark_bundled","scan_id":sids["a"],"relative_path":private.relative_to(roots["a"]).as_posix(),"parent_asset_id":ids["a"],"parent_deployment_id":d}
 v=preview(n,ca);pa=apply(n,ca|{"expected_revision":v["expected_revision"]},v);ids["private"]=pa["child_asset_id"];paths["private"]=private;rids["private"]=rids["a"];sids["private"]=sids["a"]
 assert n.call("search")["total_assets"]==4 and len(edges(n))==1
 assert n.sql("select count(*) from entrypoints where requires_review=1")==[(5,)],n.rows("entrypoints")
 return n,paths,rids,sids,ids,marker
def run(exe,base,layout):
 n,paths,rids,sids,ids,marker=fixture(exe,base,layout); original=protected(n);original_edges=edges(n);locked={k:select(n,ids[k],rids[k]) for k in ("a","b","t","copy")}
 assert paths["t"].read_bytes()==paths["copy"].read_bytes() and paths["t"].stat().st_ino!=paths["copy"].stat().st_ino
 assert choices(n,ids["private"])["items"]==[]
 private_sel={"asset_id":ids["private"],"deployment_id":n.sql("select id from deployments where asset_id=?",[ids["private"]])[0][0],"entrypoint_id":n.sql("select e.id from entrypoints e join deployments d on d.id=e.deployment_id where d.asset_id=?",[ids["private"]])[0][0],"root_id":rids["private"],"session_id":sids["private"]}
 p=args(n,locked["a"],locked["t"]);v=preview(n,p);assert v["source"]["scope"]["root_id"]==rids["a"] and v["target"]["scope"]["root_id"]==rids["t"] and v["ownership"] is False and v["runtime_verified"] is False
 negatives=[
 (p|{"target":locked["a"]},"ERR_DEPENDENCY_CONFLICT"),(p|{"target":private_sel},"ERR_DEPENDENCY_CONFLICT"),
 (p|{"target":locked["t"]|{"asset_id":ids["copy"]}},"ERR_VALIDATION"),
 (p|{"target":locked["t"]|{"entrypoint_id":locked["copy"]["entrypoint_id"]}},"ERR_VALIDATION"),
 (p|{"target":locked["t"]|{"root_id":rids["a"],"session_id":sids["a"]}},"ERR_DEPENDENCY_SCOPE_UNKNOWN"),
 (p|{"target":locked["t"]|{"session_id":"fake-id"}},"ERR_DEPENDENCY_SCOPE_UNKNOWN"),
 (p|{"expected_revision":n.rev()-1},"ERR_STALE_REVISION"),
 (p|{"target":locked["t"]|{"physical_id":"fake"}},"ERR_VALIDATION")]
 for x,c in negatives:fail(n,"relation-preview",x,c)
 fail(n,"adjust-relation",p|{"digest":v["digest"],"confirm":False},"ERR_CONFIRM_REQUIRED")
 fail(n,"adjust-relation",p|{"digest":"0"*64,"confirm":True},"ERR_STALE_REVISION")
 # Actual manual classification precedence: conflict pin is untouched and
 # incompatible; exact independent lock is permitted but never overwritten.
 pinbase={"scan_id":sids["t"],"query":"helper.py","page":0,"include_local_labels":True}
 row=next(x for x in n.call("review","pin-targets",j(pinbase))["items"] if x["relative_path"]==paths["t"].relative_to(paths["t"].parents[1]).as_posix())
 def pin(kind,independent):
  z={"scan_id":sids["t"],"candidate_id":row["candidate_id"],"kind":kind,"independent":independent,"expected_revision":n.rev()}
  q=n.call("review","pin-preview",j(z));return n.call("review","pin-apply",j(z|{"digest":q["digest"],"confirm":True}))
 denied=pin("component",False);frozen=n.rows("user_overrides")
 fail(n,"relation-preview",args(n,locked["a"],locked["t"]),"ERR_DEPENDENCY_CONFLICT");assert n.rows("user_overrides")==frozen;undo(n,denied)
 allowed=pin("cli_tool",True);frozen=n.rows("user_overrides");q=args(n,locked["a"],locked["t"]);w=preview(n,q);assert len(w["target"]["scope"]["classification_locks"])==1
 # Preview is read-only; original pin remains exact. Undo just the pin.
 assert n.rows("user_overrides")==frozen;undo(n,allowed)
 p=args(n,locked["a"],locked["t"]);v=preview(n,p)
 # Exact same-byte new object between preview and confirm; no write.
 hold=base/"holding";paths["t"].rename(hold);shutil.copy2(hold,paths["t"])
 fail(n,"adjust-relation",p|{"digest":v["digest"],"confirm":True},"ERR_DEPENDENCY_IDENTITY_CHANGED")
 paths["t"].unlink();hold.rename(paths["t"])
 assert protected(n)==original
 # Originally NULL source entry ID: use current exact scan observation only,
 # and reject a real same-byte replacement before commit.
 source=paths["a"]/"server.py";source_hold=base/"source-hold.py";source.rename(source_hold);shutil.copy2(source_hold,source)
 fail(n,"adjust-relation",p|{"digest":v["digest"],"confirm":True},"ERR_DEPENDENCY_IDENTITY_CHANGED")
 source.unlink();source_hold.rename(source)
 assert protected(n)==original
 first=apply(n,p,v);assert len(edges(n))==2
 undo(n,first);assert protected(n)==original
 first=apply(n,args(n,locked["a"],locked["t"]),preview(n,args(n,locked["a"],locked["t"])))
 p2=args(n,locked["b"],locked["t"]);second=apply(n,p2,preview(n,p2))
 assert n.call("search")["total_assets"]==4 and len(edges(n))==3
 assert {r[1:3] for r in edges(n) if r[3]=="shared_dependency"}=={(ids["a"],ids["t"]),(ids["b"],ids["t"])}
 for r in edges(n):
  if r[3]!="shared_dependency":continue
  e=json.loads(r[5]);assert e["format"]=="explicit_shared_dependency_v90" and e["basis"]=="explicit_user_confirmation" and not e["exclusive_owner"] and not e["runtime_verified"]
  assert e["source"]["scope"]["root_id"]!=e["target"]["scope"]["root_id"]
  assert e["source"]["entry_identity_basis"]=="scope_observed_locked_project" and n.sql("select target_file_id,requires_review from entrypoints where id=?",[e["source"]["entrypoint_id"]])==[(None,1)]
  if os.name!="nt":assert e["source"]["entry_identity"]["file_id"]==format(Path(e["source"]["entry_path"]).stat().st_ino,"x")
  assert e["target"]["deployment_identity"]["file_id"]==n.sql("select root_dir_file_id from deployments where id=?",[e["target"]["deployment_id"]])[0][0]
 assert n.call("asset","show",ids["copy"])["shared_dependencies"]==[]
 assert {x["source_asset_id"] for x in n.call("asset","show",ids["t"])["shared_dependencies"]}=={ids["a"],ids["b"]}
 assert n.call("asset","show",ids["a"])["shared_dependencies"][0]["target_asset_id"]==ids["t"]
 fail(n,"relation-preview",args(n,locked["a"],locked["t"]),"ERR_DEPENDENCY_CONFLICT")
 old=n.invoke("review","undo",j({"batch_id":first["batch_id"],"expected_revision":first["global_revision"],"confirm":True}));assert not old["ok"] and old["error"]["code"]=="ERR_STALE_REVISION"
 # Explicit removal of older edge, while the second consumer and private bundle stay.
 p=remove(n,first["relation_id"]);v=preview(n,p);x=apply(n,p,v);assert len(edges(n))==2 and any(r[0]==second["relation_id"] for r in edges(n))
 undo(n,x);assert len(edges(n))==3
 p=remove(n,first["relation_id"]);x=apply(n,p,preview(n,p));asset=n.call("asset","show",ids["a"]);n.call("asset","edit",ids["a"],asset["revision"],j({"quick_note":"Keep this newer user note"}))
 y=n.invoke("review","undo",j({"batch_id":x["batch_id"],"expected_revision":x["global_revision"],"confirm":True}));assert not y["ok"] and y["error"]["code"]=="ERR_STALE_REVISION"
 assert n.call("asset","show",ids["a"])["quick_note"]=="Keep this newer user note" and any(r[0]==second["relation_id"] for r in edges(n))
 p=args(n,locked["a"],locked["t"]);first=apply(n,p,preview(n,p));before=edges(n)
 # New true scans retain exact records and show rechecked same identities.
 for r in {rids["a"],rids["b"],rids["t"]}:scan(n,r)
 assert edges(n)==before
 states=n.call("asset","show",ids["t"])["shared_dependencies"];assert len(states)==2 and all(r["source_state"]==r["target_state"]=="identity_rechecked" for r in states),states
 # Actual unavailable selected root (own synthetic directory renamed out
 # of the saved location). Not a real Windows volume-unplug test.
 unavailable=base/"temporarily-unavailable-pool";pool=paths["t"].parents[1];pool.rename(unavailable)
 try:
  assert all(r["target_state"]=="unknown_current_scope" for r in n.call("asset","show",ids["t"])["shared_dependencies"])
  p=args(n,select(n,ids["b"],rids["b"]),select(n,ids["copy"],rids["copy"]));fail(n,"relation-preview",p,"ERR_DEPENDENCY_SCOPE_UNKNOWN")
  assert edges(n)==before
 finally:unavailable.rename(pool)
 assert all(r["target_state"]=="identity_rechecked" for r in n.call("asset","show",ids["t"])["shared_dependencies"])
 # Independent incomplete coverage; no deletion or auto-expansion. Real set-exclusions + actual scan.
 ex={"root_id":rids["t"],"paths":[paths["t"].parent.name],"expected_revision":n.rev(),"confirm":True}
 n.call("root","set-exclusions",j(ex));scan(n,rids["t"]);assert edges(n)==before
 states=n.call("asset","show",ids["t"])["shared_dependencies"];assert all(r["target_state"]=="unknown_current_scope" for r in states),states
 assert choices(n,ids["t"])["items"]==[]
 n.call("root","set-exclusions",j(ex|{"paths":[],"expected_revision":n.rev()}));scan(n,rids["t"])
 # Real source-entry replacement after rescan: registration observation is contrary evidence.
 source=paths["a"]/"server.py";source_hold=base/"source-hold.py";source.rename(source_hold);shutil.copy2(source_hold,source);scan(n,rids["a"])
 assert edges(n)==before and choices(n,ids["a"])["items"]==[]
 state=n.call("asset","show",ids["a"])["shared_dependencies"][0];assert state["source_state"]=="requires_review",state
 # Even with another independent target the old known source identity cannot be reused.
 sel=locked["a"]|{"session_id":n.sql("select last_baseline_scan_id from scan_roots where id=?",[rids["a"]])[0][0]}
 fail(n,"relation-preview",args(n,sel,select(n,ids["copy"],rids["copy"])),"ERR_DEPENDENCY_IDENTITY_CHANGED")
 source.unlink();source_hold.rename(source);scan(n,rids["a"])
 # Real path reuse, same bytes, different object, after rescan still historical only.
 paths["t"].rename(hold);shutil.copy2(hold,paths["t"]);scan(n,rids["t"])
 assert edges(n)==before
 states=n.call("asset","show",ids["t"])["shared_dependencies"];assert all(r["target_state"]=="requires_review" for r in states),states
 assert not marker.exists() and not n.sql("select * from runtime_instances") and not n.sql("select * from launch_logs")
 assert not n.sql("pragma foreign_key_check")
 for t in ("deployments","entrypoints","user_overrides","environments","shared_resources"):assert n.rows(t)==original[t],t
 return {"layout":layout,"main_count":4,"two_consumers_one_target":True,"same_bytes_other_physical_independent":True,"private_bundled_remains":True,"actual_cross_scope":True,"identity_rechecked":True,"partial_unknown_history_preserved":True,"replacement_requires_review":True,"historical_null_entry_swap_refused":True,"actual_unavailable_root_unknown":True,"negative_controls":15,"manual_classification_precedence":True,"remove_and_exact_undo":True,"new_note_and_other_consumer_preserved":True,"no_launch_no_disk_mutation_by_app":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);a=p.parse_args();res=[]
 for l in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v90-shared-") as t:res.append(run(a.exe,Path(t),l))
 print(j({"passed":len(res),"cases":res}))

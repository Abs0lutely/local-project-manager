"""Actual segmented scan and V90 production binding negative; no writes except fixtures."""
import argparse,importlib.util,json,tempfile,os,shutil
from pathlib import Path
def module(name):
 p=Path(__file__).with_name(name+".py");s=importlib.util.spec_from_file_location(name,p);m=importlib.util.module_from_spec(s);s.loader.exec_module(m);return m
a=module("check-v91-cache-references");v90=module("check-v90-shared-dependency")
def run(exe,base,layout):
 n,paths,rids,sids,ids,marker=v90.fixture(exe,base,layout)
 # the exact project is already registered through production confirmation.
 p=paths["a"];(p/"package.json").write_text(a.j({"name":"playwright-core","version":"1.61.0"}));(p/"browsers.json").write_text(a.descriptor())
 sids["a"]=a.scan(n,rids["a"])
 cr=base/"cache";(cr/".links").mkdir(parents=True);ds=a.cache(cr,"1013");a.link(cr,str(p));rids["cache"]=n.call("root","add",cr,"--depth","32")["root_id"]
 # actual segmented scanner publishes the same proof
 tid=n.call("discovery","prepare",rids["cache"],"--segmented","--confirm")["task_id"]
 for _ in range(40):
  q=n.call("discovery","step",tid)
  if q["status"]!="paused":break
 assert q["status"]=="completed",q
 sids["cache"]=n.sql("select last_baseline_scan_id from scan_roots where id=?",(rids["cache"],))[0][0]
 req=a.request(n,rids,sids,["a","cache"]);res=n.query("discovery.cache_refs",req);assert len(res["items"])==1,res
 item=res["items"][0];assert item["source_choices"] and not item["target_choices"] and not item["can_confirm"],item
 source=item["source_choices"][0]["selection"];assert source["asset_id"]==ids["a"]
 target=v90.select(n,ids["t"],rids["t"]);before=v90.protected(n);rev=n.rev()
 # physically unrelated registered target cannot carry the proposal even
 # though the independent manual V90 relation is allowed on those same endpoints.
 normal=v90.args(n,source,target);plain=v90.preview(n,normal);assert plain["source"] and plain["target"]
 z=normal|{"cache_proposal":{"scopes":req["scopes"],"proposal_id":item["proposal_id"]}}
 v90.fail(n,"relation-preview",z,"ERR_STALE_REVISION")
 v90.fail(n,"adjust-relation",z|{"digest":plain["digest"],"confirm":True},"ERR_STALE_REVISION")
 v90.fail(n,"relation-preview",z|{"cache_proposal":{"scopes":req["scopes"],"proposal_id":"0"*64}},"ERR_STALE_REVISION")
 assert v90.protected(n)==before and n.rev()==rev
 # Same legal link target outside selected scope is never traversed; an
 # actual symlink index replacing the observed file with other content is denied.
 if os.name!="nt":
  f=cr/".links"/item["index"]["index_sha1"];hold=base/"link-hold";f.rename(hold);f.symlink_to(hold)
  res=n.query("discovery.cache_refs",req);assert len(res["items"])==0 and res["unknown_count"]>=1
  f.unlink();hold.rename(f)
 # Windows exact actual file registration (if tested with independent permission)
 # is a separate positive check, not inferred from Linux.
 if os.name=="nt":
  file=ds/a.PAYLOAD
  # Original V74 explicit pin→formal lock is the production EXE path; no launch.
  z={"scan_id":sids["cache"],"query":a.PAYLOAD,"include_local_labels":True}
  result=n.call("review","pin-targets",a.j(z));entity=next(r for r in result["items"] if r["relative_path"]=="ffmpeg-1013/"+a.PAYLOAD)
  z={"scan_id":sids["cache"],"candidate_id":entity["candidate_id"],"kind":"cli_tool","independent":True,"expected_revision":n.rev()}
  pr=n.call("review","pin-preview",a.j(z));n.call("review","pin-apply",a.j(z|{"digest":pr["digest"],"confirm":True}))
  sids["cache"]=a.scan(n,rids["cache"])
  w={"selection":{"session_id":sids["cache"],"root_id":rids["cache"],"filter":{"kind":"cli_tool","include_local_labels":True},"expected_revision":n.rev()},"action":"accept"}
  pr=n.call("review","preview",a.j(w));ap=n.call("review","apply",a.j(w|{"digest":pr["digest"],"confirm":True}));assert len(ap["succeeded"])==1
  req=a.request(n,rids,sids,["a","cache"]);res=n.query("discovery.cache_refs",req);it=res["items"][0];assert it["can_confirm"],it
  z=v90.args(n,it["source_choices"][0]["selection"],it["target_choices"][0]["selection"])|{"cache_proposal":{"scopes":req["scopes"],"proposal_id":it["proposal_id"]}}
  pr=v90.preview(n,z);assert pr["cache_proposal"]["proposal_id"]==it["proposal_id"];ap=v90.apply(n,z,pr)
  row=next(json.loads(r[5]) for r in v90.edges(n) if r[3]=="shared_dependency");assert row["declared_cache_reference"]["proposal_id"]==it["proposal_id"] and row["runtime_verified"] is False
  v90.undo(n,ap)
 assert not marker.exists()
 return {"layout":layout,"segmented_scan_actual":True,"registered_source_candidate":True,"unregistered_target_read_only":True,"unrelated_v90_preview_legal_but_proposal_refused":True,"digest_and_endpoint_swap_rejected":True,"symlink_index_replacement_rejected":os.name!="nt","formal_cache_edge_windows":os.name=="nt","no_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);args=p.parse_args()
 for lay in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v91-safety-") as t:print(a.j(run(args.exe,Path(t),lay)),flush=True)

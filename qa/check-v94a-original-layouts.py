"""Original frozen R05/R06/R10 genuine fixture/ledger paths: browse read-only."""
from pathlib import Path
import sys,tempfile,json
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def browse(n,**p):return n.call("asset","browse-locations",j(p))
def snapshot(n):
 return {t:n.query(f"select * from {t} order by rowid") for t in ("assets","deployments","entrypoints","asset_relations","shared_resources","environments","catalog_meta","tasks","scan_sessions","review_batches")}
out=[]
for layout in ("en","zh"):
 for case in (5,6,10):
  with tempfile.TemporaryDirectory(prefix="pd-v94a-original-") as tmp:
   base=Path(tmp);root,f=fixture(base,layout,case);n,rid,sid,rows=start(base,root)
   if case==5:
    p=args(n,rid,sid,f);a=apply(n,p,preview(n,p));check(n,root,f,a)
    startcount=1
   elif case==6:
    intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"tier":"auto_recommended","include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
    p=n.call("review","preview",j(intent));assert p["eligible_before_disk_check"]==4
    a=n.call("review","apply",j(intent|{"digest":p["digest"],"confirm":True}));assert len(a["succeeded"])==4
    startcount=4
   else:
    st=n.call("git","scope",j({"root_id":rid,"session_id":sid,"include_local_labels":True}))
    p={"root_id":rid,"session_id":sid,"expected_revision":st["revision"],"action":"register","merge_same_origin":True}
    pr=n.call("git","workspace-preview",j(p));assert pr["deployment_count"]==4 and pr["new_assets"]==2
    a=n.call("git","workspace-apply",j(p|{"confirm":True,"digest":pr["digest"]}));startcount=2
   before=snapshot(n);x=browse(n,directory=str(root));assert x["total_main_assets"]==startcount
   assert n.call("search")["total_assets"]==startcount
   if case==5:
    assert x["total_child_assets"]==4 and x["total_matching_deployments"]==5
    child=next(e["source"] for e in f.expect["relations"] if e["kind"]=="parent_child")
    childview=browse(n,directory=str(root/child));assert childview["total_main_assets"]==0 and childview["total_child_assets"]==1 and childview["items"][0]["is_formal_child"]
   elif case==6:assert x["total_child_assets"]==0 and x["total_matching_deployments"]==4
   else:
    assert x["total_matching_deployments"]==4 and sorted(v["matching_deployment_count"] for v in x["items"])==[1,3]
    group=next(v for v in x["items"] if v["matching_deployment_count"]==3)
    assert len({v["deployment_id"] for v in group["deployments"]})==3
   assert snapshot(n)==before
   out.append({"layout":layout,"original":case,"independent_main_assets":startcount,"formal_child_assets":x["total_child_assets"],"actual_deployments":x["total_matching_deployments"],"unique_asset_navigation":True,"ledger_unchanged":True})
   print(j(out[-1]),flush=True)
print(j({"passed":len(out),"results":out}))

"""Frozen actual R05/R10 plus declared historical archivate/tag preconditions.
No user files, no ownership/entry/deployment changes. Physical repo fixture only."""
from pathlib import Path
import json,sys,tempfile
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def tag_view(n,**p):return n.call("asset","tag-view",j(p))
def tag_apply(n,ids,tag,op="add"):
 p={"assets":[{"asset_id":i,"asset_revision":n.call("asset","show",i)["revision"]} for i in ids],"tag":tag,"operation":op,"expected_revision":n.call("health")["global_revision"]}
 pr=n.call("asset","tag-preview",j(p));r=n.call("asset","tag-apply",j(p|{"confirm":True,"digest":pr["digest"]}));return pr,r
def unchanged(n):
 return {t:n.query(f"select * from {t} order by rowid") for t in ("deployments","entrypoints","asset_relations","environments","shared_resources","git_repos","scan_sessions","tasks")}
out=[]
for layout in ("en","zh"):
 for case in (5,10):
  with tempfile.TemporaryDirectory(prefix="pd-v94b-original-") as tmp:
   base=Path(tmp);root,f=fixture(base,layout,case);n,rid,sid,_=start(base,root)
   label="User group" if layout=="en" else "个人 分组"
   if case==5:
    p=args(n,rid,sid,f);a=apply(n,p,preview(n,p));check(n,root,f,a)
    ids=[r[0] for r in n.query("select target_asset_id from asset_relations where relation_type='parent_child' order by target_asset_id limit 2")]
    main=1;expected_locations=2
   else:
    st=n.call("git","scope",j({"root_id":rid,"session_id":sid,"include_local_labels":True}));p={"root_id":rid,"session_id":sid,"expected_revision":st["revision"],"action":"register","merge_same_origin":True}
    pre=n.call("git","workspace-preview",j(p));assert pre["deployment_count"]==4 and pre["new_assets"]==2
    n.call("git","workspace-apply",j(p|{"confirm":True,"digest":pre["digest"]}))
    ids=[r[0] for r in n.query("select asset_id from deployments group by asset_id having count(*)=3")]
    assert len(ids)==1
    main=2;expected_locations=3
   before=unchanged(n);rows=n.query("select id,tags_json,kind,quick_note,revision from assets order by id");pr,r=tag_apply(n,ids,label)
   assert pr["changed_count"]==len(ids) and pr["affected_registered_deployments"]==expected_locations and r["changed_count"]==len(ids)
   assert unchanged(n)==before and n.call("search")["total_assets"]==main
   v=tag_view(n,tag=label);filtered=n.call("search","--json-filter",j({"tags":[label]}));assert {x["asset_id"] for x in v["items"]}==set(ids)
   if case==5:
    assert v["total_main_assets"]==0 and v["total_child_assets"]==2 and filtered["total_assets"]==1 and filtered["total_child_matches"]==2
    assert all(x["parent_count"]==1 and x["parent_name"] for x in v["items"])
   else:
    assert filtered["total_assets"]==1 and v["total_main_assets"]==1 and v["items"][0]["all_deployment_count"]==3
   assert {row[0] for row in n.query("select id,tags_json from assets where tags_json<>'[]'")}==set(ids)
   n.call("review","undo",j({"batch_id":r["batch_id"],"expected_revision":r["global_revision"],"confirm":True}))
   assert unchanged(n)==before and all(x[1]=="[]" for x in n.query("select id,tags_json from assets"))
   assert n.call("search")["total_assets"]==main
   out.append({"layout":layout,"original":case,"main_count_unchanged":main,"tagged_assets":len(ids),"explicit_deployment_impact":expected_locations,"children_counted_correctly":True,"undo_preserves_formal_relations":True});print(j(out[-1]),flush=True)
print(j({"passed":len(out),"results":out}))

"""Production tag transaction over actually registered inert project paths.
SQLite row-by-row checks, no candidate execution or user directories."""
import importlib.util,json,sys,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("v94a",Path(__file__).with_name("check-v94a-registered-browse.py"));a=importlib.util.module_from_spec(spec);spec.loader.exec_module(a)
def j(x):return json.dumps(x,ensure_ascii=False)
def view(n,**p):return n.call("asset","tag-view",j(p))
def intent(n,ids,tag,op="add"):
 return {"assets":[{"asset_id":i,"asset_revision":n.call("asset","show",i)["revision"]} for i in ids],"tag":tag,"operation":op,"expected_revision":n.rev()}
def preview(n,p):return n.call("asset","tag-preview",j(p))
def apply(n,p,pr,confirm=True):return n.call("asset","tag-apply",j(p|{"digest":pr["digest"],"confirm":confirm}))
def undo(n,r,rev=None):return n.call("review","undo",j({"batch_id":r["batch_id"],"expected_revision":r["global_revision"] if rev is None else rev,"confirm":True}))
def reject(n,*args):return not n.invoke(*args)["ok"]
def snap(n):
 v=a.snapshot(n)
 for t in ("backup_records","restore_points","git_repos","manual_rule_overrides","entry_runtime_intents"):
  if n.sql("select count(*) from sqlite_master where type='table' and name=?",(t,))[0][0]:v[t]=n.sql(f"select * from {t} order by rowid")
 return v
def static(n):
 v=snap(n)
 for t in ("assets","catalog_meta","backup_records","restore_points","review_batches","operation_journal","saved_views"):v.pop(t,None)
 return v
def assets(n):
 names=[r[1] for r in n.sql("pragma table_info(assets)")]
 return {r[0]:dict(zip(names,r)) for r in n.sql("select * from assets order by id")}
def assert_only_tags(old,new,chosen,new_count):
 assert old.keys()==new.keys();changed=[]
 for aid in old:
  a0,a1=old[aid],new[aid]
  if aid in chosen:
   assert {k:v for k,v in a0.items() if k not in ("tags_json","revision","updated_at")}=={k:v for k,v in a1.items() if k not in ("tags_json","revision","updated_at")}
   if a0["tags_json"]!=a1["tags_json"]:
    assert a1["revision"]==a0["revision"]+1;changed.append(aid)
   else:assert a1==a0
  else:assert a1==a0
 assert len(changed)==new_count,(changed,new_count)
 return changed
def run(exe,base,layout):
 n,root,tools,old,app=a.fixture(exe,base,layout)
 first=view(n,page=1,page_size=10);p2=view(n,page=2,page_size=10,expected_revision=first["revision"]);p3=view(n,page=3,page_size=10,expected_revision=first["revision"])
 ids=[first["items"][0]["asset_id"],first["items"][1]["asset_id"],p2["items"][3]["asset_id"],p3["items"][2]["asset_id"]];assert len(set(ids))==4
 tag="Proxy Group" if layout=="en" else "代理工具"
 a0=n.call("asset","show",ids[0]);n.call("asset","edit",ids[0],a0["revision"],j({"tags":["Keep","keep"," Existing ",tag.lower()],"quick_note":"keep-note"}))
 a1=n.call("asset","show",ids[1]);n.call("asset","edit",ids[1],a1["revision"],j({"tags":["Keep","near-"+tag],"quick_note":"other-note"}))
 before=assets(n);assert json.loads(before[ids[0]]["tags_json"])==["Keep","Existing",tag.lower()]
 r0=snap(n);fixed=static(n);p=intent(n,ids,"  "+tag+"  ");pr=preview(n,p)
 assert pr["selected_count"]==4 and pr["changed_count"]==3 and pr["unchanged_count"]==1 and pr["affected_registered_deployments"]==4 and pr["changed_registered_deployments"]==3
 assert snap(n)==r0
 negatives=[p|{"expected_revision":p["expected_revision"]-1},p|{"assets":p["assets"]+[p["assets"][0]]},
 p|{"assets":p["assets"][:-1]+[{"asset_id":"unknown-id","asset_revision":1}]},
 p|{"assets":[dict(p["assets"][0],asset_revision=p["assets"][0]["asset_revision"]+1)]},
 p|{"assets":[]},p|{"assets":[p["assets"][0]]*101},p|{"tag":""},p|{"tag":"x"*49},p|{"tag":"bad\nlabel"},p|{"operation":"replace"},p|{"filter":{"tag":"all"}}]
 for bad in negatives:assert reject(n,"asset","tag-preview",j(bad)),bad
 assert reject(n,"asset","tag-apply",j(p|{"digest":"0"*64,"confirm":True}))
 assert reject(n,"asset","tag-apply",j(p|{"digest":pr["digest"],"confirm":False}))
 assert reject(n,"asset","tag-apply",j(p|{"assets":p["assets"][:-1],"digest":pr["digest"],"confirm":True}))
 assert snap(n)==r0
 done=apply(n,p,pr);assert done["changed_count"]==3 and done["global_revision"]==p["expected_revision"]+1 and done["batch_id"]
 assert static(n)==fixed;assert_only_tags(before,assets(n),ids,3)
 assert n.sql("select count(*) from review_batches where id=?",(done["batch_id"],))==[(1,)]
 assert n.sql("select count(*) from operation_journal where operation_type='assets.tags_apply'")==[(1,)]
 assert n.sql("pragma foreign_key_check")==[]
 assert reject(n,"asset","tag-apply",j(p|{"digest":pr["digest"],"confirm":True}))
 rev=n.rev();p0=intent(n,ids,tag.upper());pr0=preview(n,p0);assert pr0["changed_count"]==0
 same=snap(n);r=apply(n,p0,pr0);assert r["batch_id"] is None and r["global_revision"]==rev and snap(n)==same
 rows=view(n,tag=tag.upper());assert rows["total_assets_in_view"]==4 and rows["total_main_assets"]==4 and {x["asset_id"] for x in rows["items"]}==set(ids)
 hit=n.call("search","--json-filter",j({"tags":[" "+tag.upper()+" "]}));assert hit["total_assets"]==4
 group=next(g for g in view(n,page_size=100)["groups"] if g["tag_key"]==tag.lower());assert group["unique_assets"]==4
 cur=assets(n);u=undo(n,done);assert u["restored_asset_tags"]==3 and static(n)==fixed
 assert_only_tags(cur,assets(n),ids,3)
 assert all(assets(n)[i]["tags_json"]==before[i]["tags_json"] for i in ids)
 assert not n.invoke("review","undo",j({"batch_id":done["batch_id"],"expected_revision":n.rev(),"confirm":True}))["ok"]
 p=intent(n,ids,tag);done2=apply(n,p,preview(n,p))
 pre_save=view(n,tag=tag);sv=n.call("views","save",j({"name":"Personal dynamic group","filter":{"tags":[tag.upper()]},"expected_revision":pre_save["revision"],"confirm":True}))
 assert n.call("search","--json-filter",j({"saved_view_id":sv["id"]}))["total_assets"]==4
 assert any(v["id"]==sv["id"] for v in n.call("views","list")["items"])
 rm=intent(n,[ids[1]],tag.lower(),"remove");v=preview(n,rm);assert v["changed_count"]==1
 old=assets(n);removed=apply(n,rm,v);assert_only_tags(old,assets(n),[ids[1]],1)
 assert n.call("search","--json-filter",j({"saved_view_id":sv["id"]}))["total_assets"]==3
 assert "Keep" in json.loads(assets(n)[ids[1]]["tags_json"]) and "near-"+tag in json.loads(assets(n)[ids[1]]["tags_json"])
 undo(n,removed);assert n.call("search","--json-filter",j({"saved_view_id":sv["id"]}))["total_assets"]==4
 # Removing the last membership removes only the dynamic label group.
 allrm=intent(n,ids,tag,"remove");all_removed=apply(n,allrm,preview(n,allrm));assert all_removed["changed_count"]==4
 assert n.call("search","--json-filter",j({"saved_view_id":sv["id"]}))["total_assets"]==0
 assert not any(g["tag_key"]==tag.lower() for g in view(n,page_size=100)["groups"])
 assert n.call("search")["total_assets"]==27 and static(n)==fixed
 undo(n,all_removed);assert n.call("search","--json-filter",j({"saved_view_id":sv["id"]}))["total_assets"]==4
 rm=intent(n,[ids[1]],tag,"remove");removed=apply(n,rm,preview(n,rm))
 target=n.call("asset","show",ids[1]);n.call("asset","edit",ids[1],target["revision"],j({"quick_note":"new note preserved","tags":["new personal label","Keep"]}))
 later=snap(n)
 assert reject(n,"review","undo",j({"batch_id":removed["batch_id"],"expected_revision":n.rev(),"confirm":True})) and snap(n)==later
 assert n.call("asset","show",ids[1])["quick_note"]=="new note preserved"
 c=n.call("asset","show",ids[2]);n.call("asset","edit",ids[2],c["revision"],j({"tags":[f"tag-{i}" for i in range(32)]}))
 cap=intent(n,[ids[0],ids[2]],"new-capacity")
 beforecap=snap(n);assert reject(n,"asset","tag-preview",j(cap)) and snap(n)==beforecap
 assert reject(n,"asset","tag-apply",j(cap|{"confirm":True,"digest":"0"*64})) and snap(n)==beforecap
 assert static(n)==fixed and n.call("search")["total_assets"]==27
 assert n.call("asset","browse-locations",j({"directory":str(tools)}))["total_main_assets"]==26
 return {"layout":layout,"actual_production_registration":27,"explicit_cross_page_assets":4,"first_add_changed":3,"case_duplicate_unchanged":1,"preview_cancel_zero_writes":True,"invalid_atomic_refused":len(negatives)+3,"idempotent_no_batch":True,"real_review_batch_and_restore":True,"exact_case_normalized_search":True,"saved_view_dynamic_4_3_4":True,"remove_last_membership_group_4_0_4":True,"remove_preserves_other_tags":True,"new_note_and_tag_protect_old_undo":True,"capacity_all_or_zero":True,"unchanged_deployments_entrypoints_relations_environments_resources_tasks_sessions":True,"location_unchanged":True,"no_candidate_execution":True}
if __name__=="__main__":
 exe=Path(sys.argv[1]).absolute()
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v94b-tags-") as t:print(j(run(exe,Path(t),layout)),flush=True)
 print(j({"passed":2}),flush=True)

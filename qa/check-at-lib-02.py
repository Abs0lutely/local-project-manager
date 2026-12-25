"""AT-LIB-02 exact 40 candidates from actual recognition of 25 singly scoped
courses + 15 inert manifest projects. No injected candidates/tiers, no execution."""
import argparse,contextlib,json,shutil,sqlite3,subprocess,tempfile
from pathlib import Path
def j(x):return json.dumps(x,ensure_ascii=False)
class Driver:
 def __init__(self,exe,base):
  self.exe=Path(exe).absolute();self.catalog=base/"catalog";self.catalog.mkdir()
  self.call("init")
 def invoke(self,*a):
  p=subprocess.run([str(self.exe),"--json","--data-dir",str(self.catalog),*map(str,a)],capture_output=True,text=True,timeout=90)
  v=json.loads(p.stdout);assert bool(v["ok"])==(p.returncode==0),(a,p.returncode,v);return v
 def call(self,*a):
  v=self.invoke(*a);assert v["ok"],(a,v);return v["data"]
 def sql(self,q,args=()):
  with contextlib.closing(sqlite3.connect(self.catalog/"catalog.sqlite3")) as c:return c.execute(q,args).fetchall()
 def rows(self,table):return self.sql("select * from "+table+" order by id")
 def rev(self):return self.call("health")["global_revision"]
 def query(self,m,p):
  v=self.call("discovery","query",j({"method":m,"params":p}));return v.get("data",v)
 def reject_query(self,m,p):return self.invoke("discovery","query",j({"method":m,"params":p}))
 def page(self,rid,sid,pg=1,filter=None,size=20):
  return self.query("discovery.list",{"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open"} if filter is None else filter,"page":pg,"page_size":size})
 def candidate_rows(self,sid):
  return {r[0]:r[1:] for r in self.sql("select id, candidate_key,tier,confidence,review_state,target_asset_id,proposed_asset_json,evidence_json,change_type from discovery_candidates where scan_id=? order by id",(sid,))}
def fixture(exe,base,layout):
 n=Driver(exe,base)
 root=base/"scope" if layout=="en" else base/"中文 资料"/"深层 目录";root.mkdir(parents=True)
 marker=base/"UNEXPECTED_EXECUTION"
 for i in range(25):
  parent=root/(f"course-{i:02}" if layout=="en" else f"课程-{i:02}");parent.mkdir()
  (parent/"README.md").write_text("Course syllabus: chapter and exercise.\n",encoding="utf-8")
  child=parent/(f"manual-review-{i:02}" if layout=="en" else f"待审 练习-{i:02}");child.mkdir()
  (child/"exercise.md").write_text("Chapter exercise: draw a vector.\n",encoding="utf-8")
 for i in range(15):
  p=root/(f"recommended-project-{i:02}" if layout=="en" else f"推荐 项目-{i:02}");p.mkdir()
  (p/"pyproject.toml").write_text('[project]\nname="inert"\n')
  (p/"server.py").write_text("from pathlib import Path\nPath("+repr(str(marker))+").write_text('unexpected')\n")
 rid=n.call("root","add",str(root),"--depth","32")["root_id"]
 scan=n.call("discovery","scan",rid,"--confirm");sid=scan["session_id"]
 assert scan["coverage_complete"] and n.sql("select count(*) from assets")==[(0,)]
 pages=[n.page(rid,sid,i) for i in (1,2)]
 assert [len(x["items"]) for x in pages]==[20,20]
 assert all(x["total_matches"]==40 and x["reviewable_matches"]==40 and x["recommended_reviewable"]==15 for x in pages)
 assert [sum(v["tier"]=="auto_recommended" for v in x["items"]) for x in pages]==[0,15]
 assert all(v["kind"]=="project" and v["reviewable"] and v["membership"]=="independent_candidate" for p in pages for v in p["items"])
 manual=pages[0]["items"][0]["id"]; rec={v["id"] for v in pages[1]["items"] if v["tier"]=="auto_recommended"}
 assert len(rec)==15 and manual not in rec
 return n,root,rid,sid,pages,manual,rec,marker
def selection(n,rid,sid,manual,tier=None):
 return {"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True,"review_state":"open",**({"tier":tier} if tier else {})},"expected_revision":n.rev(),"include_ids":[manual],"recommended_union":True,"manual_across_filter":True,"exclude_ids":[]}
def preview(n,s):return n.call("review","preview",j({"selection":s,"action":"accept"}))
def apply(n,s,p,confirm=True,digest=None):
 return n.call("review","apply",j({"selection":s,"action":"accept","digest":p["digest"] if digest is None else digest,"confirm":confirm}))
def undo(n,a):return n.call("review","undo",j({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}))
def expected_paths(n,sid,root,ids):
 return {str(root/json.loads(raw)["path"]).replace("\\","/") for cid,raw in n.sql("select id,proposed_asset_json from discovery_candidates where scan_id=?",(sid,)) if cid in ids}
def assert_after(n,rid,sid,selected,before,root):
 current=n.candidate_rows(sid);assert set(current)==set(before)
 assert {cid for cid,v in current.items() if v[3]=="accepted"}==selected
 assert all(current[cid]==before[cid] for cid in set(before)-selected)
 assert n.sql("select count(*) from assets")==[(len(selected),)]
 assert n.sql("select count(*) from deployments")==[(len(selected),)]
 assert {row[0] for row in n.sql("select canonical_path from deployments")}==expected_paths(n,sid,root,selected)
 assert n.sql("pragma foreign_key_check")==[]
 assert n.page(rid,sid,1)["total_matches"]==40-len(selected)
 assert n.page(rid,sid,1,{"include_local_labels":True,"review_state":"accepted"})["total_matches"]==len(selected)
def run_case(exe,base,layout,partial=False):
 n,root,rid,sid,pages,manual,recs,marker=fixture(exe,base,layout)
 before=n.candidate_rows(sid);baseline=n.sql("select last_baseline_scan_id from scan_roots where id=?",(rid,))
 sel=selection(n,rid,sid,manual)
 selected={manual}|recs
 # Exact full-filter preview is the AT. Explicit manual outside recommendation
 # filter is a separate safe control; never include unseen/fake IDs.
 full=n.query("discovery.selection_preview",sel)
 assert full["selected_count"]==16 and full["manual_selected_count"]==1 and full["automatic_selected_count"]==15 and full["manual_outside_filter"]==0
 outside=selection(n,rid,sid,manual,"auto_recommended")
 scope=n.query("discovery.selection_preview",outside)
 assert scope["total_matching_rows"]==15 and scope["selected_count"]==16 and scope["manual_outside_filter"]==1 and scope["automatic_selected_count"]==15
 assert {v["id"] for v in scope["sample"]}==selected
 for invalid in (outside|{"include_ids":[manual,manual]},outside|{"include_ids":[manual,"fake-absent"]},outside|{"exclude_ids":[manual]}):
  assert not n.reject_query("discovery.selection_preview",invalid)["ok"]
  assert not n.invoke("review","preview",j({"selection":invalid,"action":"accept"}))["ok"]
 # Legacy mode keeps original narrow filter semantics.
 assert not n.reject_query("discovery.selection_preview",outside|{"manual_across_filter":False})["ok"]
 p=preview(n,sel);assert p["eligible_before_disk_check"]==16 and p["selected_count"]==16
 before_rev=n.rev();assert n.candidate_rows(sid)==before and n.sql("select count(*) from review_batches")==[(0,)] and n.rev()==before_rev
 assert not n.invoke("review","apply",j({"selection":sel,"action":"accept","digest":p["digest"],"confirm":False}))["ok"]
 assert not n.invoke("review","apply",j({"selection":sel,"action":"accept","digest":"0"*64,"confirm":True}))["ok"]
 assert n.candidate_rows(sid)==before and n.sql("select count(*) from assets")==[(0,)]
 if partial:
  # New actual physical directory with identical bytes: no identity inheritance.
  path=root/json.loads(n.sql("select proposed_asset_json from discovery_candidates where id=?",(manual,))[0][0])["path"]
  moved=base/"old-inert-manual";path.rename(moved);shutil.copytree(moved,path)
  a=apply(n,sel,p);assert len(a["succeeded"])==15 and [v["id"] for v in a["failed"]]==[manual]
  assert a["failed"][0]["reason"]=="disk_identity_changed_or_unavailable"
  assert_after(n,rid,sid,recs,before,root);undo(n,a);assert n.candidate_rows(sid)==before
  assert n.sql("select count(*) from assets")==[(0,)]
  return {"layout":layout,"actual_target_identity_failure":True,"success":15,"failed_pending":1,"remaining_pending":25,"undo_only_succeeded":True}
 # Change system revision with a different wholly synthetic root; stale digest can't commit.
 foreign=base/"foreign-scope";foreign.mkdir();(foreign/"pyproject.toml").write_text('[project]\nname="other"');(foreign/"server.py").write_text("# inert")
 other=n.call("root","add",str(foreign),"--depth","8")["root_id"]
 assert n.invoke("review","apply",j({"selection":sel,"action":"accept","digest":p["digest"],"confirm":True}))["error"]["code"]=="ERR_STALE_REVISION"
 foreign_sid=n.call("discovery","scan",other,"--confirm")["session_id"]
 foreign_id=n.page(other,foreign_sid)["items"][0]["id"]
 sel=selection(n,rid,sid,manual)
 assert not n.reject_query("discovery.selection_preview",sel|{"include_ids":[manual,foreign_id]})["ok"]
 assert n.candidate_rows(sid)==before and n.sql("select count(*) from assets")==[(0,)]
 p=preview(n,sel);a=apply(n,sel,p)
 assert len(a["succeeded"])==16 and a["failed"]==[] and {x["id"] for x in a["succeeded"]}==selected
 assert_after(n,rid,sid,selected,before,root)
 assert n.sql("select last_baseline_scan_id from scan_roots where id=?",(rid,))==baseline
 undo(n,a);assert n.candidate_rows(sid)==before and n.sql("select count(*) from assets")==[(0,)]
 assert n.invoke("review","undo",j({"batch_id":a["batch_id"],"expected_revision":n.rev(),"confirm":True}))["ok"]==False
 # New explicit approval after correctly including the hand-pick outside filter.
 sel=selection(n,rid,sid,manual,"auto_recommended");p=preview(n,sel);a=apply(n,sel,p)
 assert len(a["succeeded"])==16 and not a["failed"];assert_after(n,rid,sid,selected,before,root)
 aid=next(x["asset_id"] for x in a["succeeded"] if x["id"]==manual)
 rev=n.call("asset","show",aid)["revision"]
 n.call("asset","edit",aid,rev,j({"quick_note":"Preserve later user edit"}))
 assert n.invoke("review","undo",j({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}))["error"]["code"]=="ERR_STALE_REVISION"
 assert n.call("asset","show",aid)["quick_note"]=="Preserve later user edit"
 assert_after(n,rid,sid,selected,before,root);assert not marker.exists()
 return {"layout":layout,"actual_scanner_candidates":40,"page_sizes":[20,20],"recommended_per_page":[0,15],"hand_selected":1,"selected_total":16,"accepted":16,"remaining_open":24,"unselected_rows_unchanged":True,"filter_outside_manual_kept":1,"forged_foreign_duplicate_rejected":True,"no_confirm_and_stale_rejected":True,"undo16_and_retry":True,"later_note_protected":True,"baseline_same":True,"no_execution":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("cli");a=p.parse_args()
 out=[]
 for l in ("en","zh"):
  for partial in (False,True):
   with tempfile.TemporaryDirectory(prefix="pd-atlib02-") as t:out.append(run_case(a.cli,Path(t),l,partial))
 print(j({"passed":len(out),"cases":out}))

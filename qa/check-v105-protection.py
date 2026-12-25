"""Personal-output protection: actual registration and file observations,
no file payload consumed by product. All files synthetic, user decisions explicit."""
import importlib.util,sys,json,os,tempfile,sqlite3,contextlib
from pathlib import Path
spec=importlib.util.spec_from_file_location("sp",Path(__file__).with_name("check-v104-space.py"));sp=importlib.util.module_from_spec(spec);spec.loader.exec_module(sp)
j=sp.j
def files(n):return n.sql("select id,deployment_id,volume_id,file_index,relative_path,size_bytes,category,is_user_protected,link_count,last_seen_scan_id from deployment_files order by id")
def stable_tables(n):return {k:v for k,v in sp.snapshot(n).items() if k!="deployment_files"}
def register_other(n,base,one,layout):
 root=base/("second" if layout=="en" else "另一 范围");root.mkdir();d=root/("OtherProject" if layout=="en" else "另一个 项目");d.mkdir()
 (d/"pyproject.toml").write_text('[project]\nname="other-project"\n');(d/"server.py").write_text("# inert\n")
 os.link(one,d/"shared.data");(d/"copy.data").write_bytes(b"known synthetic data")
 rid=n.call("root","add",root,"--depth","32")["root_id"];sc=n.call("discovery","scan",rid,"--confirm");sid=sc["session_id"];p=n.page(rid,sid,size=100);assert len(p["items"])==1
 sel={"session_id":sid,"root_id":rid,"expected_revision":n.rev(),"filter":{"include_local_labels":True,"review_state":"open"},"include_ids":[p["items"][0]["id"]],"manual_across_filter":True}
 assert len(sp.m.apply(n,sel,sp.m.preview(n,sel))["succeeded"])==1
 match=n.sql("select asset_id,id,root_path from deployments where root_path=?",(d.as_posix(),));assert len(match)==1
 return (*match[0],d)
def analyze(n,did,path,query="",page=1,size=20):
 task=n.call("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":n.rev(),"confirm":True,"file_query":query,"file_page":page,"file_page_size":size}))["task_id"]
 r=n.call("space","run",task);assert r["status"]=="completed",r;return r
def req(n,r,paths):
 return {"task_id":r["task_id"],"paths":paths,"expected_revision":n.rev(),"inventory_digest":r["result"]["file_inventory"]["inventory_digest"]}
def preview(n,q):return n.call("space","protection-preview",j(q))
def apply(n,q,p):return n.call("space","protection-apply",j({**q,"digest":p["digest"],"confirm":True}))
def reject(n,cmd,q):
 r=n.invoke("space",cmd,j(q));assert not r["ok"],r;return r["error"]["code"]
def check(exe,base,layout):
 n,d,aid,did,path,one,copy=sp.fixture(exe,base,layout,full=False)
 oa,od,op,other=register_other(n,base,one,layout);assert one.stat().st_nlink==4
 before=stable_tables(n);initial=n.rev();assert files(n)==[]
 # File paging on actual complete inventory. Query filter constrains allowed selection.
 r=analyze(n,did,path,"payload-a");a=r["result"]["file_inventory"];assert a["total_matching_paths"]==1 and len(a["items"])==1 and a["items"][0]["relative_path"]=="payload-a.data" and a["items"][0]["protection"]=="not_confirmed_unknown"
 q=req(n,r,["payload-a.data"]);p=preview(n,q);assert p["changed_path_rows"]==2 and len(p["physical_groups"])==1 and set(p["physical_groups"][0]["paths"])=={"payload-a.data","payload-b.data"} and p["physical_groups"][0]["link_count"]==4 and p["physical_groups"][0]["other_links_outside_scope"]
 assert files(n)==[] and n.rev()==initial
 neg=[]
 neg.append(reject(n,"protection-preview",{**q,"paths":["independent.data"]}))
 neg.append(reject(n,"protection-preview",{**q,"paths":["../outside-hardlink.data"]}))
 neg.append(reject(n,"protection-preview",{**q,"paths":["payload-a.data","payload-a.data"]}))
 neg.append(reject(n,"protection-preview",{**q,"inventory_digest":"0"*64}))
 neg.append(reject(n,"protection-apply",{**q,"digest":p["digest"],"confirm":False}))
 neg.append(reject(n,"protection-apply",{**q,"digest":"0"*64,"confirm":True}))
 assert files(n)==[] and n.rev()==initial
 # Retain genuine full-inventory digest but swap persisted page file_id to
 # a different actual file. Exact relative path/identity recheck must refuse.
 other_index=analyze(n,did,path,"independent")["result"]["file_inventory"]["items"][0]["file_index"]
 raw=n.sql("select checkpoint_json from tasks where id=?",(r["task_id"],))[0][0]
 damaged=json.loads(raw);damaged["result"]["file_inventory"]["items"][0]["file_index"]=other_index
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as db:
  db.execute("update tasks set checkpoint_json=? where id=?",(j(damaged),r["task_id"]));db.commit()
 neg.append(reject(n,"protection-preview",q))
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as db:
  db.execute("update tasks set checkpoint_json=? where id=?",(raw,r["task_id"]));db.commit()
 assert files(n)==[] and n.rev()==initial
 # Same name/content, different inode on one alias. The old receipt must fail.
 saved=d/"preserved-a.data";one.rename(saved);one.write_bytes(b"known synthetic data")
 assert one.stat().st_ino!=saved.stat().st_ino
 neg.append(reject(n,"protection-apply",{**q,"digest":p["digest"],"confirm":True}))
 assert files(n)==[] and n.rev()==initial
 one.unlink();saved.rename(one)
 # Re-analyze then confirm. The actual formal rows are precisely the two aliases.
 r=analyze(n,did,path,"payload-a");q=req(n,r,["payload-a.data"]);p=preview(n,q);a=apply(n,q,p);assert a["changed_path_rows"]==2 and a["catalog_backup_only"]
 rows=files(n);assert len(rows)==2 and {x[4] for x in rows}=={"payload-a.data","payload-b.data"} and len({(x[2],x[3]) for x in rows})==1 and all(x[1]==did and x[6:9]==("user_output",1,4) for x in rows),rows
 assert n.sql("select count(*) from review_batches where id=?",(a["batch_id"],))==[(1,)]
 assert n.sql("select count(*) from operation_journal where operation_type='space.protection_apply'")==[(1,)]
 assert n.sql("select count(*) from restore_points where id=?",(a["restore_point_id"],))==[(1,)]
 assert stable_tables(n)==before and n.rev()==initial+1
 # Physical protection reflected in another registered scope without any
 # row rewrite there, independent equal-byte copy remains unknown.
 cross=analyze(n,od,op);items={x["relative_path"]:x for x in cross["result"]["file_inventory"]["items"]}
 assert items["shared.data"]["protection"]=="protected_by_recorded_physical_identity" and items["copy.data"]["protection"]=="not_confirmed_unknown"
 assert cross["result"]["known_protected_physical_files"]==1 and cross["result"]["known_protected_reclaimable_contribution_bytes"]==0 and cross["result"]["reclaimable_bytes"] is None and files(n)==rows
 again=analyze(n,did,path,"payload");assert again["result"]["known_protected_physical_files"]==1
 q2=req(n,again,["payload-a.data"]);p2=preview(n,q2);assert p2["changed_path_rows"]==0
 no=apply(n,q2,p2);assert no["batch_id"] is None and n.rev()==a["global_revision"]
 # Persisted history after an actual separate task query identifies batch.
 h=n.call("space","protection-history",j({"deployment_id":did}));assert len(h["items"])==1 and h["items"][0]["batch_id"]==a["batch_id"] and h["items"][0]["can_attempt_undo"]
 # Adversarial isolated journal tampering: changed undo payload with preserved
 # revision is refused, not taken as an authoritative old decision.
 payload=n.sql("select undo_payload_json from review_batches where id=?",(a["batch_id"],))[0][0]
 bad=json.loads(payload);bad["changes"][0]["before"]={**bad["changes"][0]["after"],"category":"cache","is_user_protected":0}
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update review_batches set undo_payload_json=? where id=?",(j(bad),a["batch_id"]));c.commit()
 neg.append(reject(n,"protection-undo",{"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}));assert files(n)==rows
 with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
  c.execute("update review_batches set undo_payload_json=? where id=?",(payload,a["batch_id"]));c.commit()
 # Exact undo; no user files changed and both scopes become unknown.
 u=n.call("review","undo",j({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}));assert u["restored_rows"]==2 and files(n)==[]
 assert n.call("space","protection-history",j({"deployment_id":did}))["items"][0]["undone"]
 assert analyze(n,od,op)["result"]["known_protected_physical_files"]==0
 assert stable_tables(n)==before
 # Explicit new mark then physical replacement, old recorded protection remains.
 r=analyze(n,did,path,"payload-a");q=req(n,r,["payload-a.data"]);p=preview(n,q);a2=apply(n,q,p);rows2=files(n)
 one.rename(saved);one.write_bytes(b"known synthetic data");new=analyze(n,did,path,"payload-a")
 assert new["result"]["file_inventory"]["items"][0]["protection"]=="not_confirmed_unknown"
 assert files(n)==rows2 and new["result"]["known_protected_physical_files"]==1 # original aliases remain: saved and payload-b
 neg.append(reject(n,"protection-undo",{"batch_id":a2["batch_id"],"expected_revision":a2["global_revision"],"confirm":True}))
 assert files(n)==rows2
 # Newer actual unrelated edit also rejects stale old undo; no overwrite.
 ar=n.sql("select revision from assets where id=?",(aid,))[0][0];n.call("asset","edit",aid,ar,j({"quick_note":"new synthetic note"}))
 neg.append(reject(n,"protection-undo",{"batch_id":a2["batch_id"],"expected_revision":a2["global_revision"],"confirm":True}))
 assert n.sql("select quick_note from assets where id=?",(aid,))==[("new synthetic note",)] and files(n)==rows2
 # Partial scan cannot provide marking candidate context.
 (d/"link-outside").symlink_to(other,target_is_directory=True)
 tid=n.call("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":n.rev(),"confirm":True}))["task_id"]
 z=n.call("space","run",tid);assert z["status"]=="failed" and z["result"] is None
 neg.append(reject(n,"protection-preview",{"task_id":tid,"paths":["payload-a.data"],"inventory_digest":"0"*64,"expected_revision":n.rev()}));assert files(n)==rows2
 assert n.sql("pragma foreign_key_check")==[]
 return {"layout":layout,"actual_selected_path_and_two_aliases":True,"actual_external_link_count":4,"actual_formal_rows":2,"zero_other_deployment_rows":True,"effective_cross_scope_protection":True,"same_byte_independent_unknown":True,"confirmed_backup_catalog_only":True,"persistent_history_and_tampered_undo_rejected":True,"exact_undo":True,"physical_replacement_old_records_retained":True,"new_note_unchanged":True,"negatives":neg,"unknown_never_clearance":True}
if __name__=="__main__":
 for l in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v105-") as tmp:print(j(check(Path(sys.argv[1]),Path(tmp),l)),flush=True)

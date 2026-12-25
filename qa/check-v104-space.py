"""Actual local metadata worker and DB; pure synthetic inert objects."""
import importlib.util,sys,os,time,json,subprocess,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("lib02",Path(__file__).with_name("check-at-lib-02.py"))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
j=m.j
TABLES=("assets","deployments","entrypoints","deployment_files","deployment_size_observations","deployment_size_members","scan_roots","scan_sessions","discovery_candidates")
def snapshot(n):return {x:n.sql("select * from "+x+" order by rowid") for x in TABLES}
def fixture(exe,base,layout,full=True):
 n=m.Driver(exe,base);root=base/("scope" if layout=="en" else "范围 资料");root.mkdir()
 d=root/("InertProject" if layout=="en" else "学习 项目");d.mkdir()
 (d/"pyproject.toml").write_text('[project]\nname="space-fixture"\n')
 (d/"server.py").write_text("# never executed\n")
 rid=n.call("root","add",root,"--depth","32")["root_id"]
 scan=n.call("discovery","scan",rid,"--confirm");sid=scan["session_id"]
 page=n.page(rid,sid,size=100);assert len(page["items"])==1,page
 x=page["items"][0]
 sel={"session_id":sid,"root_id":rid,"expected_revision":n.rev(),"filter":{"include_local_labels":True,"review_state":"open"},"include_ids":[x["id"]],"manual_across_filter":True}
 result=m.apply(n,sel,m.preview(n,sel));assert len(result["succeeded"])==1,result
 aid,did,path=n.sql("select asset_id,id,root_path from deployments")[0]
 for i in range(20_000 if full else 32):(d/f"tiny-{i:05d}").touch()
 one=d/"payload-a.data";one.write_bytes(b"known synthetic data")
 os.link(one,d/"payload-b.data");os.link(one,base/"outside-hardlink.data")
 copy=d/"independent.data";copy.write_bytes(b"known synthetic data")
 assert one.stat().st_nlink==3 and one.stat().st_ino==(base/"outside-hardlink.data").stat().st_ino and copy.stat().st_ino!=one.stat().st_ino
 return n,d,aid,did,path,one,copy
def prep(n,did,path):return n.call("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":n.rev(),"confirm":True}))["task_id"]
def worker(n,tid):return subprocess.Popen([str(n.exe),"--json","--data-dir",str(n.catalog),"space","run",tid],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
def collect(p):
 out,err=p.communicate(timeout=60);v=json.loads(out);assert p.returncode==0 and v["ok"],(p.returncode,out,err);return v["data"]
def check_complete(n,d,did,path,one,copy,count):
 t=prep(n,did,path);start=time.monotonic();r=n.call("space","run",t);assert r["status"]=="completed",r
 z=r["result"];assert z["state"]=="complete" and z["coverage_partial"]==False and z["payload_read"]==False
 unique={};aliases=0
 for f in d.iterdir():
  st=f.stat();unique[(st.st_dev,st.st_ino)]=st;aliases+=1
 assert aliases==count+5 and z["unique_physical_files"]==len(unique)==aliases-1
 assert z["logical_bytes"]==sum(a.st_size for a in unique.values()) and z["observed_alias_paths"]==aliases
 if os.name!="nt":assert z["allocated_bytes"]==sum(a.st_blocks*512 for a in unique.values()),z
 assert z["external_link_physical_files"]==1 and z["external_link_logical_bytes"]==one.stat().st_size and z["external_link_reclaimable_contribution_bytes"]==0 and z["reclaimable_bytes"] is None
 f=z["external_link_examples"][0];assert f["link_count"]==3 and f["alias_count"]==2 and f["reclaimable_contribution_bytes"]==0 and f["logical_bytes"]==one.stat().st_size
 assert r["entries_enumerated"]==aliases*2
 return {"elapsed_ms":round((time.monotonic()-start)*1000),"aliases":aliases,"result":z,"entries":r["entries_enumerated"]}
def case(exe,base,layout):
 n,d,aid,did,path,one,copy=fixture(exe,base,layout)
 before=snapshot(n);rev=n.rev()
 tid=prep(n,did,path);start=time.monotonic();p=worker(n,tid);time.sleep(.1)
 click=(time.monotonic()-start)*1000;request=n.call("tasks","cancel",tid);r=collect(p);elapsed=(time.monotonic()-start)*1000
 assert request["status"] in ("canceling","canceled") and r["status"]=="canceled",(request,r)
 assert isinstance(request["cancel_checkpoint"],int) and 0<=r["entries_enumerated"]-request["cancel_checkpoint"]<=64
 assert r["result"] is None and r["entries_enumerated"]>0 and r["entries_enumerated"]<40010,r
 assert n.call("tasks","get",tid)==r
 assert snapshot(n)==before and n.rev()==rev
 canceled={"click_ms":round(click,2),"elapsed_ms":round(elapsed,2),"checkpoint":request["cancel_checkpoint"],"terminal_entries":r["entries_enumerated"],"additional":r["entries_enumerated"]-request["cancel_checkpoint"],"result_null":True}
 full=check_complete(n,d,did,path,one,copy,20000)
 assert snapshot(n)==before and n.rev()==rev
 bad=n.invoke("space","analyze",j({"deployment_id":did,"expected_path":path+"-wrong","expected_revision":rev,"confirm":True}));assert not bad["ok"]
 bad=n.invoke("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":rev-1,"confirm":True}));assert not bad["ok"]
 tid=prep(n,did,path);t=n.call("tasks","cancel",tid);assert t["status"]=="canceled" and t["entries_enumerated"]==0
 assert not n.invoke("space","run",tid)["ok"]
 tid=prep(n,did,path);assert not n.invoke("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":rev,"confirm":True}))["ok"];n.call("tasks","cancel",tid)
 outside=base/"other";outside.mkdir();(outside/"NEVER_READ").write_text("fixture")
 (d/"link").symlink_to(outside,target_is_directory=True)
 tid=prep(n,did,path);r=n.call("space","run",tid);assert r["status"]=="failed" and r["result"] is None and r["reason"]=="link_or_reparse_unknown" and r["coverage_partial"] and r["unverified_scope"]==path,r
 (d/"link").unlink()
 old=d.with_name("preserved");d.rename(old);d.mkdir()
 tid=prep(n,did,path);r=n.call("space","run",tid);assert r["status"]=="failed" and r["reason"]=="registered_identity_changed" and r["result"] is None and r["entries_enumerated"]==0,r
 d.rmdir();old.rename(d)
 tid=prep(n,did,path);asset_rev=n.sql("select revision from assets where id=?",(aid,))[0][0];n.call("asset","edit",aid,asset_rev,j({"quick_note":"explicit synthetic edit"}));r=n.call("space","run",tid);assert r["status"]=="failed" and r["reason"]=="stale_confirmation" and r["entries_enumerated"]==0 and r["result"] is None,r
 tid=prep(n,did,path);p=worker(n,tid);deadline=time.monotonic()+10
 while time.monotonic()<deadline:
  q=n.call("tasks","get",tid)
  if q["status"]=="running" and q["entries_enumerated"]>0:break
  time.sleep(.003)
 else:raise AssertionError("did not observe running worker")
 asset_rev=n.sql("select revision from assets where id=?",(aid,))[0][0]
 n.call("asset","edit",aid,asset_rev,j({"quick_note":"second explicit synthetic edit"}))
 r=collect(p);assert r["status"]=="failed" and r["stale"] and r["reason"]=="stale_during_measurement" and r["result"] is None and r["coverage_partial"] and r["unverified_scope"]==path,r
 assert not n.invoke("space","analyze",j({"volume":"C:/","confirm":True}))["ok"]
 assert n.sql("select count(*) from deployment_size_members")==[(0,)] and n.sql("pragma foreign_key_check")==[]
 return {"layout":layout,"cancel":canceled,"complete":full,"negatives":["wrong_path","old_revision","queued_cancel","duplicate_active","symlink","root_identity_swap","stale_at_run","stale_while_running","arbitrary_volume_rejected"],"non_task_tables_unchanged":True}
if __name__=="__main__":
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v104-space-") as b:print(json.dumps(case(Path(sys.argv[1]),Path(b),layout),ensure_ascii=False),flush=True)

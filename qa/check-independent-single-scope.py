"""Actual native production CLI and physical filesystem, only inert synthetic dirs."""
import importlib.util,json,sys,tempfile,os
from pathlib import Path
spec=importlib.util.spec_from_file_location("original",Path(__file__).with_name("check-explicit-scan-scope.py"))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
def run(exe,base):
 n=m.Driver(exe,base);dirs=m.fixture(base);a,b=[n.add(p) for p in dirs[:2]]
 def prepare(root,path,rev=None,depth=32,other=(),segmented=False):
  return n.invoke("discovery","prepare",root,*other,"--confirm","--expected-revision",rev or n.rev(),"--single-root",m.j({"id":root,"path":str(path),"depth":depth}),*(["--segmented"] if segmented else []))
 def ok(v):assert v["ok"],v;return v["data"]
 def reject(v,code):assert not v["ok"] and v["error"]["code"]==code,v
 def no_enum(t):
  row=n.task(t);assert row[0]=="failed" and row[1]==0,row
  assert n.sql("select count(*) from scan_sessions where task_id=?",(t,))==[(0,)]
 reject(prepare(b,dirs[0]),"ERR_STALE_REVISION")
 reject(prepare(b,dirs[1],depth=31),"ERR_STALE_REVISION")
 reject(prepare(b,dirs[1],other=[a]),"ERR_VALIDATION")
 reject(prepare(b,dirs[1],rev=n.rev()-1),"ERR_STALE_REVISION")
 assert n.sql("select count(*) from tasks")==[(0,)] and n.scan_sessions()==[]
 p=ok(prepare(b,dirs[1]));assert p["scanned"]==False and p["confirmed_root_ids"]==[b]
 one=p["confirmed_single"];assert one["id"]==b and one["path"]==str(dirs[1]) and one["depth"]==32 and one["bulk_configuration_changed"]==False
 if os.name!="nt":assert one["identity"]["file_id"]==format(dirs[1].stat().st_ino,"x"),one
 assert n.task(p["task_id"])[:2]==("queued",0)
 old=dirs[1].with_name("old-inert-dir");dirs[1].rename(old);dirs[1].mkdir();(dirs[1]/"elsewhere.txt").write_text("not the old root")
 reject(n.invoke("discovery","run",p["task_id"]),"ERR_STALE_REVISION");no_enum(p["task_id"])
 dirs[1].rename(dirs[1].with_name("other-inert-dir"));old.rename(dirs[1])
 p=ok(prepare(b,dirs[1]));c=n.add(dirs[2]);reject(n.invoke("discovery","run",p["task_id"]),"ERR_STALE_REVISION");no_enum(p["task_id"])
 p=ok(prepare(b,dirs[1]));result=n.call("discovery","run",p["task_id"])
 assert result["confirmed_root_ids"]==[b] and result["confirmed_single"]["identity"]==p["confirmed_single"]["identity"]
 assert n.scan_sessions()==[(b,)] and result["results"][0]["root_id"]==b and result["results"][0]["entries_enumerated"]>0
 assert n.sql("select count(*) from assets")==[(0,)]
 before=n.sql("select last_baseline_scan_id from scan_roots where id=?",(b,));assert before[0][0]
 dirs[1].rename(old);dirs[1].mkdir()
 reject(prepare(b,dirs[1]),"ERR_STALE_REVISION")
 assert n.sql("select last_baseline_scan_id from scan_roots where id=?",(b,))==before
 dirs[1].rename(dirs[1].with_name("another-inert-dir"));old.rename(dirs[1])
 p=ok(prepare(b,dirs[1],segmented=True));assert p["confirmed_single"]["baseline_anchor"]==True
 s=n.call("discovery","step",p["task_id"]);assert s["confirmed_root_ids"]==[b] and s["status"] in ("paused","completed"),s
 if s["status"]!="completed":n.call("discovery","cancel",p["task_id"])
 return {"actual_cli_sqlite":True,"no_forged_or_stale_task":True,"physical_replace_after_prepare_zero":True,"revision_change_after_prepare_zero":True,"single_B_only":True,"baseline_replacement_before_prepare_refused":True,"segmented_single":True,"zero_assets":True}
if __name__=="__main__":
 with tempfile.TemporaryDirectory(prefix="pd-v82-single-") as t:print(json.dumps(run(sys.argv[1],Path(t))))

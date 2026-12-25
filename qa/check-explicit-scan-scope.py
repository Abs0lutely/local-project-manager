"""V78b actual CLI/SQLite exact root-set, confirmation revision and cancellation.
Only synthetic directories; no fixture candidate is executed."""
import contextlib,json,sqlite3,subprocess,sys,tempfile
from pathlib import Path

def j(v):return json.dumps(v,ensure_ascii=False)
class Driver:
 def __init__(self,exe,base):
  self.exe=Path(exe).absolute();self.catalog=base/"catalog";self.catalog.mkdir()
  self.call("init")
 def invoke(self,*a):
  p=subprocess.run([str(self.exe),"--json","--data-dir",str(self.catalog),*map(str,a)],capture_output=True,text=True,timeout=90)
  v=json.loads(p.stdout);assert v["ok"]==(p.returncode==0),(a,p.returncode,v);return v
 def call(self,*a):
  v=self.invoke(*a);assert v["ok"],(a,v);return v["data"]
 def sql(self,q,args=()):
  with contextlib.closing(sqlite3.connect(self.catalog/"catalog.sqlite3")) as c:return c.execute(q,args).fetchall()
 def rev(self):return self.call("root","list")["revision"]
 def add(self,p):return self.call("root","add",p,"--depth","32")["root_id"]
 def prepare(self,ids,rev):return self.call("discovery","prepare",*ids,"--expected-revision",rev,"--confirm")
 def scan_sessions(self):return self.sql("select distinct root_id from scan_coverage order by root_id")
 def task(self,t):
  return self.sql("select status,progress_done,checkpoint_json from tasks where id=?",(t,))[0]
def fixture(base):
 roots=[]
 for index,name in enumerate(["chosen project","other project","另一个 项目"]):
  d=base/name;d.mkdir();(d/"README.md").write_text("# Inert synthetic root "+str(index))
  for j in range(index+2):(d/f"entry-{j}.txt").write_text("never execute")
  roots.append(d)
 return roots
def test(exe,base):
 n=Driver(exe,base);dirs=fixture(base);a,b=[n.add(p) for p in dirs[:2]]
 r=n.rev();assert r==n.call("health")["global_revision"]
 bad=n.invoke("discovery","prepare",a,"--expected-revision",r-1,"--confirm");assert bad["error"]["code"]=="ERR_STALE_REVISION"
 assert n.sql("select count(*) from tasks")==[(0,)] and n.scan_sessions()==[]
 p=n.prepare([a],r);assert p["confirmed_root_ids"]==[a] and p["confirmed_revision"]==r and p["scanned"]==False
 t,done,raw=n.task(p["task_id"]);assert (t,done)==("queued",0) and [x["id"] for x in json.loads(raw)["selected"]]==[a]
 res=n.call("discovery","run",p["task_id"]);assert res["confirmed_root_ids"]==[a] and res["root_count"]==1 and [x["root_id"] for x in res["results"]]==[a]
 assert n.scan_sessions()==[(a,)] and n.sql("select last_baseline_scan_id from scan_roots where id=?",(b,))==[(None,)]
 r=n.rev();p=n.prepare([a],r);c=n.add(dirs[2]);assert n.rev()>r
 q=n.invoke("discovery","run",p["task_id"]);assert q["error"]["code"]=="ERR_STALE_REVISION"
 t,done,raw=n.task(p["task_id"]);assert (t,done)==("failed",0) and json.loads(raw)["results"]==[{"root_id":a,"status":"not_observed","reason":"scope_changed_since_confirmation"}]
 assert n.scan_sessions()==[(a,)] and n.sql("select count(*) from assets")==[(0,)]
 # Explicitly choose only b and c. Original a is not silently appended.
 p=n.prepare([b,c],n.rev());assert p["confirmed_root_ids"]==[b,c]
 res=n.call("discovery","run",p["task_id"]);assert res["confirmed_root_ids"]==[b,c] and {x["root_id"] for x in res["results"]}=={b,c}
 assert n.scan_sessions()==sorted([(a,),(b,),(c,)])
 prior=n.scan_sessions()
 seg=n.call("discovery","prepare",a,"--segmented","--expected-revision",n.rev(),"--confirm")
 assert seg["confirmed_root_ids"]==[a] and seg["scanned"]==False
 d=base/"fourth synthetic root";d.mkdir();n.add(d)
 st=n.call("discovery","step",seg["task_id"])
 assert st["status"]=="failed" and st["entries_enumerated"]==0 and n.scan_sessions()==prior,(st,n.scan_sessions())
 # No new scope configuration, asset registration or candidate execution.
 assert n.sql("select count(*) from assets")==[(0,)]
 return {"single_root_exact":True,"selected_root_count":1,"other_root_baseline_unchanged":True,"stale_prepare_rejected_no_task":True,"stale_run_terminal_no_enumeration":True,"explicit_batch_only_two":True,"stale_segmented_no_enumeration":True,"real_sqlite_and_filesystem":True}
if __name__=="__main__":
 with tempfile.TemporaryDirectory(prefix="pd-v78b-scope-") as t:print(j(test(sys.argv[1],Path(t))))

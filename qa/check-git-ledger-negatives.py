import tempfile,sys,json,sqlite3,subprocess,os,shutil
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def fail(fn):
 try:fn()
 except ValueError:return True
 return False
out=[]
for mode in ("branch_changed","dirty_changed_same_size_mtime","remote_changed","worktree_pointer_changed","repo_replaced","active_scan","scope_excluded","credential_remote","unsupported_config_no_command","existing_asset"):
 with tempfile.TemporaryDirectory(prefix="pd-git-neg-") as t:
  base=Path(t);r,f=b.exact_case(None,generate,base,"en",10,"fresh");want={a["path"]:a for a in f.expect["checks"]["deployments"]};main=next(p for p,g in want.items() if g["branch"]=="main");clone=next(p for p,g in want.items() if g["branch"]=="experimental");work=next(p for p,g in want.items() if g["branch"]=="maintain")
  canary=base/"must-not-run";marker=base/"ran"
  if mode=="credential_remote":
   subprocess.run(["git","-C",str(r/clone),"remote","set-url","origin","https://synthetic-token@example.invalid/plain/base.git"],check=True,capture_output=True)
  if mode=="unsupported_config_no_command":
   canary.write_text("#!/bin/sh\ntouch '"+str(marker)+"'\n");canary.chmod(0o755)
   subprocess.run(["git","-C",str(r/main),"config","core.fsmonitor",str(canary)],check=True,capture_output=True)
  n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"];s,_,_,_=n.cycle(rid);sid=s["session_id"]
  def status():return n.call("git","scope",json.dumps({"root_id":rid,"session_id":sid,"include_local_labels":True}))
  st=status()
  i={"root_id":rid,"session_id":sid,"expected_revision":st["revision"],"action":"register","merge_same_origin":True}
  if mode=="existing_asset":
   select={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":st["revision"]},"action":"accept"};p=n.call("review","preview",json.dumps(select));n.call("review","apply",json.dumps(select|{"digest":p["digest"],"confirm":True}));i["expected_revision"]=status()["revision"]
   assert fail(lambda:n.call("git","workspace-preview",json.dumps(i))) and n.query("select count(*) from assets")==[(4,)]
   out.append({"case":mode,"existing_assets_preserved":True,"no_retroactive_merge":True});continue
  p=n.call("git","workspace-preview",json.dumps(i))
  def apply():return n.call("git","workspace-apply",json.dumps(i|{"digest":p["digest"],"confirm":True}))
  if mode=="branch_changed":subprocess.run(["git","-C",str(r/main),"checkout","-qb","a-new-branch"],check=True,capture_output=True)
  elif mode=="dirty_changed_same_size_mtime":
   a=r/main/"server.py";old=a.read_bytes();st=a.stat();new=bytearray(old);new[-1]=65 if old[-1]!=65 else 66;a.write_bytes(new);os.utime(a,ns=(st.st_atime_ns,st.st_mtime_ns));assert a.stat().st_size==st.st_size and a.stat().st_ino==st.st_ino and a.stat().st_mtime_ns==st.st_mtime_ns
  elif mode=="remote_changed":subprocess.run(["git","-C",str(r/clone),"remote","set-url","origin","https://example.invalid/new/base.git"],check=True,capture_output=True)
  elif mode=="worktree_pointer_changed":(r/work/".git").write_text("gitdir: "+str(base/"no-scope-gitdir")+"\n")
  elif mode=="repo_replaced":(r/clone).rename(base/"retired");shutil.copytree(base/"retired",r/clone)
  elif mode=="active_scan":n.prepare(rid)
  elif mode=="scope_excluded":n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[clone],"expected_revision":st["revision"],"confirm":True}))
  elif mode=="credential_remote":
   s=status();assert "synthetic-token" not in json.dumps(s) and p["new_assets"]==3 and next(x for x in s["items"] if x["path"]==clone)["remote_url"] is None
   a=apply();assert a["new_assets"]==3 and all("synthetic-token" not in str(v) for v in n.query("SELECT remote_url FROM git_repos"));out.append({"case":mode,"secret_not_exposed":True,"no_same_origin_grouping_when_unknown":True});continue
  elif mode=="unsupported_config_no_command":
   assert not marker.exists() and next(x for x in st["items"] if x["path"]==main)["dirty"]=="unknown"
   apply();assert not marker.exists();out.append({"case":mode,"unknown_dirty":True,"command_not_executed":True});continue
  assert fail(apply) and n.query("select count(*) from assets")==[(0,)] and n.query("select count(*) from git_repos")==[(0,)] and not marker.exists(),mode
  out.append({"case":mode,"commit_rejected":True,"no_asset_or_git_rows":True})
print(json.dumps({"passed":len(out),"cases":out},indent=2))

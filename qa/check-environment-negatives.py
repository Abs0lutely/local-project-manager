import sqlite3,json,tempfile,subprocess,sys
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b

result=[]
for mode in ('name_only','marker_directory','dual_markers','symlink_marker','explicit_shallow'):
 with tempfile.TemporaryDirectory(prefix='pd-env-negative-') as t:
  root=Path(t);r=root/'root';r.mkdir();e=r/'py-env';e.mkdir();(e/'Scripts').mkdir();(e/'Scripts/pip.exe').write_bytes(b'inert fixture')
  if mode=='marker_directory':(e/'pyvenv.cfg').mkdir()
  if mode=='dual_markers':
   (e/'pyvenv.cfg').write_text('version = 3.11');(e/'conda-meta').mkdir();(e/'conda-meta/history').write_text('history')
  if mode=='symlink_marker':
   external=root/'outside.cfg';external.write_text('version = 3.11');(e/'pyvenv.cfg').symlink_to(external)
  if mode=='explicit_shallow':(e/'pyvenv.cfg').write_text('version = 3.11')
  n=audit.Native(exe,root/'db');rid=n.call("root","add",str(r),"--depth","0" if mode=='explicit_shallow' else "32")["root_id"]
  scan=n.cycle(rid);sid=scan[0]["session_id"]
  result_row=n.formal("discovery.environments",{"root_id":rid,"session_id":sid,"include_local_labels":True})
  assert result_row["total_matches"]==0 and not result_row["items"] and not result_row["can_act"],result_row
  assert n.query("select count(*) from assets")==[(0,)]
  result.append({"case":mode,"state":result_row["state"],"verified_environments":0,"auto_assets":0})
print(json.dumps({"passed":len(result),"cases":result},ensure_ascii=False,indent=2))

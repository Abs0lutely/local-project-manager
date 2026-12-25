import sqlite3,json,tempfile,subprocess,sys
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
result=[]
for layout in ('en','zh'):
 with tempfile.TemporaryDirectory(prefix="pd-r03-") as t:
  root=Path(t);r,f=b.exact_case(None,generate,root,layout,3,"fresh")
  n=audit.Native(exe,root/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  initial=n.cycle(rid);s,rows,coverage,panel=initial;sid=s["session_id"]
  expected=f.expect["checks"]["environment_paths"];main=f.expect["main"][0]["path"];assert len(expected)==2
  actual=n.formal("discovery.environments",{"root_id":rid,"session_id":sid,"page":1,"page_size":100,"include_local_labels":True})
  assert actual["state"]=="complete" and actual["total_matches"]==2 and actual["withheld"]==0 and not actual["can_act"],actual
  alias={x["location_ref"]:x for x in actual["items"]};hashref=lambda p:__import__("hashlib").sha256(f"scope-location\0{sid}\0{p}".encode()).hexdigest()
  assert set(alias)=={hashref(p) for p in expected}
  for p in expected:
   a=alias[hashref(p)]
   # real fixture marker and both physical internal files
   is_conda=(r/p/"conda-meta/history").is_file();m=p+("/conda-meta/history" if is_conda else "/pyvenv.cfg")
   assert a["environment_kind"]==("conda" if is_conda else "venv") and a["marker_ref"]==hashref(m) and a["nested_files_observed"]==2 and a["nested_files_withheld"]==0
   assert {x["location_ref"] for x in a["nested_files"]}=={hashref(p+"/Scripts/"+name) for name in ["2to3.exe","pip.exe"]}
   assert not a["counts_as_main"] and not a["can_act"] and not a["runtime_verified"] and not a["exclusive_owner_known"]
  anon=n.formal("discovery.environments",{"root_id":rid,"session_id":sid,"page":1,"page_size":100})
  assert {x["location_ref"] for x in anon["items"]}==set(alias) and all(x["display_name"] is None and x["marker_label"] is None and all(y["display_name"] is None for y in x["nested_files"]) for x in anon["items"])
  assert len(rows)==1 and rows[0]["path"]==main and rows[0]["kind"]=="cli_tool",rows
  assert n.query("SELECT count(*) FROM assets")==[(0,)]
  # An environment location ref cannot be turned into a formal registration.
  rejected=False
  try:n.call("review","preview",json.dumps({"selection":{"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True},"expected_revision":panel["revision"],"include_ids":[next(iter(alias))]},"action":"accept"}))
  except ValueError:rejected=True
  assert rejected and n.query("select count(*) from assets")==[(0,)]
  # Actual user can separately register the independent same-name CLI tool.
  sel={"session_id":sid,"root_id":rid,"filter":{"kind":"cli_tool","include_local_labels":True},"expected_revision":panel["revision"]}
  intent={"selection":sel,"action":"accept"};plan=n.call("review","preview",json.dumps(intent));assert plan["eligible_before_disk_check"]==1,plan
  deny=False
  try:n.call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":False}))
  except ValueError:deny=True
  assert deny and n.query("select count(*) from assets")==[(0,)]
  accepted=n.call("review","apply",json.dumps(intent|{"digest":plan["digest"],"confirm":True}));assert len(accepted["succeeded"])==1 and n.query("select count(*) from assets")==[(1,)]
  searched=n.call("search");assert searched["total_assets"]==1
  again=n.formal("discovery.environments",{"root_id":rid,"session_id":sid,"page":1,"page_size":100,"include_local_labels":True})
  assert again["items"]==actual["items"] and b.baseline(n,rid)==sid
  result.append({"layout":layout,"original_fixture":True,"two_verified_environments":True,"nested_tools_4_not_main":True,"real_same_session_identity_refs":True,"anonymous_paths_hidden":True,"environment_registration_rejected":True,"independent_cli_retained_and_manually_registered":True,"exactly_one_asset":True,"same_scan_environment_view_retained":True})
print(json.dumps({"cases":result,"passed":len(result),"scope":"Exact R03 en and zh frozen original fixtures with actual CLI/SQLite; no Windows provider simulated or interpreter executed."},ensure_ascii=False,indent=2))

"""Real formal CLI source-and-entry regression; fixture files are never run."""
import argparse,hashlib,json,sqlite3,subprocess,platform
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
p.add_argument("cli",type=Path);p.add_argument("output",type=Path);p.add_argument("--baseline",action="store_true")
a=p.parse_args();binary=a.cli.resolve(strict=True);out=a.output.resolve();out.mkdir(exist_ok=False)
root=out/"tree";root.mkdir()
def put(directory,files):
 d=root/directory;d.mkdir(exist_ok=True)
 for f,v in files.items():(d/f).write_text(v,encoding="utf8")
def call(db,*argv):
 args=[json.dumps(x,ensure_ascii=True) if isinstance(x,dict) else str(x) for x in argv]
 r=subprocess.run([str(binary),"--json","--data-dir",str(db),*args],capture_output=True,timeout=120)
 v=json.loads(r.stdout);assert r.returncode==0 and v["ok"],(args,v);return v["data"]
def read(db,sid):
 with sqlite3.connect((db/"catalog.sqlite3").as_uri()+"?mode=ro",uri=True) as c:
  c.row_factory=sqlite3.Row
  rows=[dict(x) for x in c.execute("select id,candidate_key,change_type,review_state,target_asset_id,proposed_asset_json,tier,confidence,evidence_json from discovery_candidates where scan_id=?",(sid,))]
  assets=c.execute("select count(*) from assets").fetchone()[0];entries=c.execute("select count(*) from entrypoints").fetchone()[0]
  preferred=c.execute("select count(*) from entrypoints where is_preferred<>0 OR requires_review<>1").fetchone()[0]
 return rows,assets,entries,preferred
main="PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。"
zeta="zeta 官方便携版，解压后运行 zeta.exe。"
reverse="Official portable edition distributed directly by the publisher; run Start.cmd."
put("PhotoKit",{"PhotoKit.exe":"","README.md":main})
put("SortFirst",{"zeta.exe":"","README.md":zeta})
put("Reverse",{"Start.cmd":"REM inert","README.md":reverse})
put("TwoExe",{"Main.exe":"","Other.exe":"","README.md":"Official portable edition distributed directly by the publisher; unzip and run Main.exe."})
put("Pack",{"StartOne.cmd":"REM inert","StartTwo.cmd":"REM inert","update.cmd":"REM inert","README.md":"Third-party ready-to-run repack by Studio; run StartOne.cmd or StartTwo.cmd."})
put("Standalone",{"Tool.exe":"","README.md":"Standalone command-line distribution of Tool for use on PATH."})
put("SelfDeploy",{"server.py":"# inert","pyproject.toml":'[project]\nname="fixture"\n',"README.md":"本项目自行从源码部署；使用本地部署清单。"})
put("NodeProject",{"index.js":"// inert","package.json":'{"name":"demo","scripts":{"start":"node index.js"}}'})
put("Unknown",{"A.exe":"","start.cmd":"REM inert","README.md":"Version information."})
put("Negative",{"PhotoKit.exe":"","aaa-launch.cmd":"REM inert","README.md":"PhotoKit 非官方便携版，解压后直接运行 PhotoKit.exe。"})
put("Conflict",{"PhotoKit.exe":"","aaa-launch.cmd":"REM inert","README.md":main+" 这是第三方整合包。"})
put("WrongName",{"Other.exe":"","aaa-launch.cmd":"REM inert","README.md":main})
put("SideConflict",{"PhotoKit.exe":"","aaa-launch.cmd":"REM inert","README.md":main,"README.extra.md":"Third-party ready-to-run repack by Studio; run aaa-launch.cmd."})
put("ManualPin",{"Tool.exe":"","README.md":"Official portable edition distributed directly by the publisher; unzip and run Tool.exe."})
(root/"ManualSolo.cmd").write_text("REM independent, manually registered only",encoding="utf8")
targets={"PhotoKit":"PhotoKit.exe","SortFirst":"zeta.exe","Reverse":"Start.cmd","TwoExe":"Main.exe"}
ids={};key_history={k:[] for k in targets}
physical={k:(root/k/entry).stat().st_ino for k,entry in targets.items()}
for stage in (1,2,3):
 if stage==2:
  put("PhotoKit",{"start.cmd":"PhotoKit.exe --portable"})
  put("SortFirst",{"aaa-launch.cmd":"zeta.exe --portable"})
  put("Reverse",{"AAA.exe":""})
  put("ManualPin",{"aaa-helper.cmd":"REM inert"})
 if stage==3:
  put("PhotoKit",{"README.md":main+"\n请勿下载第三方整合包。"})
  put("SortFirst",{"README.md":zeta+"\n请勿下载第三方整合包。"})
 for mode,db in [("fresh",out/f"fresh-{stage}"),("incremental",out/"incremental")]:
  if db not in ids:
   db.mkdir();call(db,"init");ids[db]=call(db,"root","add",root,"--depth",4)["root_id"]
  scan=call(db,"discovery","scan",ids[db],"--confirm")
  assert scan["coverage_complete"]
  rows,assets,count,preferred=read(db,scan["session_id"])
  boxes=[json.loads(r["proposed_asset_json"])|{k:r[k] for k in ("id","candidate_key","change_type","tier","confidence","review_state","target_asset_id")} for r in rows]
  summary={"stage":stage,"mode":mode,"binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),"scan":scan,"raw_rows":rows,"physical_inodes":physical,"physical_now":{k:(root/k/e).stat().st_ino for k,e in targets.items()},"formal":dict(assets=assets,entries=count,unlocked_or_preferred=preferred)}
  (out/f"{stage}-{mode}.json").write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding="utf8")
  assert summary["physical_inodes"]==summary["physical_now"]
  by={v["path"]:v for v in boxes};assert len(boxes)==len(by)
  assert assets==0 and count==0 and preferred==0
  for name,named in targets.items():
   c=by[name];assert (c["kind"],c["delivery_form"],c["primary_purpose"],c["confidence"])==("app","portable","application",0.92),(name,c)
   assert c["source_declaration_state_v111"]=="local_statement"
   proof=c["source_claim_v111"];assert proof["fact"]=="portable_official" and not proof["publisher_authenticated"] and not proof["execution_verified"]
   assert [(e["path"],e["role"]) for e in proof["members"]]==[(name+"/"+named,"entry")]
   entries={e["path"].split("/")[-1]:(e["role"],e["requires_review"]) for e in c["entries"]};assert named in entries and entries[named]==("primary",True)
   assert all(v[1] for v in entries.values())
   if not a.baseline:assert all(v[0]=="unknown" for k,v in entries.items() if k!=named),(name,entries)
   if mode=="incremental":key_history[name].append(c["candidate_key"])
   print(f"stage={stage} mode={mode} path={name} roles={entries} key={c['candidate_key']}",flush=True)
  pack={e["path"].split("/")[-1]:e["role"] for e in by["Pack"]["entries"]}
  assert by["Pack"]["delivery_form"]=="repack" and pack=={"StartOne.cmd":"primary","StartTwo.cmd":"primary","update.cmd":"maintenance"}
  assert by["Standalone"]["kind"]=="cli_tool" and by["Standalone"]["entries"][0]["role"]=="primary"
  assert by["SelfDeploy"]["delivery_form"]=="self_deployed" and by["NodeProject"]["kind"]=="project"
  for n in ("Unknown","Negative","Conflict","WrongName","SideConflict"):assert by[n].get("source_declaration_state_v111")!="local_statement",n
 if stage==1:
  # Pin an actual different observed directory; a subsequent extra script
  # must never pretend an explicit user independence decision was absent.
  db=out/"incremental";row=by["ManualPin"]
  s=scan["session_id"];rev=call(db,"health")["global_revision"]
  pin=dict(scan_id=s,candidate_id=row["id"],kind="app",independent=True,expected_revision=rev)
  pre=call(db,"review","pin-preview",pin)
  call(db,"review","pin-apply",pin|dict(digest=pre["digest"],confirm=True))
 if stage>1:
  assert by["ManualPin"]["manual_decision"]["independent"] and by["ManualPin"]["manual_decision"]["state"]=="retained_same_identity"
assert (len(set(key_history["SortFirst"]))>1)==a.baseline,key_history
assert (len(set(key_history["Reverse"]))>1)==a.baseline,key_history
if not a.baseline:assert all(len(set(x))==1 for x in key_history.values())
# Remove the local declaration while preserving identity and old real entry candidates.
put("PhotoKit",{"README.md":"Version information."})
scan=call(out/"incremental","discovery","scan",ids[out/"incremental"],"--confirm")
rows,assets,count,preferred=read(out/"incremental",scan["session_id"]);assert assets==0 and preferred==0
photo=next(json.loads(r["proposed_asset_json"]) for r in rows if json.loads(r["proposed_asset_json"])["path"]=="PhotoKit")
assert photo["delivery_form"]=="unknown" and "source_claim_v111" not in photo
(out/"removed-source.json").write_text(json.dumps({"scan":scan,"candidate":photo},indent=2),encoding="utf8")
# R12: actual explicit single-script registration through production APIs.
db=out/"incremental"
solo=root/"ManualSolo.cmd"
form=dict(display_name="ManualSolo",kind="cli_tool",delivery_form="single_file",root_path=str(solo),entrypoint=str(solo))
review=call(db,"asset","manual-preview",form)
accepted=call(db,"asset","create-manual",form|dict(digest=review["digest"],expected_revision=review["expected_revision"],confirm=True))
with sqlite3.connect((db/"catalog.sqlite3").as_uri()+"?mode=ro",uri=True) as c:
 before=c.execute("select a.id,a.kind,d.delivery_form,e.program_path,e.role,e.requires_review,e.is_preferred from assets a join deployments d on d.asset_id=a.id join entrypoints e on e.deployment_id=d.id").fetchall()
assert len(before)==1 and before[0][0]==accepted["asset_id"] and before[0][1:3]==("cli_tool","single_file") and before[0][-2:]==(1,0)
call(db,"discovery","scan",ids[db],"--confirm")
with sqlite3.connect((db/"catalog.sqlite3").as_uri()+"?mode=ro",uri=True) as c:
 after=c.execute("select a.id,a.kind,d.delivery_form,e.program_path,e.role,e.requires_review,e.is_preferred from assets a join deployments d on d.asset_id=a.id join entrypoints e on e.deployment_id=d.id").fetchall()
assert before==after
(out/"manual-script.json").write_text(json.dumps({"before":before,"after":after,"fixture_executions":0}),encoding="utf8")
print(json.dumps({"baseline":a.baseline,"key_history":key_history,"fixture_executions":0,"native_windows":False},ensure_ascii=False))

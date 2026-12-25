"""Source claims, actual production scan and formal SQLite review.
Retains all synthetic cases; no targets executed. Old baseline observe-only.
Original fixture oracle separate and unchanged.
"""
import json,sys,os,shutil,hashlib
from pathlib import Path
import tempfile
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
base=Path(sys.argv[3]).absolute()
base.mkdir(parents=True,exist_ok=False)
old="--observe-only" in sys.argv
# These are synthetic development controls, not user real folders.
POS={
"portable": ("Official portable edition distributed directly by the publisher; unzip and run Main.exe.","官方便携版，由发布方直接分发；解压后运行 Main.exe。"),
"self_deployed": ("Locally self-deployed from source by the owner of this workspace; follow the local deployment manifest.","本工作区由用户自行从源码部署；使用本地部署清单。"),
"cli": ("Standalone command-line distribution of Tool for use on PATH.","独立命令行发行；运行 tool.exe。"),
}
BAD={
"portable": [
 ("This is not an official portable edition from the publisher; do not run Main.exe.","这不是官方便携版，发布方未确认；不要运行 Main.exe。"),
 ('Example only: "Official portable edition from publisher; run Main.exe".','示例：“官方便携版，发布方；运行 Main.exe”。'),
 ("Official portable edition distributed directly by the publisher; unzip and run Main.exe.backup.","官方便携版，由发布方直接分发；解压后运行 Main.exe.backup。"),
 ("Official portable edition distributed directly by the publisher; unzip and run main.exe.","官方便携版，由发布方直接分发；解压后运行 main.exe。"),
],
"self_deployed": [
 ("We have not self-deployed from source. This is just a clone.","并非自行从源码部署；仅克隆源码。"),
 ('Example: "self-deployed from source".','示例：“自行从源码部署”。'),
 ("The other project is self-deployed from source, not this one.","另一个项目自行从源码部署，本项目不是。"),
],
"cli": [
 ("This is not a standalone command-line distribution. This is an internal helper.","这不是独立命令行发行，而是内部工具。"),
 ('Example of "standalone command-line distribution".','示例：“独立命令行发行”。'),
 ("Standalone command-line distribution discussion only, not our helper.","仅讨论独立命令行发行，不适用于本组件。"),
]}
def formal(n):return [n.query("select count(*) from "+t)[0][0] for t in ("assets","deployments","entrypoints","asset_relations","review_batches")]
def state(n,sid,p):
 rows=[json.loads(r[0])|{"tier":r[1],"rules":json.loads(r[2])} for r in n.query("select proposed_asset_json,tier,evidence_json from discovery_candidates where scan_id=?",(sid,))]
 x=next((r for r in rows if r["path"]==p),{})
 return {"kind":x.get("kind"),"delivery":x.get("delivery_form"),"tier":x.get("tier"),"rules":x.get("rules"),"claim":x.get("source_claim_v111"),"reason":x.get("source_declaration_state_v111"),"rows":len(rows)}
def mk(path,typ,layout,mode):
 root=path/"scan";root.mkdir();target=root/("工作 区" if layout=="zh" else "workspace");target.mkdir()
 entry="tool.exe" if typ=="cli" else "Main.exe"
 if mode=="missing_entry":entry="other.bin"
 if mode!="no_entry":
  (target/entry).write_bytes(b"MZ inert synthetic, never execute")
 if typ=="self_deployed" and mode!="missing_manifest":
  (target/"pyproject.toml").write_text('[project]\nname="synthetic"\n',encoding="utf-8");(target/"server.py").write_text("# inert synthetic source",encoding="utf-8")
 if mode=="multiple_entries":(target/"other.exe").write_bytes(b"MZ inert synthetic, never execute")
 doc=POS[typ][layout=="zh"]
 if mode.startswith("bad"):doc=BAD[typ][int(mode[3:])][layout=="zh"]
 if mode=="truncated":doc+="\n"+"x"*9000
 if mode=="multiple_docs":(target/"README.extra.md").write_text(doc,encoding="utf-8")
 if mode=="conflicting_docs":(target/"README.extra.md").write_text(BAD[typ][0][layout=="zh"],encoding="utf-8")
 if mode=="cross_source":(target/"README.extra.md").write_text(POS["cli" if typ!="cli" else "self_deployed"][layout=="zh"],encoding="utf-8")
 if mode=="unread_doc":(target/"README-unread.md").write_text("Unobserved content.",encoding="utf-8")
 if mode=="neutral_doc":(target/"README.notes.md").write_text("Plain release notes.\n",encoding="utf-8")
 if mode=="budget":
  for i in range(16):(target/f"README.extra-{i:02d}.md").write_text("Plain notes.",encoding="utf-8")
 if mode=="partial":
  child=target/"deep"/"further";child.mkdir(parents=True);(child/"inert.txt").write_text("depth bound")
 (target/"README.md").write_text(doc,encoding="utf-8")
 return root,target
def qualifies(typ,s):return s["tier"]=="auto_recommended" and {"portable":s["kind"]=="app" and s["delivery"]=="portable","self_deployed":s["kind"]=="project" and s["delivery"]=="self_deployed","cli":s["kind"]=="cli_tool"}[typ]
def select(n,rid,sid,kind):return {"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":kind,"include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
out=[]
for layout in ("en","zh"):
 for typ in POS:
  modes=["positive","neutral_doc",*[f"bad{i}" for i in range(len(BAD[typ]))],"truncated","multiple_docs","conflicting_docs","cross_source","unread_doc","budget","partial"]
  if typ=="cli":modes+=["multiple_entries","no_entry"]
  if typ=="self_deployed":modes+=["missing_manifest"]
  if typ=="portable":modes+=["missing_entry","no_entry"]
  for mode in modes:
   p=base/f"{layout}-{typ}-{mode}";p.mkdir();root,t=mk(p,typ,layout,mode)
   n,rid,sid,_=start(p,root,1 if mode=="partial" else 32);s=state(n,sid,t.name);qf=qualifies(typ,s)
   datum={"layout":layout,"type":typ,"mode":mode,"qualifies":qf,"state":s,"formal_before":formal(n)}
   if not old:
    assert qf==(mode in ("positive","neutral_doc")),datum
    assert formal(n)==[0]*5,datum
    if mode=="positive":
     pr=n.call("review","preview",j(select(n,rid,sid,s["kind"])))
     a=n.call("review","apply",j(select(n,rid,sid,s["kind"])|{"digest":pr["digest"],"confirm":True}))
     assert formal(n)[0]==1
     assert n.query("select delivery_form from deployments")==[(s["delivery"],)]
     assert all(row[0] for row in n.query("select requires_review from entrypoints"))
     datum["formal_after"]=formal(n)
   out.append(datum);print(j(datum),flush=True)
print(j({"cases":len(out),"positive":sum(x["qualifies"] for x in out),"negative_misclassifications":sum(x["qualifies"] and x["mode"] not in ("positive","neutral_doc") for x in out)}),flush=True)

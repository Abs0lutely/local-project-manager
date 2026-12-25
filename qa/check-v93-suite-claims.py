"""V93 actual production CLI and frozen R05/R06, never execute fixture targets.
Independent negative mutations do not change frozen oracle. Optional OLD_CLI
recreates historical candidate and verifies old generic preview can't register.
"""
from pathlib import Path
import sys, tempfile, json, shutil, os
# Existing immutable fixture construction / CLI helpers only, not their test loop.
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def selection(n,rid,sid):
 return {"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"package","include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
def status(n,rid,sid):
 return n.call("suite","status",j({"root_id":rid,"session_id":sid,"include_local_labels":True}))
def observed(n,sid):
 return [json.loads(r[0]) for r in n.query("select proposed_asset_json from discovery_candidates where scan_id=?",(sid,))]
def formal(n):return [n.query("select count(*) from "+t)[0][0] for t in ("assets","deployments","entrypoints","asset_relations","review_batches")]
def suitepath(root,f):return root/f.expect["main"][0]["path"]
strong={
 "en":"One integrated suite distributed together by Fictional Studio; use the shared launch-all.cmd to choose one of four tools. Shared model and Python environment are supplied for every tool.",
 "zh":"本合集共同分发；使用总启动器 launch-all.cmd 选择其中一个工具。共享模型和Python环境供所有工具使用。"
}
modes={
 "negative":["These tools are not a suite distributed together. Shared purpose only. launch-all.cmd belongs to an individual tool.","这不是共同分发的合集，也没有总启动器。launch-all.cmd 是一个独立工具的入口。"],
 "quoted":["The phrase \"suite distributed together\" appears in an example only. Shared topic; launch-all.cmd is unrelated.","此处是“共同分发”与“总启动器”的示例文字。launch-all.cmd 是独立工具。"],
 "weak":["Suite distributed together. Shared environment and total launcher launch-all.cmd.","共同分发，统一入口和总启动器 launch-all.cmd。"],
 "near_name":["Suite distributed together; use the shared launch-all.cmd.exe to choose one of four tools.","本合集共同分发；使用总启动器 launch-all.cmd.exe 选择一个工具。"],
 "wrong_case":["Suite distributed together; use the shared LAUNCH-ALL.cmd to choose one of four tools.","本合集共同分发；使用总启动器 LAUNCH-ALL.cmd 选择一个工具。"],
 "question":["Suite distributed together? use the shared launch-all.cmd to choose one of four tools.","本合集共同分发？使用总启动器 launch-all.cmd 选择一个工具。"],
 "unrelated":["The presentation discusses a suite distributed together; use the shared launch-all.cmd to choose one of four tools.","课程讨论共同分发；使用总启动器 launch-all.cmd 选择一个工具。"],
 "example_lines":["Example:\nSuite distributed together; use the shared launch-all.cmd to choose one of four tools.","示例：\n本合集共同分发；使用总启动器 launch-all.cmd 选择一个工具。"],
 "path_escape":["Suite distributed together; use the shared ../launch-all.cmd to choose one of four tools.","本合集共同分发；使用总启动器 ../launch-all.cmd 选择一个工具。"],
}
results=[]
for layout in ("en","zh"):
 for mode in [*modes,"multiline_negative","truncated","multiple_docs","conflicting_docs","multiple_entry","nested_independent","partial","strong"]:
  with tempfile.TemporaryDirectory(prefix="pd-v93-claims-") as t:
   base=Path(t);root,f=fixture(base,layout);s=suitepath(root,f);read=s/"README.md";original=read.read_text(encoding="utf-8")
   # Frozen R05 uses exact launch-all.cmd, including Chinese folder layout.
   assert (s/"launch-all.cmd").is_file()
   text=strong[layout]
   if mode in modes:text=modes[mode][layout=="zh"]
   elif mode=="multiline_negative": text += "\n"+("This is not\na suite." if layout=="en" else "并非\n共同分发。")
   elif mode=="truncated":text+="\n"+"a"*9000
   elif mode=="multiple_docs":(s/"README-extra.md").write_text(text,encoding="utf-8")
   elif mode=="conflicting_docs":(s/"README-extra.md").write_text(modes["negative"][layout=="zh"],encoding="utf-8")
   elif mode=="multiple_entry":(s/"other-launch.cmd").write_text("@rem inert",encoding="utf-8")
   elif mode=="nested_independent":
    child=root/next(e["source"] for e in f.expect["relations"] if e["kind"]=="parent_child")
    x=child/"standalone";x.mkdir();(x/"main.cmd").write_text("@rem inert")
    (x/"README.md").write_text("Official portable edition by independent publisher. Run main.cmd.",encoding="utf-8")
   elif mode=="partial":
    child=root/next(e["source"] for e in f.expect["relations"] if e["kind"]=="parent_child")
    unseen=child/"one-more-level"/"and-another";unseen.mkdir(parents=True);(unseen/"inert.txt").write_text("Not observed at requested depth.")
   read.write_text(text,encoding="utf-8")
   n,rid,sid,_=start(base,root,2 if mode=="partial" else 32);st=status(n,rid,sid);rows=observed(n,sid);pp=f.expect["main"][0]["path"]
   children=[r for r in rows if r.get("owner")==pp]
   assert formal(n)==[0]*5
   if mode=="partial":assert not st["current_complete"],"fixture must actually contain an unobserved depth boundary"
   p=args(n,rid,sid,f)
   if mode=="strong":
    assert len(children)==4 and any(x["candidate"] for x in st["items"]),(layout,mode,st,rows)
    a=apply(n,p,preview(n,p));check(n,root,f,a);undo(n,a);assert formal(n)[:4]==[0]*4
   else:
    assert not children and not any(x["candidate"] for x in st["items"]),(layout,mode,st,rows)
    assert reject(lambda:preview(n,p)) and formal(n)==[0]*5,(layout,mode)
   result={"layout":layout,"mode":mode,"owner_count":len(children),"formal_group_after_confirm":mode=="strong","no_automatic_registration":True,"complete":st["current_complete"]}
   results.append(result);print(j(result),flush=True)
 # Exact positive preview is revoked after a contradictory document or byte change.
 for change in ("doc_change","new_conflict_doc","new_entry","affirmative_change"):
  with tempfile.TemporaryDirectory(prefix="pd-v93-change-") as t:
   base=Path(t);root,f=fixture(base,layout);s=suitepath(root,f);n,rid,sid,_=start(base,root);p=args(n,rid,sid,f)
   p1=preview(n,p);intent=selection(n,rid,sid);p2=n.call("review","preview",j(intent))
   if change=="doc_change":(s/"README.md").write_text(modes["negative"][layout=="zh"],encoding="utf-8")
   elif change=="new_conflict_doc":(s/"README-other.md").write_text(modes["quoted"][layout=="zh"],encoding="utf-8")
   elif change=="new_entry":(s/"other-launch.cmd").write_text("@rem inert")
   else:(s/"README.md").write_text(strong[layout]+"\nVersion information.",encoding="utf-8")
   assert reject(lambda:apply(n,p,p1)) and reject(lambda:n.call("review","apply",j(intent|{"confirm":True,"digest":p2["digest"]}))),change
   assert formal(n)==[0]*5
   result={"layout":layout,"mode":change,"formal_rejected":True,"generic_rejected":True,"no_ledger_writes":True};results.append(result);print(j(result),flush=True)
old=os.environ.get("PANDIAN_V93_OLD_CLI")
if old:
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v93-history-") as t:
   base=Path(t);root,f=fixture(base,layout);n=audit.Native(Path(old).absolute(),base/"db");rid=n.call("root","add",str(root),"--depth","32")["root_id"];s,_,_,_=n.cycle(rid);sid=s["session_id"];p=args(n,rid,sid,f)
   intent=selection(n,rid,sid);pr=n.call("review","preview",j(intent));assert pr["eligible_before_disk_check"]==1
   # Switch executable only. Historic real database stays untouched.
   n.exe=exe
   assert reject(lambda:preview(n,p)) and reject(lambda:n.call("review","preview",j(intent))) and reject(lambda:n.call("review","apply",j(intent|{"digest":pr["digest"],"confirm":True})))
   assert formal(n)==[0]*5
   ss,_,_,_=n.cycle(rid);sid=ss["session_id"];a=apply(n,args(n,rid,sid,f),preview(n,args(n,rid,sid,f)));check(n,root,f,a)
   result={"layout":layout,"mode":"historical_session","old_generic_preview_rejected_after_upgrade":True,"fresh_explicit_registration":True};results.append(result);print(j(result),flush=True)
print(j({"passed":len(results),"results":results}),flush=True)

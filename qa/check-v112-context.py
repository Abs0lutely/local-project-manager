"""Read-only source explanations, frozen R2 decisions; synthetic fixtures only."""
import sys,json
from pathlib import Path
h=Path(__file__).with_name("check-v111-source-claims.py")
exec(compile(h.read_text().split("\nout=[]",1)[0],str(h),"exec"))
cases=0
for lang in ["zh","en"]:
 for mode,reason,roles in [
  ("unverified","unverified_side_document",["portable_official","other_text_not_verified"]),
  ("repack","competing_statements",["portable_official","repack_statement"]),
  ("two_kinds","competing_statements",["portable_official","independent_cli"]),
  ("unread_doc","incomplete_observation",["portable_official","not_fully_read"]),
  ("budget","incomplete_observation",None),
  ("bad0","needs_review",["unresolved_source_wording"]),
  ("positive",None,None),
  ("neutral_doc",None,None),
 ]:
  p=base/(lang+"-"+mode);p.mkdir()
  root,t=mk(p,"portable",lang,mode)
  side="README.paper.md"
  if mode=="unverified": (t/side).write_text("印刷标记 PX-2712。" if lang=="zh" else "Print reference PX-2712.",encoding="utf8")
  if mode=="repack":
   (t/side).write_text("第三方整合包；启动 Run.cmd。" if lang=="zh" else "Third-party repack; run Run.cmd.",encoding="utf8")
   (t/"Run.cmd").write_text("inert")
  if mode=="two_kinds":(t/side).write_text(POS["cli"][lang=="zh"],encoding="utf8")
  n,rid,sid,_=start(p,root); st=state(n,sid,t.name); assert formal(n)==[0]*5
  for labels in [True,False]:
   dto=n.call("discovery","query",j({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"include_local_labels":labels}}}))
   rows=dto["items"]; row=next(x for x in rows if x["source_declaration_state"] in ("local_statement","ambiguous"));ctx=row["withheld_source_context"]
   if reason is None:
    assert ctx is None and qualifies("portable",st),(mode,st)
   else:
    assert st["tier"]=="pending_review" and not qualifies("portable",st),(mode,st)
    assert ctx["reason"]==reason,(mode,ctx)
    if roles:assert sorted(r["role"] for r in ctx["documents"])==sorted(roles),(mode,ctx)
    assert len(ctx["documents"])<=16 and "PX-2712" not in j(ctx) and str(root) not in j(ctx)
    if labels:
     assert all(d["document_label"] and "/" not in d["document_label"] for d in ctx["documents"]),(mode,ctx)
    else:assert all(d["document_label"] is None for d in ctx["documents"]),(mode,ctx)
  assert formal(n)==[0]*5
  print(j({"language":lang,"scenario":mode,"expected_reason":reason,"tier":st["tier"],"visible_and_hidden_labels_checked":True,"formal_rows":formal(n)}),flush=True);cases+=1
print(j({"scenarios":cases,"dto_modes":cases*2}))

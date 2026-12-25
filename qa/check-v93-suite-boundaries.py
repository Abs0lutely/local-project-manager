"""Actual CLI proof for the 16-document and relation receipt bounds."""
from pathlib import Path
import sys,tempfile,json,shutil
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def gen(base,layout,large):
 root,f=fixture(base,layout);suite=root/f.expect["main"][0]["path"]
 if large:
  resource=root/"00-shared-models";resource.mkdir()
  src=root/next(e["target"] for e in f.expect["relations"] if e["kind"]=="uses_resource")
  shutil.copyfile(src,resource/"extra.gguf")
  for i in range(520):
   d=root/f"00-project-{i:04d}";d.mkdir();(d/"pyproject.toml").write_text('[project]\nname="inert"');(d/"server.py").write_text("# inert never execute")
   (d/"settings.json").write_text('{"model":"../00-shared-models/extra.gguf"}')
 else:
  for i in range(16):(suite/f"README-extra-{i:02d}.md").write_text("Neutral documentation.",encoding="utf-8")
 return root,f
old="--observe-only" in sys.argv
for mode in ("document_bound","relation_bound"):
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v93-bound-") as tmp:
   base=Path(tmp);root,f=gen(base,layout,mode=="relation_bound")
   n,rid,sid,_=start(base,root);p=args(n,rid,sid,f);s=scan_receipt(n,sid);target=p["relative_path"]
   raw=[json.loads(r[0]) for r in n.query("select proposed_asset_json from discovery_candidates where scan_id=?",(sid,))]
   cand=next((v for v in raw if v["path"]==target),{})
   owned=sum(v.get("owner")==target for v in raw)
   st=n.call("suite","status",j({"root_id":rid,"session_id":sid,"include_local_labels":True}))
   candidate=any(x["candidate"] for x in st["items"])
   conn=n.call("health");intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"package","include_local_labels":True},"expected_revision":conn["global_revision"]},"action":"accept"}
   try:pr=n.call("review","preview",j(intent));eligible=pr["eligible_before_disk_check"]
   except ValueError:eligible=0
   if mode=="relation_bound":assert s["relation_evidence_v1"]["state"]=="partial" and s["relation_evidence_v1"]["withheld"]>0,s["relation_evidence_v1"]
   result={"mode":mode,"layout":layout,"recognition_parent_kind":cand.get("kind"),"owner_count":owned,"relation_state":s["relation_evidence_v1"]["state"],"withheld_edges":s["relation_evidence_v1"]["withheld"],"suite_candidate":candidate,"generic_eligible":eligible,"formal_assets":counts(n)[0]}
   print(j(result),flush=True)
   if not old:
    assert not candidate and owned==0 and eligible==0 and counts(n)==[0]*6,result
    assert reject(lambda:preview(n,p)),result
    if mode=="relation_bound":
     found=n.call("discovery","query",j({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"kind":"unknown","include_local_labels":True},"page_size":20}}))["items"]
     withheld=[v for v in found if v["display_name"]==Path(target).name]
     assert len(withheld)==1 and withheld[0]["suite_evidence_incomplete"] and not withheld[0]["reviewable"],withheld
     print(j({"layout":layout,"mode":"public_withheld_explanation","reviewable":False,"suite_evidence_incomplete":True}),flush=True)

# Historical R2 used a now-obsolete policy and had no independent suite
# marker when the relationship receipt was truncated. Same actual database,
# no forged SQL. Its old digest cannot authorize ordinary registration.
import os
if old_exe:=os.environ.get("PANDIAN_V93_R2_CLI"):
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v93-r2-history-") as t:
   base=Path(t);root,f=gen(base,layout,True)
   n=audit.Native(Path(old_exe).absolute(),base/"db");rid=n.call("root","add",str(root),"--depth","32")["root_id"];ss,_,_,_=n.cycle(rid);sid=ss["session_id"]
   p=args(n,rid,sid,f);intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"package","include_local_labels":True},"expected_revision":n.call("health")["global_revision"]},"action":"accept"}
   pr=n.call("review","preview",j(intent));assert pr["eligible_before_disk_check"]==1
   n.exe=exe
   assert reject(lambda:n.call("review","preview",j(intent))) and reject(lambda:n.call("review","apply",j(intent|{"confirm":True,"digest":pr["digest"]})))
   assert counts(n)==[0]*6
   print(j({"mode":"historical_r2_missing_edges","layout":layout,"old_generic_eligible":1,"new_preview_and_old_digest_rejected":True,"formal_assets":0}),flush=True)

"""Actual inert local PE + independent structure tests; never execute observed files."""
import sys,tempfile,json,os,hashlib
from pathlib import Path
h=Path(__file__).with_name("check-v117-local-pe.py")
exec(compile(h.read_text().split('\nfor lay in ("en","zh"):',1)[0],str(h),"exec"))
base=Path(sys.argv[3]);base.mkdir(exist_ok=True)
checks=[]
for lay in ("en","zh"):
 product="例子 工作室" if lay=="zh" else "Imaginary Studio";company="无害 公司" if lay=="zh" else "Fictional Publisher"
 for scenario,want in [("pair",False),("pair_supported",True),("sidecar",True),("docs",True),("generic_pair",False),("generic_supported",False),("other_generic_supported",False),("runtime_pair",False),("runtime_layout",False),("fake_dll",False),("unmatched_document",False),("single",False),("uninstall_only",False),("different",False),("different_version",False),("nested",False),("alias",False),("shared_alias",False),("dependency",False),("git",False),("partial",False),("missing_claim",False),("no_support",False)]:
  b=base/(lay+"-"+scenario);b.mkdir();root=b/("独立 软件" if lay=="zh" else "Application");root.mkdir()
  name="画图.exe" if lay=="zh" else "Draw.exe"
  if scenario=="docs":name=product.replace(" ","")+".exe"
  pp,cc=(("Simple Launcher","Simple Launcher User") if scenario.startswith("generic") else ("Default Utility Host","Generic Publisher") if scenario=="other_generic_supported" else ("Interpreter Engine","Runtime Foundation") if scenario.startswith("runtime") else (product,company))
  def put(rel,content):f=root/rel;f.parent.mkdir(parents=True,exist_ok=True);f.write_bytes(content);return f
  if scenario=="uninstall_only":put("uninstall.exe",pe(product,company,"1.2"))
  else:put(name,pe(pp,cc,"1.2"))
  if scenario in ("pair","pair_supported","generic_pair","generic_supported","other_generic_supported","runtime_pair","runtime_layout"):put("Viewer.exe",pe(pp,cc,"1.2"))
  def dll():
   x=bytearray(pe("Fixture Support","Fixture Publisher","1.0"));w(x,150,0x2000);return bytes(x)
  if scenario in ("pair_supported","sidecar","docs","partial","dependency","nested","missing_claim","generic_supported","other_generic_supported","runtime_layout","unmatched_document"):put("support.dll",dll())
  if scenario in ("pair_supported","sidecar","partial","dependency","nested","missing_claim","generic_supported","other_generic_supported","runtime_layout","fake_dll"):put(name+".manifest",b"inert paired marker")
  if scenario in ("docs","unmatched_document"):put("LICENSE.txt",b"Fictional distribution license metadata")
  if scenario=="fake_dll":put("support.dll",b"not a DLL header")
  if scenario=="different":put("Separate.exe",pe("Other Product",company,"1.2"))
  if scenario=="different_version":put("Separate.exe",pe(product,company,"2.0"))
  if scenario=="nested":put("2.0/Draw.exe",pe(product,company,"2.0"))
  if scenario=="alias":os.link(root/name,root/"Alias.exe")
  if scenario=="shared_alias":
   os.link(root/name,b/"outside.exe");put("support.dll",dll());put(name+".manifest",b"inert")
  if scenario=="runtime_layout":put("support._pth",b"inert runtime layout marker")
  if scenario=="dependency":put("conda-meta/history",b"inert environment marker")
  if scenario=="git":
   put(".git/HEAD",b"ref: refs/heads/main\n");put(".git/config",b"[core]\n repositoryformatversion=0\n");put("pyproject.toml",b"[project]\nname='fixture'\n");put("support.dll",dll());put(name+".manifest",b"inert")
  if scenario=="partial":put("not-seen/deep/asset.txt",b"inert")
  if scenario=="missing_claim":put("Other.exe",b"MZ"+bytes(100))
  if scenario=="no_support":put("LICENSE.txt",b"inert")
  n,rid,sid,_=start(b,root,depth=1 if scenario=="partial" else 32)
  rows=n.query("select id,proposed_asset_json,tier,evidence_json from discovery_candidates where scan_id=?",(sid,))
  actual=[(i,json.loads(o),t,json.loads(e)) for i,o,t,e in rows]
  pending=[(i,o,t,e) for i,o,t,e in actual if any(x.get("rule")=="builtin.local_software_boundary_question_v122" for x in e)]
  summary=scan_receipt(n,sid);detail=summary.get("root_review_v122") or {}
  assert bool(pending)==want,(lay,scenario,actual,detail)
  assert counts(n)==[0]*6 and n.query("select count(*) from review_batches")==[(0,)]
  if want:
   i,o,t,e=pending[0];assert len(pending)==1 and len(actual)==1 and t=="pending_review" and o["path"]=="." and o["kind"]==o["delivery_form"]=="unknown" and not o["entries"] and o["owner"] is None,o
   assert o["root_review_v122"]["ownership_verified"] is False and o["root_review_v122"]["selected_primary"] is None
   rev=n.call("health")["global_revision"]
   result=n.formal("discovery.review_questions",dict(root_id=rid,session_id=sid,expected_revision=rev,include_local_labels=True))
   assert len(result["items"])==1 and result["items"][0]["candidate"]["display_name"]==root.name and result["items"][0]["candidate"]["local_boundary_pe_clues"]
   anon=n.formal("discovery.review_questions",dict(root_id=rid,session_id=sid,expected_revision=rev,include_local_labels=False));assert all("local_boundary_pe_clues" not in q["candidate"] and q["candidate"].get("display_name")!=root.name for q in anon["items"])
   assert any(q["candidate_id"]==i and "software_boundary_needs_user_confirmation" in q["why_priority"] and q["ownership_confirmed"] is False for q in result["items"]),result
   pre=n.call("review","pin-preview",j(dict(scan_id=sid,candidate_id=i,kind="app",independent=True,expected_revision=rev)))
   assert pre.get("digest") and counts(n)==[0]*6 and n.query("select count(*) from review_batches")==[(0,)]
  val={"layout":lay,"scenario":scenario,"expected_pending_root":want,"actual_pending":len(pending),"ordinary_candidate_count":len(actual)-len(pending),"reason":detail.get("reason") or detail.get("basis"),"formal_counts":counts(n)+[0]}
  checks.append(val);print(j(val),flush=True)
  if scenario=="sidecar":
   pp=dict(scan_id=sid,candidate_id=i,kind="app",independent=True,expected_revision=rev)
   pin=n.call("review","pin-apply",j(pp|{"digest":pre["digest"],"confirm":True}))
   sc,_,_,_=n.cycle(rid);sid2=sc["session_id"]
   pinned=[json.loads(o) for o, in n.query("select proposed_asset_json from discovery_candidates where scan_id=?",(sid2,))]
   assert any(x.get("manual_decision",{}).get("state")=="retained_same_identity" and x["kind"]=="app" for x in pinned),pinned
   assert counts(n)==[0]*6
   print(j({"layout":lay,"manual_lock_rescan_preserved":True,"formal_asset_counts":counts(n),"manual_override_only":True}),flush=True)
(base/"summary.json").write_text(j(checks))

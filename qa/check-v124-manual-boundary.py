"""Inert PE structural controls and existing user pin/undo transaction. Do not execute fixtures."""
import sys,json,os,hashlib
from pathlib import Path
helper=Path(__file__).with_name("check-v117-local-pe.py")
exec(compile(helper.read_text().split('\nfor lay in ("en","zh"):',1)[0],str(helper),"exec"))
base=Path(sys.argv[3]);base.mkdir(exist_ok=False)
def image(name="Fable Studio",company="Fable Publisher",version="2.0",claim=True):
 b=bytearray(pe(name,company,version))
 w(b,132,0x8664);w(b,134,2);w(b,150,0x0002)
 dw(b,152+16,8192);dw(b,152+32,4096);dw(b,152+36,512);dw(b,152+56,12288);dw(b,152+60,512);w(b,152+68,3)
 dw(b,392+8,2048);dw(b,392+36,0x40000040)
 b[432:437]=b".text";dw(b,432+8,512);dw(b,432+12,8192);dw(b,432+16,512);dw(b,432+20,2560);dw(b,432+36,0x60000020)
 # No executable code: fixture has inert bytes, only validates header structure; never executed.
 if not claim:dw(b,152+128,0);dw(b,152+132,0)
 return bytes(b)
def dll():
 b=bytearray(pe("Fixture Support","Fixture Publisher","1.0"));w(b,132,0x8664);w(b,150,0x2002)
 dw(b,152+32,4096);dw(b,152+36,512);dw(b,152+56,8192);dw(b,152+60,512);dw(b,392+8,2048);return bytes(b)
def proof(n,sid):
 return json.loads(n.query("select summary_json from scan_sessions where id=?",(sid,))[0][0]).get("root_review_v124")
def qset(n,rid,sid,show=True):
 return n.formal("discovery.review_questions",dict(root_id=rid,session_id=sid,expected_revision=n.call("health")["global_revision"],include_local_labels=show,page_size=100))
def fcounts(n):return counts(n)+[n.query("select count(*) from user_overrides")[0][0]]
scenarios={"solo":True,"nested_helper":True,"local_config":True,"multi_claim":True,"multi_unlabelled":True,"single_unlabelled_sidecar":True,"unlabelled_bare":False,"generic":False,"fake":False,"invalid_entry":False,"alias":False,"outside_alias":False,"env":False,"package":False,"depth":False,"fake_support":False,"many":False,"uninstall_only":False,"multi_no_support":False}
results=[]
for layout in ["en","zh"]:
 for scenario,wanted in scenarios.items():
  b=base/(layout+"-"+scenario);b.mkdir();root=b/("示例 软件" if layout=="zh" else "Fable App");root.mkdir()
  def put(rel,content):
   p=root/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(content);return p
  name="星光.exe" if layout=="zh" else "Starlight.exe"
  if scenario=="uninstall_only":put("uninstall.exe",image())
  elif scenario=="fake":put(name,b"MZ"+bytes(300))
  elif scenario=="invalid_entry":
   v=bytearray(image());dw(v,152+16,4096);put(name,v) # resource section, not executable
  elif scenario=="generic":put("launcher.exe",image("Generic Launcher"))
  else:put(name,image(claim=scenario not in ("multi_unlabelled","single_unlabelled_sidecar","unlabelled_bare","fake_support")))
  if scenario=="nested_helper":put("resources/assist.exe",b"MZ"+bytes(62))
  if scenario=="local_config":put("themes/blue.json",b'{"color":"blue"}')
  if scenario in ("multi_claim","multi_unlabelled","multi_no_support"):put("Lens.exe",image("Independent Lens",claim=scenario!="multi_unlabelled"))
  if scenario in ("multi_claim","multi_unlabelled","single_unlabelled_sidecar","fake_support"):put("support.dll",dll() if scenario!="fake_support" else b"non-dll")
  if scenario=="multi_unlabelled":put("README.txt",b"Local documentation marker; no asserted owner.")
  if scenario in ("single_unlabelled_sidecar","fake_support"):put(name+".manifest",b"Marker only.")
  if scenario=="alias":os.link(root/name,root/"Alias.exe")
  if scenario=="outside_alias":os.link(root/name,b/"Outside.exe")
  if scenario=="env":put("pyvenv.cfg",b"home = C:/Python")
  if scenario=="package":put("package.json",b'{"name":"fable"}')
  if scenario=="depth":put("sub/nested/file.txt",b"x")
  if scenario=="many":
   for i in range(16):put(f"Actual{i}.exe",image())
  n,rid,sid,_=start(b,root,0 if scenario=="depth" else 32)
  v=proof(n,sid);q=qset(n,rid,sid);rows=[x for x in q.get("items",[]) if "manual_software_boundary_requires_selection" in x["why_priority"]]
  row={"layout":layout,"scenario":scenario,"desired":wanted,"actual":len(rows),"receipt":v is not None,"question_state":q.get("state"),"formal":fcounts(n)}
  results.append(row);print(j(row),flush=True)
  assert len(rows)==int(wanted) and bool(v)==wanted,row
  assert fcounts(n)==[0]*7
  if wanted:
   assert len(rows)==1;question=rows[0];targets=question["candidate"]["manual_boundary_v124"]["targets"]
   assert all(x["verified_role"] is False and x["structural_pe_observed"] is True for x in targets)
   assert len(targets)==(2 if scenario in ("multi_claim","multi_unlabelled") else 1)
   assert question["candidate"]["entries"]==[] and question["ownership_confirmed"] is False
   assert not any(x["candidate"]["manual_boundary_v124"]["targets"] for x in qset(n,rid,sid,False)["items"] if "manual_boundary_v124" in x["candidate"])
   req=dict(scan_id=sid,candidate_id=question["candidate_id"],kind="app",independent=True,expected_revision=n.call("health")["global_revision"])
   assert reject(lambda:n.call("review","pin-preview",j(req)))
   selection={"session_id":sid,"root_id":rid,"filter":{"include_local_labels":True},"include_ids":[question["candidate_id"]],"expected_revision":req["expected_revision"],"manual_across_filter":True}
   assert reject(lambda:n.call("review","preview",j(dict(selection=selection,action="accept"))))
   assert reject(lambda:n.call("review","classify-preview",j(dict(selection=selection,kind="app"))))
   item=next(x for x in targets if x["label"]==name)
   req["candidate_id"]=item["manual_target_id"];pre=n.call("review","pin-preview",j(req))
   assert pre["will_not_register_asset"] is True and fcounts(n)==[0]*7
   if scenario=="solo":
    p=n.call("review","pin-apply",j(req|{"confirm":True,"digest":pre["digest"]}));assert fcounts(n)==[0]*6+[1]
    assert n.query("select scope_value,json_extract(payload_json,'$.path') from user_overrides")[0][1].endswith(name)
    assert not any("manual_software_boundary_requires_selection" in x["why_priority"] for x in qset(n,rid,sid)["items"])
    undo(n,p);assert fcounts(n)==[0]*7
    # Current scope and explicit rejection are reversible and do not register software.
    selection["expected_revision"]=n.call("health")["global_revision"];rp=n.call("review","preview",j(dict(selection=selection,action="reject")))
    ra=n.call("review","apply",j(dict(selection=selection,action="reject",digest=rp["digest"],confirm=True)))
    assert fcounts(n)==[0]*7
    denied=req|{"expected_revision":n.call("health")["global_revision"]}
    assert reject(lambda:n.call("review","pin-preview",j(denied)))
    undo(n,ra);assert fcounts(n)==[0]*7
   elif scenario=="nested_helper":
    put("resources/new.txt",b"changed directory after question preview")
    assert reject(lambda:n.call("review","pin-apply",j(req|{"digest":pre["digest"],"confirm":True})));assert fcounts(n)==[0]*7
   elif scenario=="multi_claim":
    f=root/name;old=f.stat();v2=bytearray(f.read_bytes());dw(v2,152+16,8193);f.write_bytes(v2);os.utime(f,ns=(old.st_atime_ns,old.st_mtime_ns))
    assert f.stat().st_ino==old.st_ino and f.stat().st_size==old.st_size and f.stat().st_mtime_ns==old.st_mtime_ns
    assert reject(lambda:n.call("review","pin-apply",j(req|{"digest":pre["digest"],"confirm":True})));assert fcounts(n)==[0]*7
  (base/"progress.json").write_text(j(results))
# Actual existing classification lock and overlapping registered scan-root checks.
for scenario in ("existing_file_pin","overlapping_scan_root","new_partial_scan"):
 b=base/scenario;b.mkdir();root=b/"Scope"/"Fable Application";root.mkdir(parents=True);(root/"Starlight.exe").write_bytes(image());(root/"Lens.exe").write_bytes(image("Independent Lens"));(root/"support.dll").write_bytes(dll())
 n,rid,sid,_=start(b,root)
 q=qset(n,rid,sid)["items"][0];target=q["candidate"]["manual_boundary_v124"]["targets"][0]
 req=dict(scan_id=sid,candidate_id=target["manual_target_id"],kind="app",independent=True,expected_revision=n.call("health")["global_revision"])
 pre=n.call("review","pin-preview",j(req))
 if scenario=="existing_file_pin":
  p=n.call("review","pin-apply",j(req|{"digest":pre["digest"],"confirm":True}));assert fcounts(n)==[0]*6+[1]
  ss,_,_,_=n.cycle(rid);sid2=ss["session_id"]
  assert proof(n,sid2) is None and not any("manual_software_boundary_requires_selection" in x["why_priority"] for x in qset(n,rid,sid2)["items"])
  vals=[json.loads(x) for x, in n.query("select proposed_asset_json from discovery_candidates where scan_id=?",(sid2,))]
  assert any(v.get("manual_decision",{}).get("state")=="retained_same_identity" for v in vals)
 elif scenario=="overlapping_scan_root":
  n.call("root","add",str(root.parent),"--depth","0")
  assert reject(lambda:n.call("review","pin-preview",j(req|{"expected_revision":n.call("health")["global_revision"]})))
  ss,_,_,_=n.cycle(rid);sid2=ss["session_id"];assert proof(n,sid2) is None and fcounts(n)==[0]*7
 else:
  # A nested symlink makes subsequent actual scan coverage incomplete,
  # whether or not old complete baseline remains. The old question must be stale.
  (root/"extra").mkdir();os.symlink(root/"Starlight.exe",root/"extra"/"linked.exe")
  ss,_,_,_=n.cycle(rid);assert ss["coverage_complete"] is False
  assert reject(lambda:n.call("review","pin-preview",j(req|{"expected_revision":n.call("health")["global_revision"]}))) and fcounts(n)==[0]*7
 result={"scenario":scenario,"actual_guard_pass":True,"formal_counts":fcounts(n)}
 results.append(result);print(j(result),flush=True)
(base/"summary.json").write_text(j(results))

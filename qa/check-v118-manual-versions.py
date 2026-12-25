"""Production CLI/SQLite, inert PE resources; explicit human actions only."""
from pathlib import Path
import sys,os,tempfile,struct,hashlib,json
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
s=Path(__file__).with_name("check-v117-local-pe.py").read_text();exec(s[s.index("def w("):s.index("for lay in")])
def make(base,layout,depth=32):
 root=base/"tree";root.mkdir()
 product="例子 软件" if layout=="zh" else "Example Studio";publisher="例子 公司" if layout=="zh" else "Example Publisher";leaf="工具.exe" if layout=="zh" else "Tool.exe"
 def put(p,b):f=root/p;f.parent.mkdir(parents=True,exist_ok=True);f.write_bytes(b);return f
 paths=["1.0/"+leaf,"2.0/"+leaf]
 for i,p in enumerate(paths):put(p,pe(product,publisher,f"{i+1}.0"))
 put(leaf,pe(product,publisher,"0.9"));put("3.0/"+leaf,pe("Unrelated software",publisher,"3.0"));put("4.0/"+leaf,pe(product,"Other Publisher","4.0"));put("5.0/Alternate.exe",pe(product,publisher,"5.0"))
 put("8.0/"+leaf,pe(product,publisher,"8.0"));put("other/6.0/"+leaf,pe(product,publisher,"6.0"));(root/"7.0").mkdir();os.link(root/paths[0],root/"7.0"/leaf)
 n,rid,sid,_=start(base,root,depth);payload=dict(root_id=rid,session_id=sid,expected_revision=n.call("health")["global_revision"],display_name=product,entry_paths=paths,preferred_path=paths[0])
 return n,root,payload,leaf
def formal(n):return counts(n)
def pre(n,a):return n.call("product","manual-versions-preview",j(a))
def apply(n,a,p,confirm=True):return n.call("product","manual-versions-apply",j(a|{"digest":p["digest"],"confirm":confirm}))
def undo(n,r,rev=None):return n.call("review","undo",j(dict(batch_id=r["batch_id"],expected_revision=r["global_revision"] if rev is None else rev,confirm=True)))
for lay in ("en","zh"):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,a,leaf=make(base,lay);paths=a["entry_paths"]
 hashall=lambda:{str(f.relative_to(root)):hashlib.sha256(f.read_bytes()).hexdigest() for f in root.rglob("*") if f.is_file()}
 images=hashall();assert formal(n)==[0]*6
 for ps in ([paths[0],leaf],[paths[0],"3.0/"+leaf],[paths[0],"4.0/"+leaf],[paths[0],"5.0/Alternate.exe"],[paths[0],"other/6.0/"+leaf],[paths[0],"7.0/"+leaf],[paths[0],paths[0]]):
  assert reject(lambda:pre(n,a|{"entry_paths":ps,"preferred_path":None})),ps
 assert reject(lambda:pre(n,a|{"preferred_path":"3.0/"+leaf})) and reject(lambda:pre(n,a|{"expected_revision":a["expected_revision"]-1}))
 plan=pre(n,a);assert plan["new_assets"]==1 and plan["deployment_count"]==2 and plan["physical_files_merged"]==False and plan["publisher_authenticated"]==False
 assert formal(n)==[0]*6 and reject(lambda:apply(n,a,plan,False))
 assert reject(lambda:apply(n,a|{"preferred_path":paths[1]},plan))
 assert formal(n)==[0]*6
 r=apply(n,a,plan);assert formal(n)==[1,2,2,0,0,0] and hashall()==images
 deployments=n.query("select root_dir_file_id,version,is_preferred,health_status,delivery_form,canonical_path from deployments order by version")
 assert len({x[0] for x in deployments})==2 and [x[1:5] for x in deployments]==[("1.0",1,"unknown","unknown"),("2.0",0,"unknown","unknown")]
 assert n.query("select count(distinct target_file_id),sum(requires_review),sum(is_preferred),sum(created_by='user') from entrypoints")==[(2,2,0,2)]
 assert n.call("search")["total_assets"]==1;details=n.call("asset","show",r["asset_id"]);assert details["location_count"]==2
 assert all(x["version_provenance"]=={"basis":"user_confirmed_group_local_pe","publisher_authenticated":False,"actual_runtime_verified_by_group":False,"group_user_confirmed":True} for x in details["locations"])
 assert n.query("select count(*) from deployments where json_extract(source_origin_json,'$.source')='manual_pe_versions_v118' and json_extract(source_origin_json,'$.explicit_user_confirmed_group')=1")==[(2,)]
 assert reject(lambda:apply(n,a,plan))
 assert reject(lambda:pre(n,a|{"expected_revision":r["global_revision"]})) # already registered
 u=undo(n,r);assert formal(n)==[0]*6 and hashall()==images;assert reject(lambda:undo(n,r,rev=u["global_revision"]))
 # New actual user note blocks old undo.
 a["expected_revision"]=u["global_revision"];r=apply(n,a,pre(n,a))
 n.call("asset","edit",r["asset_id"],"1",j({"quick_note":"user-added after grouping"}))
 now=n.call("health")["global_revision"];assert reject(lambda:undo(n,r,rev=now));assert n.query("select quick_note from assets")==[("user-added after grouping",)] and formal(n)==[1,2,2,0,0,0] and hashall()==images
 print(j({"layout":lay,"explicit_group_1asset_2deployments":True,"same_version_alias_different_publisher_product_and_nested_refused":True,"previews_zero_formal":True,"locked_distinct_entries":True,"actual_undo":True,"old_undo_new_note_preserved":True,"all_source_bytes_same":True}),flush=True)
# physical file replaced between preview/apply
for mode in ("replaced_file","replaced_dir","modified_resource","old_pin","partial"):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,a,leaf=make(base,"en",1 if mode=="partial" else 32)
 if mode=="partial":assert reject(lambda:pre(n,a))
 elif mode=="old_pin":
  target=n.formal("discovery.entry_leads",dict(root_id=a["root_id"],session_id=a["session_id"],expected_revision=a["expected_revision"],relative_folder="1.0",include_local_labels=True))["items"][0]["manual_target"]
  pp=dict(scan_id=a["session_id"],candidate_id=target,kind="component",independent=False,expected_revision=a["expected_revision"])
  px=n.call("review","pin-preview",j(pp));res=n.call("review","pin-apply",j(pp|dict(digest=px["digest"],confirm=True)));a["expected_revision"]=res["global_revision"]
  assert reject(lambda:pre(n,a))
 else:
  preview=pre(n,a);f=root/a["entry_paths"][0]
  if mode=="replaced_file":b=f.read_bytes();f.rename(f.with_name("preserved.bin"));f.write_bytes(b)
  if mode=="replaced_dir":d=f.parent;d.rename(d.with_name("old-dir"));d.mkdir();(d.with_name("old-dir")/leaf).rename(f)
  if mode=="modified_resource":f.write_bytes(pe("Changed Product","Example Publisher","1.0"))
  assert reject(lambda:apply(n,a,preview))
 assert formal(n)==[0]*6
 print(j({"case":mode,"rejected":True,"formal_counts":formal(n)}),flush=True)

# Two processes try the same old digest concurrently; only one may create.
from concurrent.futures import ThreadPoolExecutor
base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,a,leaf=make(base,"en");p=pre(n,a)
def try_apply(_):
 try:return apply(n,a,p)
 except ValueError:return None
with ThreadPoolExecutor(max_workers=2) as pool:success=[r for r in pool.map(try_apply,range(2)) if r]
assert len(success)==1 and formal(n)==[1,2,2,0,0,0]
undo(n,success[0]);assert formal(n)==[0]*6
print(j({"concurrent_same_digest_successes":len(success),"unselected_third_version_not_created":True,"final_formal":formal(n)}),flush=True)

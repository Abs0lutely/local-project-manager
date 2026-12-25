import tempfile,sys,json,hashlib,os,zipfile,sqlite3
from pathlib import Path
exe=Path(sys.argv[1]).resolve();q=Path(sys.argv[2]).resolve();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(fn):
 try:fn()
 except ValueError:return True
 return False
out=[]
for layout in ("en","zh"):
 with tempfile.TemporaryDirectory(prefix="pd-r19-") as temp:
  base=Path(temp);r,f=b.exact_case(None,generate,base,layout,19,"fresh");x=f.expect["checks"]
  oracle=json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R19-{layout}-fresh-expect.json').read_text());assert f.expect==oracle
  z,project=x["archive_deployment_link"];sevenz=next(i for i in x["archive_complete"] if i!=z);rar=x["archive_protected_partial"]
  physical={p:hashlib.sha256((r/p).read_bytes()).hexdigest() for p in [z,sevenz,rar]}
  with zipfile.ZipFile(r/z) as pack:assert pack.testzip() is None and all(pack.read(name)==(r/project/name).read_bytes() for name in pack.namelist())
  n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"]
  def counts():return [n.query("select count(*) from "+t)[0][0] for t in ("assets","deployments","shared_resources","resource_file_identities","resource_file_aliases","archive_package_details","asset_relations")]
  def view(s,labels=True):return n.call("archive","status",json.dumps({"root_id":rid,"session_id":s,"include_local_labels":labels}))
  s,rows,_,_=n.cycle(rid);sid=s["session_id"];assert counts()==[0,0,0,0,0,0,0]
  st=view(sid);a={v["aliases"][0]:v for v in st["items"]};assert set(a)=={z,sevenz,rar} and not st["can_register"],st
  assert a[z]["health_status"]=="complete" and a[z]["payload_verified"] and a[z]["link_target"]==project and a[z]["link_state"]=="exact_match"
  assert a[sevenz]["health_status"]=="complete" and not a[sevenz]["payload_verified"] and a[sevenz]["integrity_basis"]=="7z_header_crc_structure_only" and a[sevenz]["link_target"] is None
  assert a[rar]["health_status"]=="partial_missing" and a[rar]["protected"] and not a[rar]["payload_verified"]
  assert all(v["reclaimable_bytes"] is None for v in st["items"])
  anon=view(sid,False);assert all(v["name"] is None and v["aliases"] is None and v["link_target"] is None for v in anon["items"])
  i={"root_id":rid,"session_id":sid,"expected_revision":st["revision"]};assert reject(lambda:n.call("archive","preview",json.dumps(i)))
  intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":st["revision"]},"action":"accept"}
  pre=n.call("review","preview",json.dumps(intent));assert pre["eligible_before_disk_check"]==1
  n.call("review","apply",json.dumps(intent|{"digest":pre["digest"],"confirm":True}));assert counts()==[1,1,0,0,0,0,0]
  assert view(sid)["can_register"]
  def pre():
   i={"root_id":rid,"session_id":sid,"expected_revision":view(sid)["revision"]};p=n.call("archive","preview",json.dumps(i));assert p["new_resources"]==3 and p["new_relations"]==1 and p["new_assets"]==0;return i,p
  def apply(i,p,confirm=True):return n.call("archive","apply",json.dumps(i|{"digest":p["digest"],"confirm":confirm}))
  i,p=pre();assert reject(lambda:apply(i,p,False)) and reject(lambda:apply(i,p|{"digest":"0"*64})) and counts()==[1,1,0,0,0,0,0]
  res=apply(i,p);assert counts()==[1,1,3,3,3,3,1] and reject(lambda:apply(i,p))
  n.call("review","undo",json.dumps({"batch_id":res["batch_id"],"expected_revision":res["global_revision"],"confirm":True}));assert counts()==[1,1,0,0,0,0,0]
  i,p=pre();res=apply(i,p);assert counts()==[1,1,3,3,3,3,1]
  db=n.query("SELECT s.id,i.file_index,s.resource_type,s.protection_level,a.archive_format,a.health_status,a.integrity_basis,a.payload_verified,a.linked_deployment_id,p.relative_path,a.receipt_json FROM shared_resources s JOIN resource_file_identities i ON i.resource_id=s.id JOIN archive_package_details a ON a.resource_id=s.id JOIN resource_file_aliases p ON p.resource_id=s.id ORDER BY p.relative_path")
  m={v[9]:v for v in db}
  assert all(v[2:4]==("archive_package","protected") and int(v[1],16)==(r/v[9]).stat().st_ino and json.loads(v[10])["receipt"]["sha256"]==physical[v[9]] for v in db)
  did,aid=n.query("SELECT id,asset_id FROM deployments")[0]
  assert m[z][4:9]==("zip","complete","zip_flat_members_crc_and_bytes_verified",1,did)
  assert m[sevenz][4:9]==("7z","complete","7z_header_crc_structure_only",0,None)
  assert m[rar][4:9]==("rar","partial_missing","rar_multipart_unverified",0,None)
  edge=n.query("select source_asset_id,target_resource_id,relation_type,link_mechanism,evidence_json from asset_relations")[0]
  assert edge[:4]==(aid,m[z][0],"uses_resource","explicit") and json.loads(edge[4])[0]["deployment_id"]==did and json.loads(edge[4])[0]["archive_link"]["target"]==project
  assert n.call("search")["total_assets"]==1 and n.call("asset","show",aid)["archive_packages"][0]["linked_deployment_id"]==did
  assert all(not v["historical"] for v in [view(sid)]) and all(v["status"]=="registered" for v in view(sid)["items"])
  s2,*_=n.cycle(rid);sid2=s2["session_id"];st2=view(sid2);assert all(v["status"]=="registered" for v in st2["items"]) and not st2["can_register"] and not st2["historical"],st2
  assert n.query("SELECT s.id,i.file_index,s.resource_type,s.protection_level,a.archive_format,a.health_status,a.integrity_basis,a.payload_verified,a.linked_deployment_id,p.relative_path,a.receipt_json FROM shared_resources s JOIN resource_file_identities i ON i.resource_id=s.id JOIN archive_package_details a ON a.resource_id=s.id JOIN resource_file_aliases p ON p.resource_id=s.id ORDER BY p.relative_path")==db
  assert n.call("resource","status",json.dumps({"root_id":rid,"session_id":sid2,"include_local_labels":True}))["historical"]==[]
  assert reject(lambda:n.call("review","undo",json.dumps({"batch_id":res["batch_id"],"expected_revision":res["global_revision"],"confirm":True})))
  # Physical files preserved, no inferred cleanup.
  assert {p:hashlib.sha256((r/p).read_bytes()).hexdigest() for p in physical}==physical
  out.append({"layout":layout,"original_frozen_expected_exact":True,"zip_actual_crc_payload_and_exact_deployment":True,"sevenz_structure_not_payload":True,"rar_partial_protected":True,"actual_archive_resources":3,"actual_project_assets":1,"actual_deployment_links":1,"formal_sql_rows":[{"relative_path":v[9],"resource_type":v[2],"protection":v[3],"format":v[4],"health":v[5],"integrity":v[6],"payload_verified":bool(v[7]),"exact_deployment_link":bool(v[8])} for v in db],"explicit_confirmation_and_undo":True,"physical_unchanged_cross_round":True,"archive_not_counted_as_model_or_asset":True})
  # Same-identity altered deployed content must never silently relink or erase.
  member=next(p for p in (r/project).iterdir() if p.is_file());before=member.stat();raw=member.read_bytes();member.write_bytes(bytes([raw[0]^1])+raw[1:]);os.utime(member,ns=(before.st_atime_ns,before.st_mtime_ns))
  s3,*_=n.cycle(rid);sid3=s3["session_id"];st3=view(sid3);assert not st3["can_register"] and any(v["status"]=="conflict" for v in st3["items"]) and counts()==[1,1,3,3,3,3,1],st3
  n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[Path(z).parent.as_posix()],"expected_revision":st3["revision"],"confirm":True}))
  s4,*_=n.cycle(rid);st4=view(s4["session_id"],False);assert not st4["can_register"] and len(st4["historical"])==3 and all(v["name"] is None and v["protected"] for v in st4["historical"]) and counts()==[1,1,3,3,3,3,1],st4
  out[-1]["changed_deployment_preserves_existing_relation_and_partial_scope_unknown"]=True
print(json.dumps({"passed":len(out),"cases":out},ensure_ascii=False,indent=2))

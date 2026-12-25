"""Actual V71 protected ZIP + registered deployed member in frozen EN/ZH
R19 layouts, only explicit selected bounded payload verification.
No extraction, cleanup/backup/restore, or file mutation by product."""
import tempfile,sys,json,hashlib,os,zipfile,sqlite3,subprocess,zlib
from pathlib import Path
def j(v):return json.dumps(v,ensure_ascii=False)
def setup(exe,q,base,layout):
 sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
 import audit,generate
 import v52_endpoints as b
 r,f=b.exact_case(None,generate,base,layout,19,"fresh");x=f.expect["checks"]
 oracle=json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R19-{layout}-fresh-expect.json').read_text());assert f.expect==oracle
 z,project=x["archive_deployment_link"];other=next(i for i in x["archive_complete"] if i!=z);rar=x["archive_protected_partial"]
 n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"];s,*_=n.cycle(rid);sid=s["session_id"]
 def view():return n.call("archive","status",j({"root_id":rid,"session_id":sid,"include_local_labels":True}))
 st=view();intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":st["revision"]},"action":"accept"}
 p=n.call("review","preview",j(intent));assert p["eligible_before_disk_check"]==1
 n.call("review","apply",j(intent|{"digest":p["digest"],"confirm":True}))
 i={"root_id":rid,"session_id":sid,"expected_revision":view()["revision"]};p=n.call("archive","preview",j(i));assert p["new_resources"]==3 and p["new_relations"]==1
 n.call("archive","apply",j(i|{"digest":p["digest"],"confirm":True}))
 did,aid,path=n.query("select id,asset_id,canonical_path from deployments")[0]
 resource={p:i for p,i in n.query("select p.relative_path,p.resource_id from resource_file_aliases p")}
 with zipfile.ZipFile(r/z) as pack:
  assert pack.testzip() is None
  chosen=next(i for i in pack.namelist() if i.endswith(".py"))
  assert pack.read(chosen)==(r/project/chosen).read_bytes()
 return n,r,rid,sid,did,aid,path,resource,z,other,rar,project,chosen
def rev(n):return n.query("select global_revision from catalog_meta")[0][0]
def invoke(n,*args):
 p=subprocess.run([str(n.exe),"--json","--data-dir",str(n.d),*map(str,args)],capture_output=True,text=True,timeout=40)
 return json.loads(p.stdout)
def all_tables(n):
 names=n.query("select name from sqlite_master where type='table' and name not like 'sqlite_%' order by name")
 return {name:sorted(n.query('select * from "'+name.replace('"','""')+'"'),key=repr) for name, in names}
def analyze(n,did,path,chosen):
 task=n.call("space","analyze",j({"deployment_id":did,"expected_path":path,"expected_revision":rev(n),"confirm":True,"file_query":chosen,"file_page":1,"file_page_size":20}))["task_id"]
 t=n.call("space","run",task);assert t["status"]=="completed",t
 return t
def case(exe,q,base,layout):
 n,r,rid,sid,did,aid,path,resource,z,other,rar,project,chosen=setup(exe,q,base,layout)
 t=analyze(n,did,path,chosen)
 arg={"task_id":t["task_id"],"expected_revision":rev(n),"inventory_digest":t["result"]["file_inventory"]["inventory_digest"],"path":chosen,"source_resource_id":resource[z],"confirm_read":True}
 listing={k:arg[k] for k in ("task_id","expected_revision")}
 before=all_tables(n)
 files=[r/z,r/project/chosen];original=[(p.read_bytes(),p.stat().st_ino,p.stat().st_mtime_ns) for p in files]
 choices=n.call("space","recovery-sources",j(listing));assert choices["count"]==1 and choices["items"][0]["resource_id"]==resource[z] and choices["historical_only"] and not choices["bytes_read"],choices
 def bad(args):
  v=invoke(n,"space","recovery-verify",j(args));assert not v["ok"],v;assert all_tables(n)==before
  return v["error"]["code"]
 neg=[bad(arg|{"confirm_read":False}),bad(arg|{"confirm_read":None}),bad(arg|{"path":"../"+chosen}),bad(arg|{"path":"missing"}),bad(arg|{"inventory_digest":"0"*64}),bad(arg|{"expected_revision":rev(n)-1}),bad(arg|{"source_resource_id":resource[rar]}),bad(arg|{"source_resource_id":resource[other]})]
 res=n.call("space","recovery-verify",j(arg));p=res["proof"];a,raw=original[0][0],original[1][0]
 assert res["status"]=="exact_bounded_local_member_match" and res["same_volume"] and res["source_and_target_distinct_physical_objects"]
 assert p["direct_byte_equality"] and p["archive_all_members_crc_verified"] and p["archive_sha256"]==hashlib.sha256(a).hexdigest() and p["member_sha256"]==hashlib.sha256(raw).hexdigest() and p["member_crc32"]==f"{zlib.crc32(raw):08x}" and p["member_size"]==len(raw)
 assert p["archive_bytes_read"]==len(a) and p["target_bytes_read"]==len(raw) and len(p["archive_blake3"])==64 and p["member_blake3"]==p["target_blake3"]
 assert all(res[k] is False for k in ("off_volume_backup_verified","whole_deployment_recoverable_verified","redownload_or_rebuild_verified","actual_backup_created","cleanup_authorized","disk_mutation","catalog_mutation")) and res["confirm_token"] is None and not p["content_returned"]
 assert all_tables(n)==before and [(x.read_bytes(),x.stat().st_ino,x.stat().st_mtime_ns) for x in files]==original
 # Exact current metadata before content read; archive altered in place then
 # restored timestamp, old physical receipt must not authorize raw equality.
 stat=files[0].stat();files[0].write_bytes(bytes([a[0]^1])+a[1:]);os.utime(files[0],ns=(stat.st_atime_ns,stat.st_mtime_ns));neg.append(bad(arg))

 return {"layout":layout,"original_R19_exact_oracle":True,"production_registered_source":True,"historical_list_no_payload":True,"archive_bytes":len(a),"member_bytes":len(raw),"sha256":p["member_sha256"],"blake3":p["member_blake3"],"crc32":p["member_crc32"],"direct_equality":True,"different_physical_same_volume":True,"zero_catalog_or_file_writes_by_product":True,"negative_codes":neg,"no_backup_or_cleanup":True}
def independent_negative(exe,q,base,layout,scenario):
 n,r,rid,sid,did,aid,path,resource,z,other,rar,project,chosen=setup(exe,q,base,layout)
 t=analyze(n,did,path,chosen)
 target=r/project/chosen;source=r/z;raw=target.read_bytes()
 def args(t):return {"task_id":t["task_id"],"expected_revision":rev(n),"inventory_digest":t["result"]["file_inventory"]["inventory_digest"],"path":chosen,"source_resource_id":resource[z],"confirm_read":True}
 assert n.call("space","recovery-verify",j(args(t)))["status"]=="exact_bounded_local_member_match"
 if scenario=="target_different_id_equal_bytes":
  target.rename(target.with_name("old-"+target.name));target.write_bytes(raw);assert target.stat().st_ino!=target.with_name("old-"+target.name).stat().st_ino
  # Even a newly verified inventory of the replacement is not original member.
  t=analyze(n,did,path,chosen)
 elif scenario=="target_same_id_changed_bytes_fresh_inventory":
  old=target.stat();target.write_bytes(bytes([raw[0]^1])+raw[1:]);os.utime(target,ns=(old.st_atime_ns,old.st_mtime_ns));assert target.stat().st_ino==old.st_ino and target.stat().st_size==old.st_size
  t=analyze(n,did,path,chosen)
 elif scenario=="source_symlink_replaced":
  source.rename(source.with_name("old-"+source.name));source.symlink_to(source.with_name("old-"+source.name))
 elif scenario=="excluded_current_source_scope":
  n.call("root","set-exclusions",j({"root_id":rid,"paths":[Path(z).parent.as_posix()],"expected_revision":rev(n),"confirm":True}))
  n.cycle(rid);t=analyze(n,did,path,chosen)
 else:raise AssertionError(scenario)
 before=all_tables(n);v=invoke(n,"space","recovery-verify",j(args(t)));assert not v["ok"],v
 assert all_tables(n)==before
 return {"layout":layout,"independent_negative":scenario,"error":v["error"]["code"],"otherwise_valid_production_fixture":True,"zero_catalog_write":True}
if __name__=="__main__":
 exe,q=Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve()
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v107-") as base:print(j(case(exe,q,Path(base),layout)),flush=True)
  for scenario in ("target_different_id_equal_bytes","target_same_id_changed_bytes_fresh_inventory","source_symlink_replaced","excluded_current_source_scope"):
   with tempfile.TemporaryDirectory(prefix="pd-v107-negative-") as base:print(j(independent_negative(exe,q,Path(base),layout,scenario)),flush=True)

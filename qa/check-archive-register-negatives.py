import tempfile,sys,json,os,shutil,zipfile,struct
from pathlib import Path
exe=Path(sys.argv[1]).resolve();q=Path(sys.argv[2]).resolve();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(fn):
 try:fn()
 except ValueError:return True
 return False
def crc_damage(path):
 with zipfile.ZipFile(path) as z:
  i=z.infolist()[0];start=i.header_offset
 raw=bytearray(path.read_bytes());fn,extra=struct.unpack_from("<HH",raw,start+26);offset=start+30+fn+extra;raw[offset]^=1
 st=path.stat();path.write_bytes(raw);os.utime(path,ns=(st.st_atime_ns,st.st_mtime_ns))
 assert path.stat().st_ino==st.st_ino and path.stat().st_mtime_ns==st.st_mtime_ns
out=[]
for mode in ("archive_same_id_crc_changed","same_byte_archive_replaced","target_same_id_bytes_changed","archive_symlink","active_scan","root_replaced",
             "manual_classification_lock","corrupt_zip_unknown","ambiguous_two_targets","traversal_ignored","invalid_rar_unknown","damaged_7z_unknown",
             "large_unknown_protected","alias_and_equal_copy_distinct","deflate_full_payload_but_no_guess_link"):
 with tempfile.TemporaryDirectory(prefix="pd-r19-control-") as temp:
  base=Path(temp);r,f=b.exact_case(None,generate,base,"en",19,"fresh")
  x=f.expect["checks"];z,project=x["archive_deployment_link"];rar=x["archive_protected_partial"];sz=next(i for i in x["archive_complete"] if i!=z)
  target=r/project;zp=r/z
  extra=None
  if mode=="corrupt_zip_unknown":crc_damage(zp)
  if mode=="ambiguous_two_targets":shutil.copytree(target,r/"AnotherExtractedProject")
  if mode=="traversal_ignored":
   extra=zp.parent/"traversal.zip"
   with zipfile.ZipFile(extra,"w") as a:a.writestr("../outside-lab.txt","synthetic data only")
  if mode=="invalid_rar_unknown":(r/rar).write_bytes(b"not a rar header")
  if mode=="damaged_7z_unknown":
   raw=bytearray((r/sz).read_bytes());raw[8]^=1;(r/sz).write_bytes(raw)
  if mode=="large_unknown_protected":
   extra=zp.parent/"large.zip"
   with extra.open("wb") as w:w.seek(5*1024*1024);w.write(b"synthetic")
  if mode=="alias_and_equal_copy_distinct":
   alias=zp.parent/"same-file-alias.zip";copy=zp.parent/"independent-copy.zip";os.link(zp,alias);shutil.copyfile(zp,copy)
  if mode=="deflate_full_payload_but_no_guess_link":
   extra=zp.parent/"deflate.zip"
   with zipfile.ZipFile(extra,"w",compression=zipfile.ZIP_DEFLATED) as a:
    for p in sorted(target.iterdir()):a.write(p,arcname=p.name)
  n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"];s,rows,*_=n.cycle(rid);sid=s["session_id"]
  def view():return n.call("archive","status",json.dumps({"root_id":rid,"session_id":sid,"include_local_labels":True}))
  # All genuine project candidates registered via ordinary review; no archive is an asset.
  it={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":view()["revision"]},"action":"accept"}
  pre=n.call("review","preview",json.dumps(it));n.call("review","apply",json.dumps(it|{"digest":pre["digest"],"confirm":True}))
  st=view()
  if mode=="manual_classification_lock":
   row=next(a for a in rows if a["path"]==z)
   pin={"scan_id":sid,"candidate_id":row["candidate_id"],"kind":"archive","independent":False,"expected_revision":st["revision"]}
   p=n.call("review","pin-preview",json.dumps(pin));n.call("review","pin-apply",json.dumps(pin|{"digest":p["digest"],"confirm":True}))
   s2,*_=n.cycle(rid);sid=s2["session_id"];st=view();assert not st["can_register"] and n.query("select count(*) from user_overrides")==[(1,)]
   assert reject(lambda:n.call("archive","preview",json.dumps({"root_id":rid,"session_id":sid,"expected_revision":st["revision"]}))) and n.query("select count(*) from archive_package_details")==[(0,)]
   out.append({"case":mode,"ordinary_pin_retained_after_scan":True,"no_archive_registration":True});continue
  i={"root_id":rid,"session_id":sid,"expected_revision":st["revision"]};p=n.call("archive","preview",json.dumps(i))
  apply=lambda:n.call("archive","apply",json.dumps(i|{"digest":p["digest"],"confirm":True}))
  if mode in ("archive_same_id_crc_changed","same_byte_archive_replaced","target_same_id_bytes_changed","archive_symlink","active_scan","root_replaced"):
   if mode=="archive_same_id_crc_changed":crc_damage(zp)
   elif mode=="same_byte_archive_replaced":zp.rename(base/"old.zip");shutil.copyfile(base/"old.zip",zp)
   elif mode=="target_same_id_bytes_changed":
    v=target/"server.py";a=v.stat();raw=v.read_bytes();v.write_bytes(bytes([raw[0]^1])+raw[1:]);os.utime(v,ns=(a.st_atime_ns,a.st_mtime_ns));assert a.st_ino==v.stat().st_ino and a.st_mtime_ns==v.stat().st_mtime_ns
   elif mode=="archive_symlink":zp.rename(base/"outside.zip");zp.symlink_to(base/"outside.zip")
   elif mode=="active_scan":n.prepare(rid)
   elif mode=="root_replaced":r.rename(base/"old-tree");shutil.copytree(base/"old-tree",r)
   assert reject(apply) and n.query("select count(*) from archive_package_details")==[(0,)] and n.query("select count(*) from asset_relations")==[(0,)],mode
   out.append({"case":mode,"actual_commit_rejected":True,"no_archive_or_link_created":True});continue
  result=apply();db=n.query("SELECT s.id,p.relative_path,s.protection_level,a.health_status,a.payload_verified,a.linked_deployment_id,a.integrity_basis,a.receipt_json FROM shared_resources s JOIN archive_package_details a ON a.resource_id=s.id JOIN resource_file_aliases p ON p.resource_id=s.id")
  m={v[1]:v for v in db};assert all(v[2]=="protected" for v in db)
  if mode=="corrupt_zip_unknown":assert m[z][3:6]==("unknown",0,None)
  if mode=="ambiguous_two_targets":assert m[z][5] is None and result["new_relations"]==0 and n.query("select count(*) from assets")==[(2,)]
  if mode=="traversal_ignored":assert m[extra.relative_to(r).as_posix()][3:6]==("unknown",0,None) and not (r/"outside-lab.txt").exists() and not (base/"outside-lab.txt").exists()
  if mode=="invalid_rar_unknown":assert m[rar][3:6]==("unknown",0,None)
  if mode=="damaged_7z_unknown":assert m[sz][3:6]==("unknown",0,None)
  if mode=="large_unknown_protected":
   v=m[extra.relative_to(r).as_posix()];assert v[3:7]==("unknown",0,None,"full_byte_budget_exceeded") and json.loads(v[7])["receipt"]["sha256"] is None
  if mode=="alias_and_equal_copy_distinct":
   a=m[alias.relative_to(r).as_posix()];c=m[copy.relative_to(r).as_posix()];assert a[0]==m[z][0] and c[0]!=m[z][0] and result["new_resources"]==4 and result["new_relations"]==2
  if mode=="deflate_full_payload_but_no_guess_link":
   v=m[extra.relative_to(r).as_posix()];assert v[3:6]==("complete",1,None),"bounded deflate content proved, no old scanner relation; do not guess"
  out.append({"case":mode,"protected_formal_data":True,"explicit_no_unproven_association_or_duplicate_identity":True})
print(json.dumps({"passed":len(out),"cases":out},indent=2))

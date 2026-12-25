import tempfile,sys,json,hashlib,os,shutil
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
def reject(f):
 try:f()
 except ValueError:return True
 return False
out=[]
for mode in ("same_id_bytes_restored_mtime","file_replaced","symlink_replacement","root_replaced","active_scan","explicit_exclusion","foreign_path","alternative_entry","config_file","hardlink_duplicate","same_name_distinct_files"):
 with tempfile.TemporaryDirectory(prefix="pd-r12-negative-") as t:
  base=Path(t);r,f=b.exact_case(None,generate,base,"en",12,"fresh");script=next(x["path"] for x in f.expect["main"] if x["kind"]=="script");path=r/script
  marker=base/"do-not-execute";path.write_text("from pathlib import Path\nPath("+repr(str(marker))+").touch()\n")
  # Same-name independent file, or physical alias, present in initial actual scan.
  if mode in ("hardlink_duplicate","same_name_distinct_files"):
   alt=r/"other"/path.name;alt.parent.mkdir()
   if mode=="hardlink_duplicate":os.link(path,alt)
   else:shutil.copyfile(path,alt)
  n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"];s,*_=n.cycle(rid)
  def arg(p):return {"display_name":p.name,"kind":"cli_tool","delivery_form":"single_file","root_path":str(p),"entrypoint":str(p)}
  def preview(i):return n.call("asset","manual-preview",json.dumps(i))
  def apply(i,p):return n.call("asset","create-manual",json.dumps(i|{"expected_revision":p["expected_revision"],"digest":p["digest"],"confirm":True}))
  i=arg(path);p=preview(i)
  if mode=="same_id_bytes_restored_mtime":
   st=path.stat();old=path.read_bytes();path.write_bytes(old.replace(b"touch()",b"mkdir()"));os.utime(path,ns=(st.st_atime_ns,st.st_mtime_ns));assert path.stat().st_ino==st.st_ino and path.stat().st_mtime_ns==st.st_mtime_ns and path.stat().st_size==st.st_size
  elif mode=="file_replaced":path.rename(base/"retired.py");shutil.copyfile(base/"retired.py",path)
  elif mode=="symlink_replacement":path.rename(base/"retired.py");path.symlink_to(base/"retired.py")
  elif mode=="root_replaced":r.rename(base/"retired-root");shutil.copytree(base/"retired-root",r)
  elif mode=="active_scan":n.prepare(rid)
  elif mode=="explicit_exclusion":
   n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[script],"expected_revision":p["expected_revision"],"confirm":True}))
  elif mode=="foreign_path":
   ext=base/"outside.py";ext.write_text("# outside");assert reject(lambda:preview(arg(ext)));i=arg(ext)
  elif mode=="alternative_entry":
   i["entrypoint"]=str(r/"PyServer/server.py");assert reject(lambda:preview(i))
  elif mode=="config_file":
   conf=r/f.expect["checks"]["must_not_main"][0]/"arbitrary.json";i=arg(conf);assert reject(lambda:preview(i))
  elif mode in ("hardlink_duplicate","same_name_distinct_files"):
   apply(i,p);assert n.query("select count(*) from assets")==[(1,)]
   i=arg(alt)
   if mode=="same_name_distinct_files":
    apply(i,preview(i));assert n.query("select count(*) from assets")==[(2,)] and not marker.exists()
    out.append({"case":mode,"distinct_same_name_two_assets":True,"not_executed":True});continue
   assert reject(lambda:preview(i))
  old=n.query("select id,kind,revision from assets")
  assert reject(lambda:apply(i,p)) and n.query("select id,kind,revision from assets")==old and not marker.exists(),mode
  out.append({"case":mode,"rejected":True,"existing_asset_rows_unchanged":True,"not_executed":True})
print(json.dumps({"passed":len(out),"cases":out},indent=2))

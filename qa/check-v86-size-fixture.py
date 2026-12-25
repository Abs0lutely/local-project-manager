"""Exact byte sizes from real registered files, not injected measurements."""
import argparse,importlib.util,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location("driver",Path(__file__).with_name("check-at-lib-02.py"));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
SIZES={"zero":0,"one":1,"last-b":1023,"kib":1024,"tiny-ntfs":33487,"mib":1048576,"unknown":321}
def fixture(exe,base,layout):
 n=m.Driver(exe,base);root=base/("scope" if layout=="en" else "中文 资料/深层 目录");root.mkdir(parents=True)
 paths={}
 for key,size in SIZES.items():
  file=root/((key if layout=="en" else "文件 "+key)+".py");file.write_bytes(b"#"*size);paths[key]=file
 rid=n.call("root","add",root,"--depth","32")["root_id"];sc=n.call("discovery","scan",rid,"--confirm");assert sc["staging"]["baseline_advanced"],sc
 ids={}
 for key,file in paths.items():
  p={"display_name":file.name,"kind":"cli_tool","delivery_form":"single_file","root_path":str(file),"entrypoint":str(file)}
  preview=n.call("asset","manual-preview",m.j(p));res=n.call("asset","create-manual",m.j(dict(p,expected_revision=preview["expected_revision"],digest=preview["digest"],confirm=True)))
  ids[key]=res["asset_id"]
 return n,paths,ids,rid
def measure(n,aid):
 return n.call("size","measure",m.j({"asset_id":aid,"expected_revision":n.rev(),"confirm":True}))
def check(exe,base,layout):
 n,paths,ids,rid=fixture(exe,base,layout)
 for key,aid in ids.items():
  if key!="unknown":
   r=measure(n,aid);assert r["logical_bytes"]==SIZES[key],(key,r)
  else:assert n.call("size","status",aid)["logical_bytes"] is None
 before=n.sql("select id,last_verified_run_at from deployments")
 # decimal threshold 0 strictly >0 excludes exact 0 and unknown.
 f=n.call("views","save",m.j({"name":"positive only","filter":{"min_size_bytes":1},"expected_revision":n.rev(),"confirm":True}))
 hit=n.call("search","--saved-view",f["id"]);assert {v["id"] for v in hit["items"]}=={ids[k] for k in ids if k not in ("zero","unknown")},hit
 assert {v["id"] for v in hit["unknown_size_items"]}=={ids["unknown"]}
 assert n.sql("select id,last_verified_run_at from deployments")==before and not n.sql("pragma foreign_key_check")
 return {"layout":layout,"actual_sizes":SIZES,"known_measured":6,"unknown_null":True,"decimal_strict_filter":True,"runtime_unchanged":True}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);args=p.parse_args();res=[]
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v86-size-") as t:res.append(check(args.exe,Path(t),layout))
 print(m.j({"passed":len(res),"results":res}))

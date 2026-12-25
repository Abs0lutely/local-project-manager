"""Actual CLI/current complete scan, explicit single-CFG probe, synthetic inert inputs."""
import importlib.util,sys,tempfile,json,hashlib,os,sqlite3
from pathlib import Path
def load(name):
 p=Path(__file__).with_name(name+".py");s=importlib.util.spec_from_file_location(name,p);m=importlib.util.module_from_spec(s);s.loader.exec_module(m);return m
a=load("check-at-lib-02");f=load("make-v92-jpackage-fixtures")
SENTINEL="SYNTHETIC_CONFIG_PRIVATE_VALUE_SHOULD_NEVER_APPEAR_358d"
def content(ref=None,tail="",header="[Application]"):
 return (header+"\napp.classpath=$APPDIR/example.jar\n"+("" if ref is None else "app.runtime="+ref+"\n")+"[JavaOptions]\njava-options=-Dprivate.fixture="+SENTINEL+"\n"+tail).encode()
def setup(exe,base,layout):
 n=a.Driver(exe,base);root=base/"scope";root.mkdir();outer=base/"outside";outer.mkdir();secret=outer/"unknown-runtime.txt";secret.write_text("PRIVATE_OUTSIDE_PATH_SENTINEL_not_read")
 cases={
 "same_root":(content("$ROOTDIR/runtime"),"explicit_same_image"),
 "same_bindir":(content("$BINDIR\\runtime"),"explicit_same_image"),
 "none":(content(),"not_declared"),
 "external":(content(str(secret)),"unsupported_reference"),
 "escape":(content("$ROOTDIR/../outside"),"unsupported_reference"),
 "env":(content("$JAVA_HOME"),"unsupported_reference"),
 "other":(content("$ROOTDIR/other-runtime"),"unsupported_reference"),
 "duplicate":(content("$ROOTDIR/runtime", "[Application]\napp.runtime=$ROOTDIR/runtime\n"),"invalid_or_ambiguous"),
 "duplicate_key":(content("$ROOTDIR/runtime").replace(b"[JavaOptions]",b"app.runtime=$BINDIR/runtime\n[JavaOptions]"),"invalid_or_ambiguous"),
 "wrong_section":(content(None,"app.runtime=$ROOTDIR/runtime\n"),"invalid_or_ambiguous"),
 "whitespace":(content("$ROOTDIR/runtime").replace(b"app.runtime=",b" app.runtime="),"invalid_or_ambiguous"),
 "unknown_section":(content("$ROOTDIR/runtime",header="[application]"),"invalid_or_ambiguous"),
 "invalid_encoding":(content("$ROOTDIR/runtime")+b"\xff\xff","invalid_or_ambiguous"),
 "oversize":(content("$ROOTDIR/runtime")+b"x"*9000,"unknown_unreadable"),
 "link_after":(content("$ROOTDIR/runtime"),"explicit_same_image"),
 "replace_after":(content("$ROOTDIR/runtime"),"explicit_same_image"),
 "current_update":(content("$ROOTDIR/runtime"),"explicit_same_image"),
 "multiple":(content("$ROOTDIR/runtime"),"explicit_same_image"),
 }
 paths={};oracle={}
 for k,(raw,want) in cases.items():
  name=k if layout=="en" else "中文 测试 "+k
  m=f.image(root/name,launcher="ExampleApp" if layout=="en" else "示例 应用",with_java=True);Path(m["cfg"]).write_bytes(raw);paths[k]=m;oracle[k]=want
 # Second paired launcher in the same image, with a distinct declaration.
 m=paths["multiple"];r=Path(m["root"]);(r/"Second.exe").write_bytes(f.pe("second launcher inert"));(r/"app"/"Second.cfg").write_bytes(content("$JAVA_HOME"))
 # An unrelated CFG has no root-level paired launcher. The probe cannot request it.
 (r/"app"/"unpaired.cfg").write_bytes(content("$ROOTDIR/runtime"))
 rid=n.call("root","add",str(root),"--depth","32")["root_id"];scan=n.call("discovery","scan",rid,"--confirm");sid=scan["session_id"];assert scan["coverage_complete"],scan
 req=dict(root_id=rid,session_id=sid,include_local_labels=True)
 result=n.call("java-runtime","status",a.j(req));assert result["state"]=="observed" and len(result["items"])==len(paths),result
 by={Path(x["image_path"]).name:x for x in result["items"]}
 items={k:by[Path(v["root"]).name] for k,v in paths.items()}
 return n,root,paths,rid,sid,items,oracle,secret
def args(n,rid,sid,v,entry):
 return dict(root_id=rid,session_id=sid,proposal_id=v["proposal_id"],launcher_path=entry,expected_revision=n.rev(),include_local_labels=True,confirm_read_runtime_field=True)
def probe(n,p):return n.call("java-runtime","config-probe",a.j(p))
def snapshot(n):
 return {k:n.sql("select * from "+k+" order by rowid") for k in ("assets","deployments","entrypoints","environments","asset_relations","review_batches","operation_journal","scan_sessions","confirm_tokens")}
def no_leak(x):assert SENTINEL not in a.j(x) and "PRIVATE_OUTSIDE_PATH_SENTINEL" not in a.j(x) and "unknown-runtime.txt" not in a.j(x)
def run(exe,base,layout):
 n,root,paths,rid,sid,items,oracle,secret=setup(exe,base,layout)
 for v in items.values():assert v["layout"]["configuration_contents_read"] is False and v["layout"]["runtime_verified"] is False
 before=snapshot(n);dbhash=hashlib.sha256((n.catalog/"catalog.sqlite3").read_bytes()).hexdigest();seen=0
 for k,v in items.items():
  entry=next(x["entry"]["path"] for x in v["layout"]["launchers"] if not x["entry"]["path"].endswith("Second.exe"));p=args(n,rid,sid,v,entry)
  if k=="same_root":
   assert not n.invoke("java-runtime","config-probe",a.j(p|{"confirm_read_runtime_field":False}))["ok"]
   assert not n.invoke("java-runtime","config-probe",a.j(p|{"launcher_path":"../outside"}))["ok"]
   assert not n.invoke("java-runtime","config-probe",a.j(p|{"proposal_id":"0"*64}))["ok"]
   assert not n.invoke("java-runtime","config-probe",a.j(p|{"expected_revision":p["expected_revision"]-1}))["ok"]
  res=probe(n,p);assert res["state"]==oracle[k],(k,res);assert res["runtime_verified"] is False and res["launcher_runtime_selection_known"] is False and not res["automatic_registration"] and not res["catalog_mutation"] and not res["disk_mutation"]
  if res["state"]=="explicit_same_image":assert res["static_referenced_runtime"]==v["runtime_path"]
  else:assert res["static_referenced_runtime"] is None
  if k=="oversize":assert res["configuration_contents_read"] is None and "read_bytes" not in res
  else:assert res["configuration_contents_read"] is True and 0<res["read_bytes"]<=8192
  no_leak(res);seen+=1
  if k=="multiple":
   second=next(x["entry"]["path"] for x in v["layout"]["launchers"] if x["entry"]["path"].endswith("Second.exe"))
   assert probe(n,p|{"launcher_path":second})["state"]=="unsupported_reference"
   assert not n.invoke("java-runtime","config-probe",a.j(p|{"launcher_path":str(Path(entry).parent/"unpaired.exe")}))["ok"]
 assert snapshot(n)==before and hashlib.sha256((n.catalog/"catalog.sqlite3").read_bytes()).hexdigest()==dbhash
 no_leak(before);assert secret.read_text()=="PRIVATE_OUTSIDE_PATH_SENTINEL_not_read"
 # Replace/hardlink after complete observation. No old evidence is reused.
 for k in ("link_after","replace_after"):
  v=items[k];p=args(n,rid,sid,v,v["layout"]["launchers"][0]["entry"]["path"]);cfg=Path(paths[k]["cfg"])
  if k=="link_after":os.link(cfg,base/"outside"/"link.cfg")
  else:
   raw=cfg.read_bytes();cfg.rename(base/"outside"/"old.cfg");cfg.write_bytes(raw)
  assert not n.invoke("java-runtime","config-probe",a.j(p))["ok"]
 # If same file bytes change at same size, do not claim the historical
 # content was read. The explicit live probe reports current declaration.
 v=items["current_update"];p=args(n,rid,sid,v,v["layout"]["launchers"][0]["entry"]["path"]);cfg=Path(paths["current_update"]["cfg"]);raw=cfg.read_bytes();changed=raw.replace(b"$ROOTDIR/runtime",b"$ROOTDIR/another")
 assert len(changed)==len(raw);cfg.write_bytes(changed)
 r=probe(n,p);assert r["state"]=="unsupported_reference" and r["basis"]=="explicit_current_local_configuration_probe_v121"
 assert snapshot(n)==before and hashlib.sha256((n.catalog/"catalog.sqlite3").read_bytes()).hexdigest()==dbhash
 print(a.j({"layout":layout,"actual_cfgs":seen,"explicit_config_only":True,"same_root_and_bindir":True,"no_declared_field_not_runtime_selection":True,"unsupported_and_invalid_states_distinct":True,"multiple_launcher_separate":True,"old_scope_revision_unobserved_denied":True,"hardlink_swap_and_oversize_refused":True,"same_size_current_field_not_historical":True,"catalog_byte_identical":True,"no_private_payload_retained":True,"zero_registered_assets":len(n.rows("assets"))}),flush=True)
if __name__=="__main__":
 exe=Path(sys.argv[1]).resolve()
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v121-") as tmp:run(exe,Path(tmp),layout)

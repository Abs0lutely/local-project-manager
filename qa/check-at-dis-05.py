"""Actual formal import_pack via production CLI, not rules.simulate.
Every negative is inert, bounded and never executed. No user files.
"""
import argparse,copy,hashlib,importlib.util,json,subprocess,sys,tempfile,time,shutil
from pathlib import Path
spec=importlib.util.spec_from_file_location("driver",Path(__file__).with_name("check-at-lib-02.py"));d=importlib.util.module_from_spec(spec);spec.loader.exec_module(d)
def j(x):return json.dumps(x,ensure_ascii=False)
def manifest(pack="example.fixture",version="1.0.0"):
 return {"schema_version":"1.0","min_app_version":"0.1.0","pack_id":pack,"version":version,"name":"Synthetic rule / 合成规则","author":"QA","rules":[{"id":"fixture.marker","priority_tier":"personal","target_kind":"package","target_delivery":"repack","confidence":0.92,"when":{"file_exists_any":["Marker.fixture"]},"extract":{"entrypoints":[{"glob":["*.exe"],"default_role":"primary"}]}}]}
def yaml_pack():
 return '''schema_version: "1.0"
min_app_version: "0.1.0"
pack_id: "example.yaml"
version: "1.0.0"
name: "YAML 合成规则"
author: "QA"
rules:
  - id: "fixture.yaml"
    priority_tier: "personal"
    target_kind: "package"
    target_delivery: "repack"
    confidence: 0.92
    when:
      file_exists_any: ["Marker.fixture"]
    extract:
      entrypoints:
        - glob: ["*.exe"]
          default_role: "primary"
'''
def bad_cases():
 def case(k,v):p=manifest();p["rules"][0]["when"]={k:v};return j(p)
 def edit(fn):p=manifest();fn(p);return j(p)
 nest={"file_exists_any":["Marker.fixture"]}
 for _ in range(15):nest={"not":nest}
 return {
  "condition_depth_15":edit(lambda p:p["rules"][0].update(when=nest)),
  "yaml_depth_40":"a: "+("["*40)+"0"+("]"*40),
  "small_anchor_alias":"a: &a [*a]\n",
  "yaml_1MiB_anchor_prefix":"a: &anchor [x]\nb: *anchor\n#"+("x"*1024*1024),
  "512KiB_plus1":"#"+"z"*(512*1024),
  "overlong_glob_513":case("file_matches_glob",["x"*513]),
  "unknown_raw_backtracking_regex":case("raw_regex",r"(a+)+$"),
  "relative_traversal":case("file_exists_any",["../../Windows/System32/cmd.exe"]),
  "windows_absolute":case("file_exists_any",["C:/Windows/System32/cmd.exe"]),
  "windows_ambiguous_dot_space":case("file_exists_any",[".. /Windows/System32/cmd.exe"]),
  "extract_glob_traversal":edit(lambda p:p["rules"][0]["extract"]["entrypoints"][0].update(glob=["../../*.exe"])),
  "doc_file_traversal":case("doc_contains_any",{"files":["../README.txt"],"keywords":["word"]}),
  "json_filename_traversal":case("json_has_keys",{"file":"../fixture.json","keys":["name"]}),
  "future_schema":edit(lambda p:p.update(schema_version="9.0")),
  "unsupported_min_version":edit(lambda p:p.update(min_app_version="999.0.0")),
  "hook_injection":edit(lambda p:p["rules"][0]["extract"].update(pre_launch_hook="inert")),
  "duplicate_yaml_key":yaml_pack()+"version: '2.0.0'\n",
  "yaml_nonliteral_tag":"!!python/object:invalid {}",
  "reserved_builtin_pack":edit(lambda p:p.update(pack_id="builtin.external")),
  "unknown_field":edit(lambda p:p.update(is_enabled=True)),
  "aggregate_pattern_count":edit(lambda p:p["rules"][0].update(when={"all":[{"file_matches_glob":["x"+str(i) for i in range(64)]} for k in range(5)]})),
  "empty_rules":edit(lambda p:p.update(rules=[])),
  "rule_count_201":edit(lambda p:p.update(rules=[dict(p["rules"][0],id="test-"+str(i)) for i in range(201)])),
 }
TRACE_DENIED=False
TRACE_USED=set()
def request(n,action,p,trace=None):
 global TRACE_DENIED
 args=[str(n.exe),"--json","--data-dir",str(n.catalog),"rules",action+"-json"]
 if trace and not TRACE_DENIED:args=["strace","-f","-qq","-e","trace=%file","-o",str(trace)]+args
 start=time.monotonic()
 proc=subprocess.run(args,input=j(p),text=True,capture_output=True,timeout=5)
 if trace and not TRACE_DENIED:
  if not proc.stdout:
   TRACE_DENIED=True
   trace.with_suffix(".unavailable.txt").write_text(proc.stderr,encoding="utf-8")
   # No tracing permission: test the normal allowed CLI only; no ptrace retry.
   return request(n,action,p,None)
  TRACE_USED.add(trace)
 elapsed=round((time.monotonic()-start)*1000,2)
 v=json.loads(proc.stdout);assert bool(v["ok"])==(proc.returncode==0),(proc.returncode,v)
 return v,elapsed,proc.returncode
def snapshot(n):
 names=("catalog_meta","recognition_rule_packs","assets","deployments","entrypoints","asset_relations","user_overrides","scan_sessions","scan_coverage","scan_roots","discovery_candidates","tasks","operation_journal")
 return {k:n.rows(k) for k in names}
def pack_apply(n,raw,preview,**extra):
 return request(n,"import-pack",{"yaml_content":raw,"expected_revision":preview["expected_revision"],"digest":preview["digest"],"confirm":True,**extra})
def seed(exe,base,layout):
 n=d.Driver(exe,base);root=base/("scope" if layout=="en" else "中文 资料/深层 目录")
 folder=root/("Workshop" if layout=="en" else "合成 工坊");folder.mkdir(parents=True)
 (folder/"Marker.fixture").write_text("inert");(folder/"Launch.exe").write_text("not executable")
 marker=base/"UNEXPECTED_EXECUTION"
 (folder/"server.py").write_text("from pathlib import Path\nPath("+repr(str(marker))+").write_text('unexpected')\n")
 sentinel=base/"outside-sentinel.txt";sentinel.write_text("never read referenced path")
 rid=n.call("root","add",root,"--depth","32")["root_id"]
 n.call("discovery","scan",rid,"--confirm")
 return n,rid,marker,sentinel
def main_case(exe,base,layout,trace_dir):
 n,rid,marker,sentinel=seed(exe,base,layout);before=snapshot(n);sha=hashlib.sha256(sentinel.read_bytes()).hexdigest()
 negatives=[]
 for name,raw in bad_cases().items():
  trace=None
  if name=="relative_traversal" and shutil.which("strace"):
   trace=trace_dir/(layout+"-traversal.strace")
  v,ms,rc=request(n,"import-pack",{"yaml_content":raw},trace)
  assert not v["ok"] and rc==2 and v["error"]["code"]=="ERR_VALIDATION",(name,v)
  assert snapshot(n)==before,name
  if trace in TRACE_USED:
   tr=trace.read_text()
   assert str(n.catalog/"catalog.sqlite3") not in tr and str(sentinel) not in tr and "System32" not in tr,tr
  negatives.append({"case":name,"bytes":len(raw.encode()),"elapsed_ms":ms,"error":v["error"],"exit":rc,"traced_no_catalog_or_target_open":trace in TRACE_USED})
 # Invalid parser result even with absent catalog; positive content absent
 # catalog gets NOT_FOUND, demonstrating parse before any DB open.
 class NoDB:
  exe=n.exe;catalog=base/"missing-catalog"
 for name in ("condition_depth_15","relative_traversal","unknown_raw_backtracking_regex"):
  v,_,_=request(NoDB(),"import-pack",{"yaml_content":bad_cases()[name]})
  assert v["error"]["code"]=="ERR_VALIDATION" and not NoDB.catalog.exists()
 v,_,_=request(NoDB(),"import-preview",{"yaml_content":j(manifest())})
 assert v["error"]["code"]=="ERR_IO_PERMISSION" and not NoDB.catalog.exists()
 # Deliberately use real file entry command for YAML and direct contract for JSON.
 file=base/"valid.yaml";raw=yaml_pack();file.write_text(raw,encoding="utf-8")
 preview=n.call("rules","import-preview",file)
 assert preview["manifest_sha256"]==hashlib.sha256(raw.encode()).hexdigest()
 assert preview["effective_priority"]=="pack" and preview["is_enabled"] is False and snapshot(n)==before
 for mode,expected in [(dict(confirm=False),"ERR_CONFIRM_REQUIRED"),(dict(digest="0"*64),"ERR_STALE_REVISION"),(dict(expected_revision=preview["expected_revision"]+1),"ERR_STALE_REVISION")]:
  v,_,rc=pack_apply(n,raw,preview,**mode);assert v["error"]["code"]==expected and snapshot(n)==before
 v,_,_=pack_apply(n,raw+"\n# changed",preview);assert v["error"]["code"]=="ERR_STALE_REVISION" and snapshot(n)==before
 a=n.call("rules","import",file,"--revision",preview["expected_revision"],"--digest",preview["digest"],"--confirm")
 assert a["is_enabled"] is False and a["source_type"]=="imported" and a["catalog_revision"]==before["catalog_meta"][0][1]+1
 post=snapshot(n)
 assert len(post["recognition_rule_packs"])==1 and post["recognition_rule_packs"][0][7]==raw,post["recognition_rule_packs"]
 assert all(post[k]==before[k] for k in before if k not in ("recognition_rule_packs","operation_journal","catalog_meta"))
 assert len(post["operation_journal"])==len(before["operation_journal"])+1
 assert n.invoke("rules","import-preview",file)["error"]["code"]=="ERR_VALIDATION"
 # A second valid independent JSON package; explicit 512-char glob boundary.
 p=manifest();p["rules"][0]["when"]={"file_matches_glob":["x"*512]};raw2=j(p)
 pv,_,_=request(n,"import-preview",{"yaml_content":raw2});assert pv["ok"],pv
 b,_,_=pack_apply(n,raw2,pv["data"]);assert b["ok"],b
 items=n.call("rules","list")["items"]
 assert len(items)==2 and all(x["source_type"]=="imported" and x["is_enabled"] is False for x in items)
 assert n.sql("select manifest_yaml from recognition_rule_packs order by pack_id")==[(raw2,),(raw,)]
 # No new recognition conclusions on import. Real scan remains builtin-only.
 prev=n.sql("select rule_engine_hash from scan_sessions order by started_at,id")
 sc=n.call("discovery","scan",rid,"--confirm")
 assert sc["staging"]["baseline_advanced"] and len(set(x[0] for x in n.sql("select rule_engine_hash from scan_sessions")))==1
 assert not marker.exists() and hashlib.sha256(sentinel.read_bytes()).hexdigest()==sha
 assert not n.sql("select * from assets") and not n.sql("pragma foreign_key_check")
 print(j({"layout":layout,"formal_import_negative_cases":negatives,"valid_yaml_file_and_json_512_glob_imported":True,"both_disabled":True,"revision_digest_cancel_duplicate_guard":True,"previous_scan_assets_candidates_unchanged_by_import":True,"real_builtin_rescan_same_rule_hash":True,"no_candidate_execution":True,"foreign_keys_ok":True,"parser_rejects_before_missing_catalog_open":True,"system_call_trace_available":not TRACE_DENIED}))
if __name__=="__main__":
 parser=argparse.ArgumentParser();parser.add_argument("exe",type=Path);parser.add_argument("trace_dir",type=Path);args=parser.parse_args()
 for layout in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v84-import-") as tmp:main_case(args.exe,Path(tmp),layout,args.trace_dir)

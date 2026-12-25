"""Development controls, inert synthetic layouts; real CLI -> catalog -> read DTO."""
import sys,os,json,tempfile,sqlite3
from pathlib import Path
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def check(layout):
 base=Path(tempfile.mkdtemp(prefix="v116-leads-",dir=sys.argv[3]));root=base/"fixture";root.mkdir()
 main="音频 转写.exe" if layout=="zh" else "Studio X.exe"; launch="教材解析.bat" if layout=="zh" else "Parse textbooks.bat"
 def put(p,contents=b"inert-never-execute"):
  x=root/p;x.parent.mkdir(exist_ok=True,parents=True);x.write_bytes(contents)
 def project(path):
  put(path+"/package.json",b'{"name":"inert-study","private":true}');put(path+"/main.js",b"// inert")
 def rpc(n,m,arg):return n.call("discovery","query",j({"method":m,"params":arg}))
 put(main);put(launch);put("ignored.txt");put("deep/do-not-read.py",b"PRIVATE-SENTINEL")
 for ver in ["1.7.4","2.7.0"]:
  put(ver+"/"+main);project(ver+"/Resources/units/blue.asar.unpacked/engine")
 for x in ("nearby/engine","no-host/Resources/good.asar.unpacked/engine","wrong-boundary/other/demo.asar.unpacked/engine","2.7.0/Resources/units/external.asar.unpacked-name/engine"):
  project(x)
 put("wrong-boundary/host.exe")
 repo="2.7.0/Resources/units/blue.asar.unpacked/separate";project(repo);put(repo+"/.git/HEAD",b"ref: refs/heads/main")
 n,rid,sid,_=start(base,root);v=n.call("health")["global_revision"]
 def req(**kw):return rpc(n,"discovery.entry_leads",dict(root_id=rid,session_id=sid,expected_revision=v,page_size=100,include_local_labels=True)|kw)
 a=req();assert not a["can_register"] and not a["can_execute"] and a["selected_primary"] is None and a["ownership_verified"] is False
 files=[r for r in a["items"] if r["row_type"]=="observed_file"]
 assert {r["label"] for r in files}=={main,launch} and all(r["entry_role"]=="unknown" and r["manual_target"].startswith("manual-") for r in files),(a,files)
 ids=[next(r["key"] for r in files if r["label"]==main)]
 for version in ("1.7.4","2.7.0"):
  b=req(relative_folder=version);ids.append(next(r["key"] for r in b["items"] if r["label"]==main))
 assert len(set(ids))==3
 anon=req(include_local_labels=False);assert all(r["label"] is None and r.get("manual_target")==None and r.get("relative_folder")==None for r in anon["items"])
 assert main not in j(anon) and launch not in j(anon) and "PRIVATE-SENTINEL" not in j(a)
 assert reject(lambda:req(expected_revision=v-1)) and reject(lambda:req(root_id="not-this-root")) and reject(lambda:req(relative_folder="../x")) and reject(lambda:req(relative_folder="2.7.0",include_local_labels=False))
 assert len(req(page_size=1)["items"])==1
 raw=n.query("select proposed_asset_json,tier from discovery_candidates where scan_id=?",(sid,));rows={json.loads(a)["path"]:t for a,t in raw}
 inner=[ver+"/Resources/units/blue.asar.unpacked/engine" for ver in ("1.7.4","2.7.0")]
 for p in inner:assert p not in rows,(p,rows)
 for p in ("nearby/engine","no-host/Resources/good.asar.unpacked/engine","wrong-boundary/other/demo.asar.unpacked/engine","2.7.0/Resources/units/external.asar.unpacked-name/engine",repo):
  assert rows[p]=="auto_recommended",(p,rows)
 assert not any(f in rows for f in (main,launch))
 excludes=rpc(n,"discovery.exclusions",dict(root_id=rid,session_id=sid,include_local_labels=True,page_size=100))
 assert {i["relative_path"] for i in excludes["items"] if i["reason"]=="embedded_layout_not_independent_evidence"}==set(inner)
 assert counts(n)==[0]*6 and n.query("select count(*) from review_batches")[0][0]==0
 # Preview the existing exact-identity correction, but never save or execute.
 ref=files[0]["manual_target"];pr=n.call("review","pin-preview",j(dict(scan_id=sid,candidate_id=ref,kind="component",independent=False,expected_revision=v)))
 assert pr["will_not_register_asset"] and pr["will_not_launch_or_modify_files"]
 n.cycle(rid);v=n.call("health")["global_revision"]
 assert all(x.get("manual_target") is None for x in req()["items"]),"no manual takeover of historical scan"
 assert counts(n)==[0]*6 and n.query("select count(*) from review_batches")[0][0]==0
 print(j(dict(layout=layout,root_leads=2,distinct_versions_and_root=len(set(ids)),embedded_manifest_exclusions=len(inner),independent_controls=5,withheld_labels=True,stale_and_cross_scope_rejected=True,real_manual_preview=True,historical_manual_targets=0,formal_counts=counts(n),registrations=0)),flush=True)
for lay in ("en","zh"):check(lay)

# Explicit custom directory decision from the previous production CLI survives
# a V116 scan: an old position with a new file ID cannot inherit that decision.
if len(sys.argv)>4:
 old=Path(sys.argv[4]).absolute()
 base=Path(tempfile.mkdtemp(prefix="v116-existing-pin-",dir=sys.argv[3]));root=base/"fixture";engine=root/"Resources/unit.asar.unpacked/engine";engine.mkdir(parents=True)
 (root/"Host.exe").write_bytes(b"inert");(engine/"package.json").write_text("{}");(engine/"main.js").write_text("// inert")
 n=audit.Native(old,base/"db");rid=n.call("root","add",str(root),"--depth","32")["root_id"];sc,_,_,_=n.cycle(rid);sid=sc["session_id"];rel=engine.relative_to(root).as_posix()
 row=n.query("select id,tier from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(sid,rel))[0];assert row[1]=="auto_recommended"
 a=dict(scan_id=sid,candidate_id=row[0],kind="project",independent=True,expected_revision=n.call("health")["global_revision"])
 pre=n.call("review","pin-preview",j(a));n.call("review","pin-apply",j(a|dict(digest=pre["digest"],confirm=True)))
 def rescan():
  sc,_,_,_=n.cycle(rid);r=n.query("select proposed_asset_json,tier from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(sc["session_id"],rel))[0];return json.loads(r[0]),r[1]
 n.exe=exe;r,tier=rescan();assert tier=="pending_review" and r["kind"]=="project" and r["manual_decision"]["state"]=="retained_same_identity" and r["entries"]==[]
 engine.rename(engine.with_name("prior-object-kept"));engine.mkdir();(engine/"package.json").write_text("{}");(engine/"main.js").write_text("// inert")
 r,tier=rescan();assert tier=="pending_review" and r["kind"]=="unknown" and r["manual_decision"]["state"]=="prior_path_identity_changed" and r["entries"]==[]
 assert counts(n)==[0]*6 and n.query("select count(*) from user_overrides")==[(1,)]
 print(j(dict(existing_directory_pin_preserved=True,replacement_identity_not_inherited=True,retained_rule_does_not_recommend=True,formal_counts=counts(n),explicit_fixture_pin_count=1)),flush=True)

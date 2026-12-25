"""Production CLI + SQLite on ordinary inert fixtures using upstream Playwright
registry standard. No candidate execution, real scope registration, no SQL writes."""
import argparse,hashlib,importlib.util,json,os,shutil,tempfile,struct
from pathlib import Path
sp=importlib.util.spec_from_file_location("driver",Path(__file__).with_name("check-at-lib-02.py"));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
j=m.j
PAYLOAD="ffmpeg-win64.exe" if os.name=="nt" else "ffmpeg-linux"
def descriptor(rev="1013"):
 return j({"comment":"standard-format inert fixture","browsers":[{"name":"ffmpeg","revision":rev,"installByDefault":True},{"name":"webkit","revision":"2215","installByDefault":False,"revisionOverrides":{"mac14":"2251","mac14-arm64":"2251"},"baseHash":"a"*64} ]})
def link(root,text,filename=None):
 f=root/".links"/(filename or hashlib.sha1(text.encode()).hexdigest());f.write_bytes(text.encode());return f
def pkg(root,version="1.61.0",rev="1013"):
 root.mkdir(parents=True);(root/"package.json").write_text(j({"name":"playwright-core","version":version}),encoding="utf-8");(root/"browsers.json").write_text(descriptor(rev),encoding="utf-8")
def cache(root,rev):
 d=root/("ffmpeg-"+rev);d.mkdir();(d/"INSTALLATION_COMPLETE").write_bytes(b"");raw=b"INERT fixture; not executable"
 if os.name=="nt":
  stub=bytearray(128);stub[:2]=b"MZ";struct.pack_into("<I",stub,60,88);stub[88:92]=b"PE\0\0";raw=bytes(stub)+raw
 (d/PAYLOAD).write_bytes(raw);return d
def scan(n,rid):
 v=n.call("discovery","scan",rid,"--confirm");assert v["staging"]["baseline_advanced"],v;return v["session_id"]
def request(n,rids,sids,ks=None):
 ks=ks or list(rids);return {"scopes":[{"root_id":rids[k],"session_id":sids[k]} for k in ks],"expected_revision":n.rev(),"include_local_labels":True}
def status(n,rids,sids,ks=None):
 return n.query("discovery.cache_refs",request(n,rids,sids,ks))
def rows(n):return {k:n.rows(k) for k in ("assets","deployments","entrypoints","asset_relations","user_overrides")}
def fixture(exe,base,layout):
 n=m.Driver(exe,base)
 paths={k:base/("scope "+k if layout=="en" else "范围 "+k) for k in ("a","b","c","cache")}
 for k in "abc":pkg(paths[k],rev="1014" if k=="c" else "1013")
 cr=paths["cache"];(cr/".links").mkdir(parents=True)
 ds={k:cache(cr,k) for k in ("1013","1014")}
 links={k:link(cr,str(paths[k])) for k in "abc"}
 rids={k:n.call("root","add",p,"--depth","32")["root_id"] for k,p in paths.items()};sids={k:scan(n,r) for k,r in rids.items()}
 return n,paths,rids,sids,links,ds
def run(exe,base,layout):
 n,paths,rids,sids,links,ds=fixture(exe,base,layout);orig=rows(n);revision=n.rev()
 a=status(n,rids,sids,["a","b","cache"]);assert len(a["items"])==2 and a["unique_physical_cache_objects"]==1,(a,n.sql("select summary_json from scan_sessions"))
 assert a["unknown_count"]==1 and all(x["runtime_verified"] is False and x["ownership_inferred"] is False and x["can_confirm"] is False for x in a["items"])
 b=status(n,rids,sids);assert len(b["items"])==3 and b["unique_physical_cache_objects"]==2 and b["unknown_count"]==0,b
 assert len({i["proposal_id"] for i in b["items"]})==3 and b["auto_registration"] is False and b["runtime_verified"] is False
 assert {i["package"]["absolute"] for i in b["items"]}=={str(paths[k]).replace("\\","/") for k in "abc"}
 assert (ds["1013"]/PAYLOAD).read_bytes()==(ds["1014"]/PAYLOAD).read_bytes() and len({i["cache"]["payload_identity"]["file_id"] for i in b["items"]})==2
 summaries={k:json.loads(n.sql("select summary_json from scan_sessions where id=?",(sid,))[0][0])["playwright_cache_evidence_v91"] for k,sid in sids.items()}
 assert all(v["state"]=="observed" for v in summaries.values()),summaries
 assert len(summaries["cache"]["links"])==3 and len(summaries["cache"]["caches"])==2
 assert str(paths["a"]) not in j(summaries["cache"]) and all(v["marker_receipt"]["size"]==0 for v in summaries["cache"]["caches"])
 for k in rids:
  public=n.query("discovery.overview",{"root_id":rids[k],"session_id":sids[k],"page_size":10});assert "playwright_cache_evidence_v91" not in j(public)
 assert orig==rows(n) and revision==n.rev()
 # scope restrictions: cache only sees no packages, no inferred outside reads
 zero=status(n,rids,sids,["cache"]);assert len(zero["items"])==0 and zero["unknown_count"]==3
 assert not n.reject_query("discovery.cache_refs",request(n,rids,sids)|{"expected_revision":revision-1})["ok"]
 assert not n.reject_query("discovery.cache_refs",request(n,rids,sids)|{"arbitrary_path":str(base)})["ok"]
 assert not n.reject_query("discovery.cache_refs",{"scopes":[{"root_id":rids["a"],"session_id":sids["a"]}]*2,"expected_revision":n.rev(),"include_local_labels":True})["ok"]
 def counts(keys=tuple(rids)):
  v=status(n,rids,sids,list(keys));return len(v["items"]),v["unique_physical_cache_objects"],v["unknown_count"]
 # bytes changed in place, exact original size/mtime restored, old evidence withheld
 p=paths["a"]/"browsers.json";old=p.read_bytes();stat=p.stat();p.write_bytes(old.replace(b"1013",b"9999"));os.utime(p,ns=(stat.st_atime_ns,stat.st_mtime_ns));assert counts()==(2,2,2),counts()
 p.write_bytes(old);os.utime(p,ns=(stat.st_atime_ns,stat.st_mtime_ns));assert counts()==(3,2,0)
 # same byte replacement inode; original held outside selected root
 payload=ds["1013"]/PAYLOAD;hold=base/"hold";payload.rename(hold);shutil.copy2(hold,payload)
 assert counts()==(1,1,3),counts();payload.unlink();hold.rename(payload);assert counts()==(3,2,0)
 # fresh negative scans: bad SHA, newline, URL, nonhex filename, out-of-scope path, nonzero marker.
 cr=paths["cache"];other=base/"not-selected";pkg(other)
 extras=[link(cr,str(paths["a"]),"0"*40),link(cr,str(paths["a"])+"\n"),link(cr,"https://example.invalid/path"),link(cr,str(paths["a"]),"not-a-sha1"),link(cr,str(other)),link(cr,str(paths["a"].with_name(paths["a"].name.upper())))]
 oldsid=sids["cache"];sids["cache"]=scan(n,rids["cache"]);assert counts()==(3,2,6),counts()
 stale=status(n,rids,sids|{"cache":oldsid});assert len(stale["items"])==0 and stale["scopes"][-1]["state"]=="unknown_scope",stale
 for x in extras:x.unlink()
 mark=ds["1013"]/"INSTALLATION_COMPLETE";mark.write_bytes(b"x");sids["cache"]=scan(n,rids["cache"]);assert counts()==(1,1,3),counts()
 mark.unlink();sids["cache"]=scan(n,rids["cache"]);assert counts()==(1,1,3),counts();mark.write_bytes(b"")
 # Unsupported descriptor formats, duplicate keys/override, package name mismatch, version mismatch.
 sids["cache"]=scan(n,rids["cache"])
 alternatives=['{"browsers":[{"name":"ffmpeg","revision":"1013","revision":"1014","installByDefault":true}]}',
  j({"browsers":[{"name":"ffmpeg","revision":"1013","installByDefault":True,"revisionOverrides":{"win64":"1014"}}]}),
  j({"browsers":[{"name":"ffmpeg","revision":"1013","installByDefault":True,"extra":"not-known"}]}),
  descriptor("9999")]
 for bad in alternatives:
  p.write_text(bad,encoding="utf-8");sids["a"]=scan(n,rids["a"]);r=counts();assert r[0]==2 and r[2]>=1,r
 p.write_bytes(old);pp=paths["a"]/"package.json";po=pp.read_bytes();pp.write_text(j({"name":"different-package","version":"1.61.0"}));sids["a"]=scan(n,rids["a"]);assert counts()[0]==2
 pp.write_bytes(po);sids["a"]=scan(n,rids["a"]);assert counts()==(3,2,0)
 # Bound 129 distinct small link names; no extra target access.
 extra=[link(cr,str(other),f"{i+1:040x}") for i in range(129)];sids["cache"]=scan(n,rids["cache"]);v=status(n,rids,sids);assert len(v["items"])==0 and v["scopes"][-1]["state"]=="unknown_scope",v
 for e in extra:e.unlink()
 sids["cache"]=scan(n,rids["cache"]);assert counts()==(3,2,0)
 # Unrelated .links directory alone must not cause even a content read.
 unstructured=base/"unstructured";(unstructured/".links").mkdir(parents=True);link(unstructured,str(paths["a"]))
 ur=n.call("root","add",unstructured,"--depth","32")["root_id"];us=scan(n,ur)
 observed=json.loads(n.sql("select summary_json from scan_sessions where id=?",(us,))[0][0])["playwright_cache_evidence_v91"]
 assert observed["links"]==[] and observed["caches"]==[] and observed["read_budget_reserved_bytes"]==0 and observed["unknown"]==1,observed
 unknown=n.query("discovery.cache_refs",{"scopes":[{"root_id":rids["a"],"session_id":sids["a"]},{"root_id":ur,"session_id":us}],"expected_revision":n.rev(),"include_local_labels":True})
 assert unknown["items"]==[] and unknown["unknown_count"]==1
 # Once the sole cache payload changes, the later query doesn't reopen its index either.
 sole=base/"sole-cache";(sole/".links").mkdir(parents=True);sd=cache(sole,"1013");sl=link(sole,str(paths["a"]))
 sr=n.call("root","add",sole,"--depth","32")["root_id"];ss=scan(n,sr);rq={"scopes":[{"root_id":rids["a"],"session_id":sids["a"]},{"root_id":sr,"session_id":ss}],"expected_revision":n.rev(),"include_local_labels":True}
 valid=n.query("discovery.cache_refs",rq);assert len(valid["items"])==1
 (sd/PAYLOAD).unlink();unavailable=n.query("discovery.cache_refs",rq);assert unavailable["items"]==[] and unavailable["unknown_count"]>=2
 assert valid["read_budget_reserved_bytes"]-unavailable["read_budget_reserved_bytes"]==len(sl.read_bytes())+1,(valid,unavailable)
 assert rows(n)==orig and n.sql("pragma foreign_key_check")==[]
 return {"layout":layout,"actual_cli":True,"actual_sqlite":True,"two_references_one_physical":True,"three_references_two_physical":True,"same_bytes_not_deduped":True,"out_scope_unknown":True,"wrong_or_unsafe_index":6,"case_mismatch_withheld":True,"unstructured_links_zero_extra_read":True,"lost_cache_skips_index_recheck":True,"stale_scope_unknown":True,"same_size_mtime_changed_withheld":True,"same_byte_replacement_withheld":True,"bad_marker_cases":2,"unsupported_descriptor_cases":4,"wrong_pkg_name":True,"budget_129_withheld":True,"private_projection_not_public":True,"zero_formal_writes":True,"no_program_executed":True,"formal_cache_target_confirmation":"not established; existing registration required"}
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("exe",type=Path);a=p.parse_args()
 for lay in ("en","zh"):
  with tempfile.TemporaryDirectory(prefix="pd-v91-"+lay) as tmp:print(j(run(a.exe,Path(tmp),lay)),flush=True)

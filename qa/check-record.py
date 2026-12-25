import tempfile,subprocess,sqlite3,json,sys,hashlib,base64,csv,os
from pathlib import Path
exe=Path(sys.argv[1]).absolute()
def hashval(b):return "sha256="+base64.urlsafe_b64encode(hashlib.sha256(b).digest()).decode().rstrip("=")
cases=[("valid_en",True),("quoted_chinese",True),("two_disjoint_distributions",True),("same_file_conflict",False),("conflict_no_hash",False),("duplicate_row",False),("missing_hash",False),("hash_mismatch",False),("size_mismatch",False),("absolute_path",False),("outside_scope",False),("metadata_mismatch",False),("metadata_no_hash",False),("hardlink_aliases",False),("independent_cli",True),("symlink_outside",False),("opaque_peer",False),("explicit_exclusion",False)]
out=[]
for label,expected in cases:
 print("testing",label,file=sys.stderr,flush=True)
 with tempfile.TemporaryDirectory(prefix="pd-record-") as t:
  b=Path(t);r=b/"root";r.mkdir();db=b/"db";db.mkdir();pkg=r/("包, 中文" if label=="quoted_chinese" else "tools");pkg.mkdir()
  f=pkg/"tool.exe";f.write_bytes(b"MZ inert packaged tool")
  def dist(name,targets,variant=""):
   d=r/(name+"-1.0.dist-info");d.mkdir();m=d/"METADATA";m.write_text(f"Metadata-Version: 2.1\nName: {('different' if variant=='metadata_mismatch' else name)}\nVersion: 1.0\n")
   rows=[]
   for path in targets:
    q=path.relative_to(r).as_posix();payload=path.read_bytes();rows.append([q,hashval(payload),str(len(payload))])
   meta=m.read_bytes();rows.append([m.relative_to(r).as_posix(),hashval(meta),str(len(meta))]);rows.append([(d/"RECORD").relative_to(r).as_posix(),"",""])
   if variant in ("missing_hash","metadata_no_hash"):rows[0 if variant=="missing_hash" else -2][1]=""
   if variant=="hash_mismatch":rows[0][1]=hashval(b"wrong")
   if variant=="size_mismatch":rows[0][2]=str(len(f.read_bytes())+1)
   if variant=="absolute_path":rows[0][0]=str(f)
   if variant=="outside_scope":rows[0][0]="../outside.exe"
   if variant=="duplicate_row":rows.append(rows[0].copy())
   with (d/"RECORD").open("w",newline="") as stream:csv.writer(stream).writerows(rows)
   return d
  targets=[f]
  if label=="hardlink_aliases":
   a=pkg/"alias.exe";os.link(f,a);targets.append(a)
  if label=="independent_cli":
   (pkg/"README.md").write_text("Standalone command-line distribution. Run tool.exe.\n");targets.append(pkg/"README.md")
  if label=="symlink_outside":
   outside=b/"outside.exe";outside.write_bytes(f.read_bytes());f.unlink();f.symlink_to(outside)
  if label=="outside_scope":(b/"outside.exe").write_bytes(f.read_bytes())
  d=dist("demo",targets,label)
  if label in ("same_file_conflict","conflict_no_hash"):dist("other",[f],"missing_hash" if label=="conflict_no_hash" else "")
  if label=="two_disjoint_distributions":
   q=pkg/"another.exe";q.write_bytes(b"second actual distribution member");dist("other",[q])
  if label=="opaque_peer":
   peer=dist("other",[f]);(peer/"RECORD").write_text("bad csv")
  def call(*a,ok=True):
   cp=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,a)],capture_output=True,text=True,timeout=90);v=json.loads(cp.stdout)
   if ok:assert v["ok"],v;return v["data"]
   return v
  def sql(q,*args):
   with sqlite3.connect(db/"catalog.sqlite3") as c:return c.execute(q,args).fetchall()
  call("init");rid=call("root","add",r,"--depth",12)["root_id"]
  if label=="explicit_exclusion":
   rev=call("root","exclusions",rid)["revision"];call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[d.name],"expected_revision":rev,"confirm":True}))
  def scan(seg=False):
   job=call("discovery","prepare",rid,"--confirm",*(["--segmented"] if seg else []))["task_id"]
   if seg:
    for _ in range(30):
     v=call("discovery","step",job)
     if v["status"]!="paused":break
   else:v=call("discovery","run",job)
   assert v["status"]=="completed",v;return v["results"][0]["session_id"]
  sid=scan(label=="quoted_chinese")
  rel=call("discovery","query",json.dumps({"method":"discovery.relations","params":{"root_id":rid,"session_id":sid,"page":1,"page_size":100,"include_local_labels":True}}))
  edges=[e for e in rel["items"] if e["kind"]=="distribution_member"]
  count=2 if label=="two_disjoint_distributions" else int(expected);assert len(edges)==count,(label,rel)
  rows={json.loads(raw)["path"]:(json.loads(raw),tier,cid) for raw,tier,cid in sql("select proposed_asset_json,tier,id from discovery_candidates where scan_id=?",sid)}
  path=f.relative_to(r).as_posix();row=rows.get(path)
  if expected:
   assert row and row[0]["owner"] is None and row[0]["distribution_owner"]==d.name and row[1]=="excluded_log",(label,row,rows)
   assert int(row[0]["identity"]["file_id"],16)==f.stat().st_ino and rows[d.name][0]["distribution_record_anchor"]
   panel=call("discovery","query",json.dumps({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"include_local_labels":True}}}))
   dto=next(x for x in panel["items"] if x["id"]==row[2]);assert dto["reviewable"]==False and dto["distribution_record_member"] and dto["membership"]=="unknown",dto
   if label=="independent_cli":
    assert rows[pkg.name][0]["kind"]=="cli_tool" and rows[pkg.name][0]["owner"] is None,(label,rows)
   if label=="valid_en":
    pin={"scan_id":sid,"candidate_id":row[2],"kind":"cli_tool","independent":True,"expected_revision":panel["revision"]};plan=call("review","pin-preview",json.dumps(pin))
    assert not call("review","pin-apply",json.dumps(pin|{"digest":plan["digest"],"confirm":False}),ok=False)["ok"]
    call("review","pin-apply",json.dumps(pin|{"digest":plan["digest"],"confirm":True}));new=scan();changed={json.loads(raw)["path"]:(json.loads(raw),tier) for raw,tier in sql("select proposed_asset_json,tier from discovery_candidates where scan_id=?",new)}[path]
    assert changed[0]["kind"]=="cli_tool" and changed[0]["manual_decision"]["state"]=="retained_same_identity" and changed[0]["owner"] is None and changed[1]=="pending_review",changed
  else:assert not row or row[0].get("distribution_owner") is None,(label,row)
  assert sql("select count(*) from assets")==[(0,)]
  out.append({"case":label,"verified_memberships":len(edges),"expected":count,"ordinary_owner_not_inferred":True,"auto_assets":0})
print(json.dumps({"cases":out,"passed":len(out),"positive":sum(x["expected"]>0 for x in out),"negative":sum(x["expected"]==0 for x in out)},ensure_ascii=False,indent=2))

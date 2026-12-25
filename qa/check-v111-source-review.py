"""Real source receipt staleness and no automatic exclusive ownership."""
from pathlib import Path
import sys,os,json,hashlib,shutil
h=Path(__file__).with_name("check-v111-source-claims.py")
src=h.read_text().split("\nout=[]",1)[0]
exec(compile(src,str(h),"exec"))
oldexe=Path(sys.argv[4]).absolute()
def preview(n,intent):return n.call("review","preview",j(intent))
def apply(n,intent,pre):return n.call("review","apply",j(intent|{"confirm":True,"digest":pre["digest"]}))
def whole_rows(n):return {t:n.query("select * from "+t+" order by rowid") for t in ("assets","deployments","entrypoints","asset_relations","review_batches","user_overrides")}
results=[]
for layout in ("en","zh"):
 for typ in ("portable","self_deployed","cli"):
  for mode in ("doc_equal_length_mtime","new_document","same_bytes_new_entry","same_id_entry_metadata","source_manifest_new_identity","old_weak_session","newer_session","unconfirmed_forged","confirm_and_keep"):
   if mode=="source_manifest_new_identity" and typ!="self_deployed":continue
   p=base/f"{layout}-{typ}-{mode}";p.mkdir();root,t=mk(p,typ,layout,"positive")
   if mode=="old_weak_session":
    n=audit.Native(oldexe,p/"db");rid=n.call("root","add",str(root),"--depth","32")["root_id"];ss,_,_,_=n.cycle(rid);sid=ss["session_id"]
   else:n,rid,sid,_=start(p,root)
   s=state(n,sid,t.name);assert qualifies(typ,s),(layout,typ,mode,s)
   intent=select(n,rid,sid,s["kind"]);pre=preview(n,intent);assert pre["eligible_before_disk_check"]==1
   before=whole_rows(n); assert all(not x for x in before.values())
   if mode=="doc_equal_length_mtime":
    d=t/"README.md";st=d.stat();original=d.read_bytes();z=(b"X" if original[:1]!=b"X" else b"Y")+original[1:];d.write_bytes(z);os.utime(d,ns=(st.st_atime_ns,st.st_mtime_ns));assert d.stat().st_ino==st.st_ino and d.stat().st_mtime_ns==st.st_mtime_ns and d.stat().st_size==st.st_size
   elif mode=="new_document":(t/"README.extra.md").write_text("Not a standalone command-line distribution.")
   elif mode=="same_bytes_new_entry":
    d=t/("tool.exe" if typ=="cli" else "Main.exe");spare=d.with_suffix(".retained");d.rename(spare);shutil.copyfile(spare,d);assert spare.stat().st_ino!=d.stat().st_ino
   elif mode=="same_id_entry_metadata":
    d=t/("tool.exe" if typ=="cli" else "Main.exe");before_id=d.stat().st_ino;d.write_bytes(b"Changed; never execute");assert d.stat().st_ino==before_id
    if typ=="self_deployed":
     # The local self-deployed source receipt references server.py, not the unrelated exe.
     d=t/"server.py";before_id=d.stat().st_ino;d.write_text("# changed source metadata");assert d.stat().st_ino==before_id
   elif mode=="source_manifest_new_identity":
    d=t/"pyproject.toml";spare=d.with_suffix(".retained");d.rename(spare);shutil.copyfile(spare,d);assert spare.stat().st_ino!=d.stat().st_ino
   elif mode=="old_weak_session":n.exe=exe
   elif mode=="newer_session":
    d=t/"more"/"deep";d.mkdir(parents=True);(d/"x").write_text("incomplete")
    # A newer complete session for the same root invalidates the old receipt.
    ss,_,_,_=n.cycle(rid);assert ss["session_id"]!=sid
   if mode=="unconfirmed_forged":
    assert reject(lambda:n.call("review","apply",j(intent|{"digest":pre["digest"],"confirm":False})))
    assert reject(lambda:apply(n,intent,{"digest":"0"*64}))
   elif mode=="confirm_and_keep":
    public=n.call("discovery","query",j({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"include_local_labels":True},"page_size":20}}))["items"]
    row=next(x for x in public if x["display_name"]==t.name)
    assert row["source_declaration_state"]=="local_statement" and row["source_declaration_evidence"]["document_label"]=="README.md" and row["source_declaration_evidence"]["execution_verified"] is False
    anon=n.call("discovery","query",j({"method":"discovery.list","params":{"root_id":rid,"session_id":sid,"filter":{"include_local_labels":False},"page_size":20}}))["items"]
    assert all(x["source_declaration_evidence"]["document_label"] is None and x["source_declaration_evidence"]["entry_labels"]==[] for x in anon if x["source_declaration_evidence"])
    done=apply(n,intent,pre);assert len(done["succeeded"])==1
    v=json.loads(n.query("select source_origin_json from deployments")[0][0]);assert v["source"]=="local_affirmative_readme_v111" and not v["publisher_authenticated"] and not v["execution_verified"] and v["explicit_user_confirmation"]
    expected=t/("server.py" if typ=="self_deployed" else "tool.exe" if typ=="cli" else "Main.exe")
    ep=n.query("select target_file_id,requires_review,is_preferred from entrypoints where program_path=?",(str(expected),))
    assert ep==[(format(expected.stat().st_ino,"x"),1,0)],ep
    aid=done["succeeded"][0]["asset_id"];a=n.call("asset","show",aid)
    assert n.query("pragma foreign_key_check")==[]
    n.call("review","undo",j({"batch_id":done["batch_id"],"expected_revision":done["global_revision"],"confirm":True}));assert formal(n)[:4]==[0]*4
   else:
    assert reject(lambda:preview(n,intent)) and reject(lambda:apply(n,intent,pre)),(layout,typ,mode)
   if mode!="confirm_and_keep":assert whole_rows(n)==before,(layout,typ,mode,whole_rows(n))
   d={"layout":layout,"type":typ,"mode":mode,"verified":True,"no_auto_or_unsafe_registration":True};results.append(d);print(j(d),flush=True)
 # Original course plus a real independent (not Git) app with a chapter
 # marker. Its exact declared source must remain a separate candidate.
 p=base/f"{layout}-nested-course";p.mkdir();root,f=fixture(p,layout,8);ct=root/f.expect["main"][0]["path"]
 ch=ct/("独立 工具" if layout=="zh" else "standalone-tool");ch.mkdir()
 (ch/"Main.exe").write_bytes(b"MZ inert not executed")
 (ch/"README.md").write_text(POS["portable"][layout=="zh"],encoding="utf-8");(ch/"exercise.md").write_text("Chapter exercise: inert.")
 n,rid,sid,_=start(p,root);r=state(n,sid,ch.relative_to(root).as_posix());assert qualifies("portable",r),(layout,r)
 cand=next(json.loads(v[0]) for v in n.query("select proposed_asset_json from discovery_candidates where scan_id=?",(sid,)) if json.loads(v[0])["path"]==ch.relative_to(root).as_posix())
 assert cand["owner"] is None
 receipt=scan_receipt(n,sid);assert not any(e["kind"]=="course_chapter" and e["from"]==ch.relative_to(root).as_posix() for e in receipt["relation_evidence_v1"]["edges"])
 assert formal(n)==[0]*5
 d={"layout":layout,"mode":"nested_course","independent_source_preserved":True,"no_owner_edge":True};results.append(d);print(j(d),flush=True)
print(j({"passed":len(results)}))

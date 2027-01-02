"""Real CLI and desktop dispatcher contract; only disposable, inert files are scanned.
Usage: python -B .../advanced-catalog-hint.py LPM DESKTOP_BRIDGE [NEW_EVIDENCE_DIR]
"""
import contextlib, json, runpy, sqlite3, subprocess, sys, tempfile
from pathlib import Path

prior = runpy.run_path(str(Path(__file__).with_name("advanced-segment-depth.py")))
Driver, project = prior["driver"].Driver, prior["project"]
pack = lambda value: json.dumps(value, ensure_ascii=False)
exe, bridge = (str(Path(p).resolve()) for p in sys.argv[1:3])
evidence = Path(sys.argv[3]) if len(sys.argv) > 3 else None
if evidence:
    evidence.mkdir(exist_ok=False)
def record(name,value):
    if evidence:
        with (evidence/"receipts.jsonl").open("a",encoding="utf8") as out:
            print(pack({"operation":name,"value":value}),file=out)
raw = Driver.invoke
def logged(self,*args):
    v = raw(self,*args)
    record([str(x) for x in args], v)
    return v
Driver.invoke = logged

def run(base):
    root=base/"chosen"; root.mkdir(); project(root/"A")
    n=Driver(exe,base); reg=n.call("root","add",root,"--depth",3); rid=reg["root_id"]
    n.call("discovery","import-shallow","--root",root)
    ordinary=n.call("discovery","provisional-list")["items"]
    assert [(x["relative_group_path"]) for x in ordinary]==["A"]
    s0=n.call("discovery","scan",rid,"--confirm")["session_id"]
    def listing(sid,client,**kw):
        p=dict(session_id=sid,root_id=rid,filter={"include_local_labels":True},**kw)
        q=dict(method="discovery.list",params=p)
        if client=="cli":
            return n.call("discovery","query",pack(q))
        reply=subprocess.run([bridge,str(n.catalog)],input=pack(q|dict(id=8,jsonrpc="2.0")),capture_output=True,text=True,check=True)
        value=json.loads(reply.stdout); record("desktop.discovery.list",value)
        return value["result"]
    def byname(response):
        return {r["display_name"]:r for r in response["items"]}
    def action(sid,cid):
        sel=dict(session_id=sid,root_id=rid,expected_revision=n.rev(),include_ids=[cid])
        req=dict(action="accept",selection=sel)
        v=n.call("review","preview",pack(req)); assert v["eligible_before_disk_check"]==1,v
        return n.call("review","apply",pack(req|dict(confirm=True,digest=v["digest"])))
    first=action(s0,byname(listing(s0,"cli"))["A"]["id"])["succeeded"][0]
    aid=first["asset_id"]; assert first["created_asset"] is True
    # The user can annotate the old record before rescanning.
    n.call("asset","edit",aid,1,pack({"quick_note":"keep my note","tags":["retained"]}))
    def formal():
        return n.sql("SELECT id,kind,display_name,quick_note,tags_json,revision FROM assets ORDER BY id")
    old=formal(); assert len(old)==1 and "keep my note" in old[0] and "retained" in str(old[0]),old
    project(root/"two"/"three"/"four"/"B")
    p=n.call("discovery","prepare",rid,"--segmented","--confirm","--expected-revision",n.rev(),"--single-root",pack(dict(id=rid,path=reg["path"],depth=3,effective_depth=6)))
    for _ in range(64):
        p=n.call("discovery","step",p["task_id"])
        if p["status"]!="paused":break
    assert p["status"]=="completed" and p["results"][0]["assets_created"]==0,p
    sid=p["results"][0]["session_id"]
    ac=byname(listing(sid,"cli"))["A"]["id"]
    def snapshot(name):
        if evidence:
            with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as src,contextlib.closing(sqlite3.connect(evidence/(name+".sqlite3"))) as dst:
                src.backup(dst)
    def unreviewed():
        return n.sql("SELECT id,review_state,target_asset_id FROM discovery_candidates WHERE scan_id=? ORDER BY id",(sid,))
    prior_rows=unreviewed(); assert len(prior_rows)==2 and all(x[1:]==("unreviewed",None) for x in prior_rows)
    snapshot("before")
    # Separate the already-working post-accept identity reuse from the missing pre-review link.
    accept=action(sid,ac)
    assert [(x["asset_id"],x["created_asset"]) for x in accept["succeeded"]]==[(aid,False)],accept
    assert formal()==old
    n.call("review","undo",pack({"batch_id":accept["batch_id"],"expected_revision":n.rev(),"confirm":True}))
    assert formal()==old and unreviewed()==prior_rows
    rev=n.rev()
    views=[listing(sid,c) for c in ("cli","desktop")]
    assert views[0]==views[1]
    assert [listing(sid,"cli",page=i,page_size=1)["items"][0]["id"] for i in (1,2)]==[row["id"] for row in views[0]["items"]]
    rows=byname(views[0]); assert rows["A"]["review_state"]=="unreviewed" and rows["B"]["change_type"]=="new"
    expected={"asset_id":aid,"basis":"recorded_path_volume_file_id_and_kind"}
    assert rows["A"].get("catalog_identity_hint")==expected,("existing unreviewed A has no verified catalog hint",aid,rows["A"].get("catalog_identity_hint"))
    assert "catalog_identity_hint" in rows["B"] and rows["B"]["catalog_identity_hint"] is None
    path,vol,fid=n.sql("SELECT canonical_path,volume_id,root_dir_file_id FROM deployments WHERE asset_id=?",(aid,))[0]
    # Adversarial catalog states are introduced only in this disposable fixture.
    # Revert each edit before the next read. Nothing on disk is deduced from a name alone.
    checked=[]
    def reject(label,forward,params,back,bparams):
        def execute(sql,args):
            with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as conn:
                conn.execute(sql,args);conn.commit()
        execute(forward,params)
        try:
            row=next(x for x in listing(sid,"cli")["items"] if x["id"]==ac)
            assert row["catalog_identity_hint"] is None,(label,row)
            checked.append(label)
            record(label,"no hint")
        finally:execute(back,bparams)
    for label,column,bad,good in [("same_path_replaced","root_dir_file_id","otherfile",fid),
            ("same_id_moved","canonical_path",path+"-moved",path),("wrong_volume","volume_id","different-volume",vol),
            ("archived_deployment","is_archived",1,0)]:
        update=f"UPDATE deployments SET {column}=? WHERE asset_id=?"
        reject(label,update,(bad,aid),update,(good,aid))
    for label,col,bad,good in [("archived_asset","archive_status","archived","active"),("different_kind","kind","app","project")]:
        upd=f"UPDATE assets SET {col}=? WHERE id=?";reject(label,upd,(bad,aid),upd,(good,aid))
    reject("physical_id_collision","INSERT INTO deployments(id,asset_id,label,canonical_path,volume_id,root_dir_file_id,delivery_form,created_at,updated_at) VALUES('dup',?,'variant',?,?,?,'unknown','t','t')",(aid,path+"-variant",vol,fid),"DELETE FROM deployments WHERE id='dup'",())
    reject("live_manual_override","INSERT INTO user_overrides(id,scope_type,scope_value,override_kind,payload_json,created_at) VALUES('manual','file_id',?,'never_merge','{}','t')",(vol+":"+fid,),"DELETE FROM user_overrides WHERE id='manual'",())
    reject("scan_conflict","UPDATE discovery_candidates SET change_type='conflict' WHERE id=?",(ac,),"UPDATE discovery_candidates SET change_type='updated' WHERE id=?",(ac,))
    reject("case_only_spelling","UPDATE deployments SET canonical_path=? WHERE asset_id=?",(path[:-1]+"a",aid),"UPDATE deployments SET canonical_path=? WHERE asset_id=?",(path,aid))
    reject("same_leaf_elsewhere","UPDATE deployments SET canonical_path=? WHERE asset_id=?",(path+"-other/A",aid),"UPDATE deployments SET canonical_path=? WHERE asset_id=?",(path,aid))
    reject("anonymous_root","UPDATE scan_roots SET path='pandian-local-anonymous://fixture' WHERE id=?",(rid,),"UPDATE scan_roots SET path=? WHERE id=?",(reg["path"],rid))
    reject("disabled_root","UPDATE scan_roots SET is_enabled=0 WHERE id=?",(rid,),"UPDATE scan_roots SET is_enabled=1 WHERE id=?",(rid,))
    reject("missing_candidate","UPDATE discovery_candidates SET change_type='missing' WHERE id=?",(ac,),"UPDATE discovery_candidates SET change_type='updated' WHERE id=?",(ac,))
    reject("old_session","UPDATE scan_roots SET last_baseline_scan_id=? WHERE id=?",(s0,rid),"UPDATE scan_roots SET last_baseline_scan_id=? WHERE id=?",(sid,rid))
    # Another formal object's current launch route occupies this exact path. A path-only lookup
    # can even report two matches: an advisory link must not infer ownership in this case.
    with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as db:
        db.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('other','other','A','project','t','t')")
        db.execute("INSERT INTO deployments(id,asset_id,label,canonical_path,volume_id,root_dir_file_id,delivery_form,created_at,updated_at) VALUES('other-dep','other','other',?,?,'other-file','unknown','t','t')",(path+"-other/A",vol))
        db.commit()
    reject("different_asset_entry_occupies_path","INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,created_at,updated_at) VALUES('other-e','other-dep','alias','cli','executable',?,'t','t')",(path,),"DELETE FROM entrypoints WHERE id='other-e'",())
    with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as db:
        db.execute("DELETE FROM deployments WHERE id='other-dep'");db.execute("DELETE FROM assets WHERE id='other'");db.commit()
    assert byname(listing(sid,"cli"))["A"]["catalog_identity_hint"]==expected
    assert n.rev()==rev and formal()==old and unreviewed()==prior_rows and n.call("discovery","provisional-list")["items"]==ordinary
    snapshot("after")
    return {"retained_asset_id":aid,"formal_count":1,"read_only_revision":rev,"ordinary_id":ordinary[0]["provisional_id"],"candidate_count":len(rows),"explicit_review_created_asset":False,"undo_restores_null":True,"cli_equals_desktop":True,"negative_cases":checked,"sqlite_quick_check":n.sql("PRAGMA quick_check")[0][0]}
if __name__=="__main__":
    with tempfile.TemporaryDirectory(prefix="p3b-synthetic-") as td:print(pack(run(Path(td))))

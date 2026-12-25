"""AT-LIB-01 exact Given fixture + production CLI/core, explicit seed-only additions.
No candidate is executed. Fixture seed is not a supported end-user entry registration API."""
import argparse, contextlib, hashlib, json, os, sqlite3, subprocess, tempfile
from pathlib import Path

def j(v):return json.dumps(v,ensure_ascii=False)
def physical(path):
    st=path.stat()
    return format(st.st_ino,"x")
class Driver:
    def __init__(self,exe,catalog):
        self.exe=Path(exe).absolute(); self.catalog=catalog
    def invoke(self,*args):
        p=subprocess.run([str(self.exe),"--json","--data-dir",str(self.catalog),*map(str,args)],capture_output=True,text=True,timeout=90)
        v=json.loads(p.stdout)
        assert bool(v["ok"])==(p.returncode==0),(args,p.returncode,v)
        return v
    def call(self,*args):
        v=self.invoke(*args)
        assert v["ok"],(args,v)
        return v["data"]
    def sql(self,stmt,values=()):
        with contextlib.closing(sqlite3.connect(self.catalog/"catalog.sqlite3")) as c:return c.execute(stmt,values).fetchall()
    def edit(self,aid,patch,rev=None):
        if rev is None:rev=self.call("asset","show",aid)["revision"]
        return self.call("asset","edit",aid,rev,j(patch))
    def rows(self,table):return self.sql("SELECT * FROM "+table+" ORDER BY id")
    def counts(self):return {t:self.sql("SELECT count(*) FROM "+t)[0][0] for t in ["assets","deployments","environments","entrypoints","asset_relations"]}

def create_given(exe,base,layout):
    catalog=base/"catalog";catalog.mkdir()
    n=Driver(exe,catalog);assert n.call("init")
    root=base/("synthetic-scope" if layout=="en" else "学校 课程资料")
    if layout=="zh":root=root/"深层 示例"
    root.mkdir(parents=True)
    suite=root/("Study suite" if layout=="en" else "学习 合集")
    suite.mkdir()
    names=["Aster target A","Aster target B","Other lesson C","Other lesson D"] if layout=="en" else ["目标 练习 A","目标 练习 B","其他 课程 C","其他 课程 D"]
    token="Aster target" if layout=="en" else "目标 练习"
    marker=base/"UNEXPECTED_EXECUTION"
    children=[]
    with contextlib.closing(sqlite3.connect(catalog/"catalog.sqlite3")) as c:
        c.execute("PRAGMA foreign_keys=ON")
        c.execute("BEGIN IMMEDIATE")
        stamp="2026-12-24T00:00:00Z"
        parent="fixture-suite"
        c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES(?,?,?,'learning_collection',?,?,?)",(parent,parent,suite.name,"given fixture only",stamp,stamp))
        c.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,root_dir_file_id,delivery_form,created_at,updated_at) VALUES('fixture-suite-deployment',?,?,?,?,?,'repack',?,?)",(parent,suite.name,str(suite),str(suite),physical(suite),stamp,stamp))
        # Three actual inert environment roots. Formal rows are test prerequisites, not claimed runtime verification.
        for i in range(3):
            env=suite/f"environment-{i}";env.mkdir();(env/"pyvenv.cfg").write_text("home = synthetic-not-executable\n")
            c.execute("INSERT INTO environments(id,name,env_type,root_path,managed_by,metadata_json,created_at,updated_at) VALUES(?,?,'venv',?,'user',?,?,?)",(f"env-{i}",env.name,str(env),j({"fixture":True,"runtime_verified":False}),stamp,stamp))
        for i,name in enumerate(names):
            aid=f"child-{i}";did=f"deployment-{i}"
            child=suite/name;child.mkdir();children.append(aid)
            (child/"README.md").write_text(f"# {name}\nSynthetic, no candidate may be executed.\n",encoding="utf-8")
            c.execute("INSERT INTO assets(id,slug,display_name,kind,primary_purpose,tags_json,quick_note,is_favorite,created_at,updated_at) VALUES(?,?,?,'project',?,?,?,0,?,?)",(aid,aid,name,"synthetic exercise",j(["exercise","lesson"]),"original note "+str(i),stamp,stamp))
            c.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,root_dir_file_id,delivery_form,created_at,updated_at) VALUES(?,?,?,?,?,?,'portable',?,?)",(did,aid,name,str(child),str(child),physical(child),stamp,stamp))
            c.execute("INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,created_by,created_at) VALUES(?,?,?,'parent_child','user',?)",(f"relation-{i}",parent,aid,stamp))
            e=f"env-{i%3}"
            c.execute("INSERT INTO asset_relations(id,source_asset_id,target_env_id,relation_type,link_mechanism,created_by,created_at) VALUES(?,?,?,'uses_env','explicit','user',?)",(f"env-relation-{i}",aid,e,stamp))
            for k,role in enumerate(["primary","cli","doc"]):
                f=child/f"entry-{k}.py";f.write_text("# inert fixture. If accidentally executed, create a marker.\nfrom pathlib import Path\nPath("+repr(str(marker))+").write_text('unexpected')\n",encoding="utf-8")
                c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,working_dir,env_id,requires_review,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,?, 'script',?,?,?,1,?,'user',?,?)",(f"entry-{i}-{k}",did,f"Entry {i}-{k}",role,str(f),str(child),e,physical(f),stamp,stamp))
        c.execute("UPDATE catalog_meta SET global_revision=global_revision+1 WHERE id=1")
        assert c.execute("PRAGMA foreign_key_check").fetchall()==[]
        c.commit()
    assert n.counts()=={"assets":5,"deployments":5,"environments":3,"entrypoints":12,"asset_relations":8}
    return n,root,suite,parent,children,token,names,marker

def check_match(n,parent,children,token,names):
    r=n.call("search",token)
    assert r["total_assets"]==1 and r["total_child_matches"]==2 and len(r["items"])==1,r
    p=r["items"][0];assert p["id"]==parent and p["matched_main"]==0 and p["child_match_count"]==2 and p["pinned_child_count"]==2
    assert {v["id"] for v in p["child_matches"]}==set(children[:2]) and all(v["top_id"]==parent and v["is_pinned"]==1 for v in p["child_matches"])
    return r

def check_cli(exe,base,layout):
    n,root,suite,parent,children,token,names,marker=create_given(exe,base,layout)
    home=n.call("search");assert home["total_assets"]==1 and home["total_child_matches"]==4 and home["items"][0]["pinned_child_count"]==0
    original={t:n.rows(t) for t in ["deployments","entrypoints","environments","asset_relations"]}
    before=n.rows("assets")
    assert n.call("asset","show",parent)["is_pinned"]==False
    for aid in children[:2]:
        d=n.call("asset","show",aid);rev=d["revision"]
        assert not d["is_pinned"]
        assert n.invoke("asset","edit",aid,rev,j({"is_pinned":"yes"}))["error"]["code"]=="ERR_VALIDATION"
        n.edit(aid,{"is_pinned":True},rev)
        assert n.invoke("asset","edit",aid,rev,j({"is_pinned":False}))["error"]["code"]=="ERR_STALE_REVISION"
    search=check_match(n,parent,children,token,names)
    combined=n.call("search",token,"--kind","project","--tag","exercise");assert combined["total_assets"]==1 and combined["total_child_matches"]==2
    assert n.call("search",token,"--favorites-only")["total_assets"]==0
    assert all(set(v["match_types"])>= {"name","deployment_path","deployment_label"} for v in search["items"][0]["child_matches"])
    home=n.call("search")
    assert home["total_assets"]==1 and home["items"][0]["pinned_child_count"]==2
    assert [v["is_pinned"] for v in home["items"][0]["child_matches"]]==[1,1,0,0]
    assert n.sql("select id from assets where is_pinned=1 order by id")==[(a,) for a in children[:2]]
    # Parent lookup, deployment and each entry must still be attributed to the original child.
    top=n.call("asset","show",parent)
    assert len(top["suite_members"])==4 and len(top["suite_shared_environments"])==3
    assert [v["child_is_pinned"] for v in top["suite_members"]]==[True,True,False,False]
    for aid in children:
        detail=n.call("asset","show",aid)
        assert detail["suite_members"][0]["parent_asset_id"]==parent
        assert detail["location_count"]==1 and len(detail["locations"][0]["entrypoints"])==3
        assert detail["locations"][0]["review_required_count"]==3
    assert {t:n.rows(t) for t in original}==original
    # Reopen via distinct real CLI processes; explicit unpin and re-pin preserves the other item and count.
    n.edit(children[0],{"is_pinned":False})
    assert n.call("search",token)["items"][0]["pinned_child_count"]==1
    n.edit(children[0],{"is_pinned":True});check_match(n,parent,children,token,names)
    # Subsequent scan, no automatic registration or replacement of existing records.
    rid=n.call("root","add",str(root),"--depth","32")["root_id"]
    scan=n.call("discovery","scan",rid,"--confirm")
    assert n.call("search")["total_assets"]==1
    check_match(n,parent,children,token,names)
    assert {t:n.rows(t) for t in original}==original
    assert n.counts()=={"assets":5,"deployments":5,"environments":3,"entrypoints":12,"asset_relations":8}
    assert n.sql("PRAGMA foreign_key_check")==[]
    assert n.sql("select count(*) from assets where is_favorite=1")==[(0,)]
    assert not marker.exists()
    cols=[x[1] for x in n.sql("pragma table_info(assets)")]
    old={r[0]:dict(zip(cols,r)) for r in before};new={r[0]:dict(zip(cols,r)) for r in n.rows("assets")}
    for aid in old:
        if aid in children[:2]:
            for k in ["is_pinned","revision","updated_at"]:old[aid].pop(k);new[aid].pop(k)
        assert old[aid]==new[aid],aid
    return {"layout":layout,"actual_catalog_schema":n.call("health")["schema_version"],"exact_given":n.counts(),"pin_count":2,"query_main":search["total_assets"],"query_children":search["total_child_matches"],"matched_parent":parent,"locked_entry_count":12,"invalid_and_stale_rejected":True,"explicit_unpin_repin":True,"search_deduplicates_multiple_fields_and_filter":True,"pin_not_favorite":True,"real_rescan_preserved_all_related_rows":True,"all_other_asset_fields_preserved":True,"no_execution":True,"fixture_given_sql_only":True}

if __name__=="__main__":
    p=argparse.ArgumentParser();p.add_argument("cli");a=p.parse_args()
    results=[]
    for layout in ("en","zh"):
        with tempfile.TemporaryDirectory(prefix="pd-at-lib01-") as t:results.append(check_cli(a.cli,Path(t),layout))
    print(j({"passed":len(results),"cases":results}))

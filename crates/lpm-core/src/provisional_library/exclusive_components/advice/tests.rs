use super::*;
use std::{fs,path::Path};

fn layout(root:&Path,name:&str,different:bool){
    let p=root.join(name);
    fs::create_dir_all(p.join("notes/.obsidian")).unwrap();
    let entry=if different{"different.js"}else{"index.js"};
    fs::write(p.join("package.json"),json!({"name":format!("demo-{}",name.to_ascii_lowercase()),"private":true,"main":entry}).to_string()).unwrap();
    fs::write(p.join(entry),b"export const fixture=1;").unwrap();
    fs::write(p.join("notes/.obsidian/app.json"),b"{}").unwrap();
    fs::write(p.join("notes/note.md"),b"fixture private note; should not be read by advice").unwrap();
}
fn observe(c:&QualificationCatalog,root:&Path,label:&str,original:Option<&Path>){
    #[cfg(windows)]{
        let _=label;
        let selected=crate::volume_project_preview::SelectedOrdinaryFolder::choose(root.to_str().unwrap()).unwrap();
        let actual=selected.import_stoppable(c,&crate::volume_project_preview::ScanCancellation::default()).unwrap();
        if let Some(path)=original{fs::write(path,serde_json::to_vec_pretty(&actual["report"]).unwrap()).unwrap();}
    }
    #[cfg(target_os="linux")]{
        use std::os::fd::AsRawFd;
        let id=pandian_scanner::observe_item_identity(root).unwrap();
        let h=fs::File::open(root).unwrap();let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
        let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
        let mut report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();
        report.classify_node_projects(root,&instance);report.classify_rust_projects(root,&instance);
        if let Some(path)=original{fs::write(path,serde_json::to_vec_pretty(report.as_json()).unwrap()).unwrap();}
        report.qa_advice_scope_label(label);
        c.save(&report).unwrap();
    }
}
fn setup(dir:&Path)->QualificationCatalog{
    let root=dir.join("tree");let db=dir.join("ledger");
    fs::create_dir(&root).unwrap();fs::create_dir(&db).unwrap();
    for (name,d) in [("A",false),("B",false),("C",false),("D",true)]{layout(&root,name,d);}
    // A second independently observed resource under A: same parent is
    // not a second independent training example.
    fs::create_dir_all(root.join("A/extra/.obsidian")).unwrap();
    fs::write(root.join("A/extra/.obsidian/app.json"),b"{}").unwrap();
    fs::write(root.join("A/extra/note.md"),b"extra").unwrap();
    crate::initialize(&db).unwrap();let c=QualificationCatalog::open(&db).unwrap();
    observe(&c,&root,r"G:\QA-Component-Advice-Primary",Some(&dir.join("original-scanner-report.json")));
    assert_eq!(c.list_normal_roles().unwrap()["reports"][0]["inventory"]["scope_complete"],true);
    c
}
fn id(v:&Value,scope:&str,path:&str)->String{
    let mut iter=v["items"].as_array().unwrap().iter().filter(|r|r["relative_group_path"]==path&&r["last_report_digest"].as_str().is_some_and(|d|
        v["reports"].as_array().unwrap().iter().any(|s|s["report_digest"]==d&&s["root_path"].as_str().unwrap().ends_with(scope))));
    let row=iter.next().unwrap_or_else(||panic!("missing {scope}/{path}: {}",v));
    assert!(iter.next().is_none());row["provisional_id"].as_str().unwrap().to_owned()
}
fn rid(c:&QualificationCatalog)->i64{c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap()}
fn state(c:&QualificationCatalog)->Value{
    let db=current_catalog(&c.data,false).unwrap();
    let mut q=db.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name").unwrap();
    let tables=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
    let mut states=serde_json::Map::new();
    for table in tables {
        // SQLite quote() gives exact type-preserving stable text including
        // NULL and blob values. Compare ALL 70 application tables.
        let quoted=format!("\"{}\"",table.replace('"',"\"\""));
        let mut s=db.prepare(&format!("SELECT * FROM {quoted}")).unwrap();
        let columns=s.column_count();let mut rows=s.query([]).unwrap();let mut out=vec![];
        while let Some(row)=rows.next().unwrap(){
            let vals=(0..columns).map(|i|format!("{:?}",row.get_ref(i).unwrap())).collect::<Vec<_>>();out.push(vals);
        }
        out.sort();states.insert(table,json!(out));
    }
    assert_eq!(states.len(),70);
    assert_eq!(db.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
    assert!(!db.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    Value::Object(states)
}
fn physical(root:&Path)->Value{
    fn walk(root:&Path,p:&Path,out:&mut serde_json::Map<String,Value>){
        let path=p.strip_prefix(root).unwrap().to_string_lossy().into_owned();let m=fs::metadata(p).unwrap();
        let time=m.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos().to_string();
        let evidence=if p.is_dir(){pandian_scanner::observe_item_identity(p).unwrap()}else{pandian_scanner::observe_regular_identity(p).unwrap()};
        out.insert(path,json!({"identity":evidence,"modified_ns":time,"size":m.len(),"sha256":if p.is_file(){Some(digest(&fs::read(p).unwrap()))}else{None}}));
        if p.is_dir(){for entry in fs::read_dir(p).unwrap(){walk(root,&entry.unwrap().path(),out)}}
    }
    let mut out=serde_json::Map::new();walk(root,root,&mut out);Value::Object(out)
}
fn advice(c:&QualificationCatalog)->Value{
    let s=state(c);let rev=rid(c);
    let v=c.component_rule_advice(rev).unwrap();
    assert_eq!(state(c),s);assert_eq!(v["revision"],rev);
    assert_eq!(v["pure_read"],true);assert_eq!(v["writes_rules"],false);assert_eq!(v["automatic_relation_write"],false);
    assert_eq!(v["changes_category"],false);assert_eq!(v["execution_verified"],false);v
}
fn event<'a>(tx:&Transaction<'_>,list:&'a Value,child:&str,parent:&str,new:i64)->Event{
    let items=list["items"].as_array().unwrap();let reports=list["reports"].as_array().unwrap();
    let ci=items.iter().position(|r|r["provisional_id"]==child).unwrap();let pi=items.iter().position(|r|r["provisional_id"]==parent).unwrap();
    let (w,map)=witnesses(tx,items,reports).unwrap();
    let cw=w[ci].as_ref().unwrap();let pw=w[pi].as_ref().unwrap();
    let ck=key(&cw.identity);let pk=key(&pw.identity);
    assert_ne!(ck,pk);assert_eq!(unique_index(&map,&ck),Some(ci));assert_eq!(unique_index(&map,&pk),Some(pi));
    assert_eq!(items[ci]["exclusive_child_eligible"],true);assert_eq!(items[pi]["exclusive_owner_eligible"],true);
    Event{revision:new,child:ck,parent:pk,child_id:child.into(),parent_id:parent.into(),
        evidence:json!({"format":FORMAT,"user_confirmed":true,"execution_verified":false,
            "child":snapshot(&items[ci],&cw.identity,&cw.path),"parent":snapshot(&items[pi],&pw.identity,&pw.path)})}
}
fn assign(c:&QualificationCatalog,child:&str,parent:&str)->i64{
    let r=rid(c);
    #[cfg(windows)]{
        assert_eq!(c.assign_exclusive_component(child,parent,r).unwrap()["relation_revision"],r+1);
    }
    #[cfg(target_os="linux")]{
        // Production assign_exclusive_component intentionally requires a
        // native Windows lease. This is TEST-ONLY explicit history seeding
        // from real classified scan receipts, not a fake desktop RPC result.
        assert_eq!(c.assign_exclusive_component(child,parent,r).unwrap_err().code,"ERR_LOCATION_UNAVAILABLE");
        let mut db=current_catalog(&c.data,true).unwrap();let tx=db.transaction().unwrap();let list=list_snapshot(&tx,true).unwrap();
        let e=event(&tx,&list,child,parent,r+1);write_event(&tx,r+1,&e,"assign").unwrap();tx.commit().unwrap();
    }
    r+1
}
fn standard(c:&QualificationCatalog,name:&str)->(String,String){
    let v=c.list_normal_roles().unwrap();
    let suffix=if cfg!(windows){"tree"}else{"Primary"};
    (id(&v,suffix,&format!("{name}/notes")),id(&v,suffix,name))
}
#[test]
fn ordinary_component_advice_read_only_distinct_reopen_revoke(){
    let d=tempfile::tempdir().unwrap();let c=setup(d.path());let before=physical(&d.path().join("tree"));
    let (a,pa)=standard(&c,"A");let(b,pb)=standard(&c,"B");let (third,_)=standard(&c,"C");
    assert!(advice(&c)["suggestion"].is_null());assign(&c,&a,&pa);assert!(advice(&c)["suggestion"].is_null());
    let second=assign(&c,&b,&pb);let v=advice(&c);
    assert_eq!(v["state"],"available","{v}");assert_eq!(v["suggestion"]["pattern"]["relative_component_path"],"notes");
    assert_eq!(v["suggestion"]["sample_count"],2);assert_eq!(v["suggestion"]["examples"][1]["relation_revision"],second);
    assert!(open_location::unique(&c.list_normal_roles().unwrap()["items"],"provisional_id",&third).unwrap()["exclusive_component"].is_null());
    drop(c);let c=QualificationCatalog::open(&d.path().join("ledger")).unwrap();assert_eq!(advice(&c),v);
    assert!(c.component_rule_advice(rid(&c)-1).is_err());
    c.revoke_exclusive_component(second,rid(&c)).unwrap();assert!(advice(&c)["suggestion"].is_null());
    assert_eq!(physical(&d.path().join("tree")),before);
}
#[test]
fn ordinary_component_advice_negative_same_parent_structure_rescan_or_conflict(){
    for mode in ["same_parent","different_structure","rescan","replacement","hidden","category_conflict","invalid_saved_path"]{
        let d=tempfile::tempdir().unwrap();let c=setup(d.path());
        let (a,pa)=standard(&c,"A");let(b,pb)=standard(&c,if mode=="different_structure"{"D"}else{"B"});
        assign(&c,&a,&pa);
        if mode=="same_parent"{
            let suffix=if cfg!(windows){"tree"}else{"Primary"};
            let child=id(&c.list_normal_roles().unwrap(),suffix,"A/extra");assign(&c,&child,&pa);
        }else{assign(&c,&b,&pb);}
        if mode=="rescan"{observe(&c,&d.path().join("tree"),r"G:\QA-Component-Advice-Primary",None);}
        if mode=="replacement"{
            let root=d.path().join("tree");
            fs::rename(root.join("B"),d.path().join("retired-B")).unwrap();
            layout(&root,"B",false);
            observe(&c,&root,r"G:\QA-Component-Advice-Primary",None);
        }
        if mode=="hidden"{c.set_candidate_ignored(&b,true,rid(&c)).unwrap();}
        if mode=="category_conflict"{c.change_candidate_category(&b,"unclassified",rid(&c)).unwrap();}
        if mode=="invalid_saved_path"{
            let db=current_catalog(&c.data,true).unwrap();
            // Deliberately corrupt a disposable receipt's location without
            // changing its claimed physical ID. The real read must withhold.
            db.execute("UPDATE provisional_exclusive_component_events SET evidence_json=json_set(evidence_json,'$.child.path','G:/WrongPath') WHERE revision=?1",[rid(&c)]).unwrap();
        }
        let v=advice(&c);assert!(v["suggestion"].is_null(),"{mode}: {v}");
    }
}
#[test]
fn ordinary_component_advice_different_observed_scope_rejected(){
    let d=tempfile::tempdir().unwrap();let c=setup(d.path());let (a,pa)=standard(&c,"A");
    assign(&c,&a,&pa);
    let root=d.path().join("secondary");fs::create_dir(&root).unwrap();layout(&root,"B",false);
    observe(&c,&root,r"G:\QA-Component-Advice-Secondary",None);
    let scope=if cfg!(windows){"secondary"}else{"Secondary"};let list=c.list_normal_roles().unwrap();
    assign(&c,&id(&list,scope,"B/notes"),&id(&list,scope,"B"));
    assert_eq!(advice(&c)["reason"],"different_scope_or_structure");
}
#[test]
fn ordinary_component_advice_verified_rust_parent_structure(){
    let d=tempfile::tempdir().unwrap();let root=d.path().join("tree");let data=d.path().join("ledger");
    fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
    for name in ["A","B"]{
        let p=root.join(name);fs::create_dir_all(p.join("src")).unwrap();fs::create_dir_all(p.join("notes/.obsidian")).unwrap();
        fs::write(p.join("Cargo.toml"),format!("[package]\nname='demo_{}'\nversion='0.1.0'\n",name.to_ascii_lowercase())).unwrap();
        fs::write(p.join("src/lib.rs"),b"pub fn fixture() {}").unwrap();
        fs::write(p.join("notes/.obsidian/app.json"),b"{}").unwrap();
        fs::write(p.join("notes/note.md"),b"fixture").unwrap();
    }
    crate::initialize(&data).unwrap();let c=QualificationCatalog::open(&data).unwrap();
    observe(&c,&root,r"G:\QA-Component-Advice-Primary",None);
    let before=physical(&root);
    for name in ["A","B"]{let(child,parent)=standard(&c,name);assign(&c,&child,&parent);}
    let v=advice(&c);assert_eq!(v["suggestion"]["pattern"]["parent"]["kind"],"rust","{v}");
    assert_eq!(v["suggestion"]["pattern"]["parent"]["entry"],"src/lib.rs");assert_eq!(physical(&root),before);
}
#[cfg(target_os="linux")]
#[test]
fn ordinary_component_advice_actual_partial_observation_withholds(){
    use std::os::unix::ffi::OsStringExt;
    let d=tempfile::tempdir().unwrap();let c=setup(d.path());
    for name in ["A","B"]{let (child,parent)=standard(&c,name);assign(&c,&child,&parent);}
    assert_eq!(advice(&c)["state"],"available");
    // An unrepresentable real filesystem name is a coverage gap rather than
    // a fabricated partial flag. The older complete receipt cannot train.
    let root=d.path().join("tree");
    let invalid=root.join(std::ffi::OsString::from_vec(b"bad-\xff".to_vec()));fs::write(invalid,b"gap").unwrap();
    observe(&c,&root,r"G:\QA-Component-Advice-Primary",None);
    let list=c.list_normal_roles().unwrap();assert_eq!(list["reports"][0]["inventory"]["scope_complete"],false);
    assert!(advice(&c)["suggestion"].is_null());
}
#[test]
fn ordinary_component_advice_rejects_conflict_flags_and_non_descendants(){
    assert_eq!(relative_child("Tool","Toolbox/notes"),None);
    assert_eq!(relative_child("Tool","Tool/../notes"),None);
    assert_eq!(relative_child("Tool","Tool/notes"),Some("notes"));
    for flag in ["model_consumers","referenced_models","project_deliveries","software_merges","independent_pins","automatic_component_role"]{
        let mut r=json!({});r[flag]=json!({"state":"active"});assert!(extras(&r));
    }
    assert!(extras(&json!({"cross_scope_conflict":true})));
}

#[cfg(target_os="linux")]
#[test]
#[ignore="disposable browser fixture; Linux cannot confirm Windows assign"]
fn ordinary_component_advice_renderer_fixture(){
    let dir=std::path::PathBuf::from(std::env::var_os("PANDIAN_COMPONENT_ADVICE_FIXTURE").expect("new fixture path"));
    assert!(dir.is_absolute()&&!dir.exists());fs::create_dir(&dir).unwrap();let c=setup(&dir);
    let listing=c.list_normal_roles().unwrap();
    fs::write(dir.join("initial-list.json"),serde_json::to_vec_pretty(&listing).unwrap()).unwrap();
    fs::write(dir.join("physical-baseline.json"),serde_json::to_vec_pretty(&physical(&dir.join("tree"))).unwrap()).unwrap();
    let mut db=current_catalog(&c.data,false).unwrap();let tx=db.transaction().unwrap();
    let rows:Vec<_>=["A","B"].into_iter().enumerate().map(|(i,name)|{
        let child=id(&listing,"Primary",&format!("{name}/notes"));let parent=id(&listing,"Primary",name);
        let e=event(&tx,&listing,&child,&parent,listing["global_revision"].as_i64().unwrap()+1+i as i64);
        json!({"revision":e.revision,"child_key":e.child,"parent_key":e.parent,"child_id":e.child_id,"parent_id":e.parent_id,"evidence":e.evidence})
    }).collect();
    fs::write(dir.join("qa-confirmed-history-seeds.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
}

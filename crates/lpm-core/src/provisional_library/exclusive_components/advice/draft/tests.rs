//! New isolated QA. The ordinary scanner supplies the actual observations.
//! Windows uses the real assign call; Linux rejects native assign and explicitly
//! seeds only its QA catalog with the corresponding scanner-derived receipts.
use super::*;
use std::{fs,path::Path};

fn layout(root:&Path,name:&str){
    let p=root.join(name);fs::create_dir_all(p.join("notes/.obsidian")).unwrap();
    fs::write(p.join("package.json"),json!({"name":format!("draft-{}",name.to_ascii_lowercase()),"private":true,"main":"index.js"}).to_string()).unwrap();
    fs::write(p.join("index.js"),b"export const fixture=1;").unwrap();
    fs::write(p.join("notes/.obsidian/app.json"),b"{}").unwrap();
    fs::write(p.join("notes/example.md"),b"QA note, not read by draft.").unwrap();
}
fn fixture(base:&Path)->QualificationCatalog{
    let root=base.join("tree");let data=base.join("ledger");fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
    for n in ["A","B","C"]{layout(&root,n)}
    crate::initialize(&data).unwrap();let c=QualificationCatalog::open(&data).unwrap();
    #[cfg(windows)]{
        crate::volume_project_preview::SelectedOrdinaryFolder::choose(root.to_str().unwrap()).unwrap()
            .import_stoppable(&c,&crate::volume_project_preview::ScanCancellation::default()).unwrap();
    }
    #[cfg(target_os="linux")]{
        use std::os::fd::AsRawFd;
        let id=pandian_scanner::observe_item_identity(&root).unwrap();let h=fs::File::open(&root).unwrap();
        let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
        let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
        let mut report=crate::shallow_project_preview::observe_expected_root_with_archives(&root,&id,&instance,&mut |_,_|{}).unwrap();
        report.classify_node_projects(&root,&instance);report.classify_rust_projects(&root,&instance);
        report.qa_advice_scope_label(r"G:\QA-Component-Advice-Draft");c.save(&report).unwrap();
    }
    let v=c.list_normal_roles().unwrap();assert_eq!(v["reports"][0]["inventory"]["scope_complete"],true);assert_eq!(v["items"].as_array().unwrap().len(),6);
    c
}
fn rev(c:&QualificationCatalog)->i64{c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap()}
fn id(c:&QualificationCatalog,rel:&str)->String{c.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().find(|i|i["relative_group_path"]==rel).unwrap()["provisional_id"].as_str().unwrap().into()}
fn assign(c:&QualificationCatalog,n:&str)->i64{
    let child=id(c,&format!("{n}/notes"));let parent=id(c,n);let r=rev(c);
    #[cfg(windows)]assert_eq!(c.assign_exclusive_component(&child,&parent,r).unwrap()["relation_revision"],r+1);
    #[cfg(target_os="linux")]{
        assert_eq!(c.assign_exclusive_component(&child,&parent,r).unwrap_err().code,"ERR_LOCATION_UNAVAILABLE");
        let mut db=current_catalog(&c.data,true).unwrap();let tx=db.transaction().unwrap();let list=list_snapshot(&tx,true).unwrap();let items=list["items"].as_array().unwrap();let reports=list["reports"].as_array().unwrap();
        let (w,map)=witnesses(&tx,items,reports).unwrap();
        let ci=items.iter().position(|v|v["provisional_id"]==child).unwrap();let pi=items.iter().position(|v|v["provisional_id"]==parent).unwrap();
        let cw=w[ci].as_ref().unwrap();let pw=w[pi].as_ref().unwrap();let ck=key(&cw.identity);let pk=key(&pw.identity);
        assert_eq!(unique_index(&map,&ck),Some(ci));assert_eq!(unique_index(&map,&pk),Some(pi));
        let e=Event{revision:r+1,child:ck,parent:pk,child_id:child,parent_id:parent,
            evidence:json!({"format":super::super::super::FORMAT,"user_confirmed":true,"execution_verified":false,
             "child":snapshot(&items[ci],&cw.identity,&cw.path),"parent":snapshot(&items[pi],&pw.identity,&pw.path)})};
        write_event(&tx,r+1,&e,"assign").unwrap();tx.commit().unwrap();
    }
    r+1
}
fn state(c:&QualificationCatalog)->BTreeMap<String,Vec<Vec<String>>>{
    let db=current_catalog(&c.data,false).unwrap();assert_eq!(db.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");assert!(!db.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    let mut q=db.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name").unwrap();let tables=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
    let mut result=BTreeMap::new();
    for table in tables{let mut stmt=db.prepare(&format!("SELECT * FROM \"{}\"",table.replace('"',"\"\""))).unwrap();let cols=stmt.column_count();let mut rows=stmt.query([]).unwrap();let mut out=vec![];
        while let Some(row)=rows.next().unwrap(){out.push((0..cols).map(|i|format!("{:?}",row.get_ref(i).unwrap())).collect())}out.sort();result.insert(table,out);}
    assert_eq!(result.len(),70);result
}
fn differences(a:&BTreeMap<String,Vec<Vec<String>>>,b:&BTreeMap<String,Vec<Vec<String>>>)->BTreeSet<String>{a.iter().filter(|(k,v)|b.get(*k)!=Some(*v)).map(|(k,_)|k.clone()).collect()}
fn physical(root:&Path)->Value{
    fn scan(root:&Path,p:&Path,map:&mut serde_json::Map<String,Value>){
        let m=fs::metadata(p).unwrap();let path=p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
        let ident=if p.is_dir(){pandian_scanner::observe_item_identity(p).unwrap()}else{pandian_scanner::observe_regular_identity(p).unwrap()};
        map.insert(path,json!({"id":ident,"size":m.len(),"mtime":m.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos().to_string(),
            "sha256":if p.is_file(){Some(digest(&fs::read(p).unwrap()))}else{None}}));
        if p.is_dir(){for e in fs::read_dir(p).unwrap(){scan(root,&e.unwrap().path(),map)}}
    }
    let mut m=serde_json::Map::new();scan(root,root,&mut m);Value::Object(m)
}
fn call(c:&QualificationCatalog,method:&str,params:Value)->R<Value>{crate::invoke(&c.data,method,params)}
fn row(c:&QualificationCatalog,id:&str)->Value{call(c,"rules.personal_list",json!({})).unwrap()["items"].as_array().unwrap().iter().find(|x|x["id"]==id).unwrap().clone()}

// Explicit legacy historical QA row, using the unchanged V101 schema and
// journal digest. This proves mixed-format listing and real old withdrawal,
// not the unavailable external formal discovery-corpus save path.
fn legacy(c:&QualificationCatalog)->String{
    let r=rev(c);let id=migration::fresh_id().unwrap();let refs=json!([
        {"receipt_ref":"a".repeat(64),"parent_ref":"b".repeat(64),"child_ref":"c".repeat(64)},
        {"receipt_ref":"d".repeat(64),"parent_ref":"e".repeat(64),"child_ref":"f".repeat(64)}]);
    let root=json!({"volume_id":"qa-legacy-volume","file_id":"qa-legacy-root"});let structure="1".repeat(64);
    let key=sha(&json!(["personal_component_draft_v101","qa-old-root","qa-old-session",root,structure,refs]));
    let m=json!({"format":"personal_component_draft_v101","pack_id":format!("personal.draft.{key}"),"version":"1.0.0",
        "source":{"root_id":"qa-old-root","session_id":"qa-old-session","root_identity":root,"structure_ref":structure,"sample_refs":refs},
        "condition":{"registered_independent_project":true,"parent_kind":"project","parent_purpose":"development","parent_delivery_condition":null,"parent_entry_structure":[["primary","server.py"]],"exact_relative_component_path":"tools/helper.exe","observed_regular_executable":true},
        "intent":"suggest_component_review_only","activation_supported":false,"automatic_relation_write":false});
    let mut db=current_catalog(&c.data,true).unwrap();let t=db.transaction().unwrap();
    t.execute("INSERT INTO recognition_rule_packs(id,pack_id,version,name,author,source_type,is_enabled,manifest_yaml,installed_at) VALUES(?,?,'1.0.0','legacy QA draft','QA','personal',0,?,datetime('now'))",params![id,m["pack_id"].as_str().unwrap(),m.to_string()]).unwrap();
    let j=json!({"format":"personal_component_draft_v101","rule_pack_id":id,"manifest_sha256":sha(&m),"expected_revision":r,"new_revision":r+1,"preview_digest":"2".repeat(64),"enabled":false,"disk_mutation":false});
    t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'rules.personal_draft_save',1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id().unwrap(),j.to_string()]).unwrap();t.execute("UPDATE catalog_meta SET global_revision=? WHERE id=1",[r+1]).unwrap();t.commit().unwrap();id
}
#[test]
fn ordinary_component_draft_save_only_three_tables_and_mixed_legacy(){
    let d=tempfile::tempdir().unwrap();let c=fixture(d.path());let files=physical(&d.path().join("tree"));let original=state(&c);assert!(c.component_rule_draft_preview(rev(&c)).is_err());assert_eq!(original,state(&c));
    assign(&c,"A");let before=state(&c);assert!(c.component_rule_draft_preview(rev(&c)).is_err());assert_eq!(before,state(&c));
    let b=assign(&c,"B");let raw=state(&c);let plan=c.component_rule_draft_preview(b).unwrap();
    assert_eq!(plan,c.component_rule_draft_preview(b).unwrap());assert_eq!(state(&c),raw);
    assert_eq!(plan["manifest"]["condition"]["relative_component_path"],"notes");assert_eq!(plan["manifest"]["source"]["examples"].as_array().unwrap().len(),2);
    assert_eq!(plan["pure_read"],true);assert_eq!(plan["is_enabled"],false);
    assert_eq!(c.component_rule_draft_save(b,plan["digest"].as_str().unwrap(),false).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
    assert!(c.component_rule_draft_save(b,&"0".repeat(64),true).is_err());assert_eq!(state(&c),raw);
    let saved=c.component_rule_draft_save(b,plan["digest"].as_str().unwrap(),true).unwrap();assert_eq!(saved["catalog_revision"],b+1);assert_eq!(saved["is_enabled"],false);
    let after=state(&c);assert_eq!(differences(&raw,&after),["catalog_meta","operation_journal","recognition_rule_packs"].into_iter().map(str::to_owned).collect());
    let pk=saved["id"].as_str().unwrap().to_owned();let list=row(&c,&pk);assert_eq!(list["state"],"ordinary_disabled_draft");assert_eq!(list["manifest"],plan["manifest"]);assert_eq!(list["activation_supported"],false);
    assert!(c.component_rule_draft_preview(b+1).is_err());assert!(c.component_rule_draft_save(b,plan["digest"].as_str().unwrap(),true).is_err());
    let requests=[
        ("rules.activation_preview",json!({"id":pk,"enabled":true})),
        ("rules.set_enabled",json!({"id":pk,"enabled":true,"expected_revision":b+1,"digest":"0".repeat(64),"confirm":true})),
        ("rules.personal_simulate",json!({"id":pk,"root_id":"old","session_id":"old","expected_revision":b+1})),
        ("rules.personal_advice_preview",json!({"id":pk,"root_id":"old","session_id":"old","expected_revision":b+1,"enabled":true})),
        ("rules.personal_advice_apply",json!({"id":pk,"root_id":"old","session_id":"old","expected_revision":b+1,"enabled":true,"digest":"0".repeat(64),"confirm":true})),
        ("rules.personal_withdraw_preview",json!({"id":pk,"expected_revision":b+1})),
        ("rules.personal_withdraw",json!({"id":pk,"expected_revision":b+1,"digest":"0".repeat(64),"confirm":true})),
    ];
    for (method,p) in requests{assert!(call(&c,method,p).is_err(),"{method}");assert_eq!(state(&c),after)}
    let listing=c.list_normal_roles().unwrap();assert!(open_location::unique(&listing["items"],"provisional_id",&id(&c,"C/notes")).unwrap()["exclusive_component"].is_null());
    drop(c);let c=QualificationCatalog::open(&d.path().join("ledger")).unwrap();assert_eq!(row(&c,&pk),list);
    c.revoke_exclusive_component(b,rev(&c)).unwrap();assert!(c.component_rule_advice(rev(&c)).unwrap()["suggestion"].is_null());assert_eq!(row(&c,&pk),list);assert_eq!(physical(&d.path().join("tree")),files);
    let old=legacy(&c);let baseline=state(&c);let both=call(&c,"rules.personal_list",json!({})).unwrap();assert_eq!(both["items"].as_array().unwrap().len(),2);
    assert_eq!(row(&c,&old)["state"],"disabled_draft");assert_eq!(row(&c,&old)["manifest"]["format"],"personal_component_draft_v101");assert_eq!(row(&c,&pk),list);assert_eq!(state(&c),baseline);
    let r=rev(&c);let wp=call(&c,"rules.personal_withdraw_preview",json!({"id":old,"expected_revision":r})).unwrap();assert_eq!(state(&c),baseline);
    assert_eq!(call(&c,"rules.personal_withdraw",json!({"id":old,"expected_revision":r,"digest":wp["digest"],"confirm":true})).unwrap()["withdrawn"],true);
    assert_eq!(differences(&baseline,&state(&c)),["catalog_meta","operation_journal"].into_iter().map(str::to_owned).collect());
    assert_eq!(row(&c,&old)["state"],"withdrawn");assert_eq!(row(&c,&pk),list);assert_eq!(physical(&d.path().join("tree")),files);
}
#[test]
fn ordinary_component_draft_stale_after_revoke_rejects_without_writing(){
    let d=tempfile::tempdir().unwrap();let c=fixture(d.path());let files=physical(&d.path().join("tree"));assign(&c,"A");let b=assign(&c,"B");let plan=c.component_rule_draft_preview(b).unwrap();
    c.revoke_exclusive_component(b,b).unwrap();let before=state(&c);
    assert_eq!(c.component_rule_draft_save(b,plan["digest"].as_str().unwrap(),true).unwrap_err().code,"ERR_STALE_REVISION");
    assert!(c.component_rule_draft_save(b+1,plan["digest"].as_str().unwrap(),true).is_err());assert_eq!(before,state(&c));
    assert!(call(&c,"rules.personal_list",json!({})).unwrap()["items"].as_array().unwrap().is_empty());assert_eq!(physical(&d.path().join("tree")),files);
}

#[test]
fn ordinary_component_draft_persisted_and_readback_byte_limit_match(){
    // JSON string quotes add two bytes; CJK codepoints count as UTF-8 bytes,
    // the same as SQLite length(CAST(manifest_yaml AS BLOB)).
    let m=json!("a".repeat(MAX_MANIFEST_BYTES-2));
    assert!(manifest_bytes_fit(&m));
    assert!(!manifest_bytes_fit(&json!("a".repeat(MAX_MANIFEST_BYTES-1))));
    assert!(manifest_bytes_fit(&json!("界".repeat((MAX_MANIFEST_BYTES-2)/3))));
    assert!(!manifest_bytes_fit(&json!("界".repeat((MAX_MANIFEST_BYTES-2)/3+1))));
    let db=rusqlite::Connection::open_in_memory().unwrap();
    let count:i64=db.query_row("SELECT length(CAST(? AS BLOB))",[m.to_string()],|r|r.get(0)).unwrap();
    assert_eq!(count,MAX_MANIFEST_BYTES as i64);
}

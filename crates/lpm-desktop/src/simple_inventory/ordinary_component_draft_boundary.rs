use super::*;
#[test]
fn ordinary_component_draft_boundary_requires_normal_exact_request_and_idle(){
    let t=tempfile::tempdir().unwrap();let missing=t.path().join("not-created");
    let host=SimpleInventory::new_normal(missing.clone(),false);
    let preview="scope.simple_component_draft_preview";let save="scope.simple_component_draft_save";let dig="a".repeat(64);
    let req=|method:&str,params:Value|json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
    for (m,p) in [(preview,json!({})),(preview,json!({"expected_revision":0})),(preview,json!({"expected_revision":2,"path":"G:/not-allowed"})),
        (save,json!({"expected_revision":2,"digest":dig})),(save,json!({"expected_revision":2,"digest":"wrong","confirm":true})),
        (save,json!({"expected_revision":2,"digest":dig,"confirm":true,"manifest":{}}))]{
        let q=req(m,p);assert!(is_simple_request(&q));assert_eq!(host.dispatch(q)["error"]["code"],-32602);assert!(!missing.exists());
    }
    for (m,p) in [(preview,json!({"expected_revision":1})),(save,json!({"expected_revision":1,"digest":dig,"confirm":true}))]{
        let q=req(m,p);assert!(is_simple_request(&q));assert_eq!(super::super::dispatch(&missing,q)["error"]["code"],-32601);assert!(!missing.exists());
    }
    let db=t.path().join("db");fs::create_dir(&db).unwrap();lpm_core::initialize(&db).unwrap();
    let host=SimpleInventory::new_normal(db.clone(),false);let list=QualificationCatalog::open(&db).unwrap().list_normal_roles().unwrap();let r=list["global_revision"].as_i64().unwrap();
    *host.scan_batch.lock().unwrap()=Some(ScanBatch{id:"0000000000000001".into(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes});
    for (m,p) in [(preview,json!({"expected_revision":r})),(save,json!({"expected_revision":r,"digest":dig,"confirm":true}))]{
        let q=req(m,p);assert_eq!(host.dispatch(q.clone())["error"]["data"]["internal_code"],"ERR_BUSY");
        assert_eq!(SimpleInventory::new(db.clone(),false).dispatch(q)["error"]["data"]["internal_code"],"ERR_AUTH_DENIED");
    }
    *host.scan_batch.lock().unwrap()=None;
    assert_eq!(host.dispatch(req(preview,json!({"expected_revision":r})))["error"]["data"]["internal_code"],"ERR_STALE_REVISION");
    assert_eq!(host.dispatch(req(save,json!({"expected_revision":r,"digest":dig,"confirm":false})))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
    assert_eq!(QualificationCatalog::open(&db).unwrap().list_normal_roles().unwrap(),list);
}

use lpm_core::{initialize, invoke};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Barrier};

fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    initialize(dir.path()).unwrap();
    let db = Connection::open(dir.path().join("catalog.sqlite3")).unwrap();
    for (id, label) in [("a", "旧名称"), ("b", "第二条")] {
        db.execute("INSERT INTO assets(id,slug,display_name,kind,primary_purpose,purpose_source,created_at,updated_at) VALUES(?1,?1,?2,'project','已有用途','local_doc','past','past')", params![id,label]).unwrap();
    }
    (dir, db)
}

fn update(dir: &Path, id: &str, version: i64, patch: Value) -> Result<Value, lpm_core::CoreError> {
    invoke(dir, "assets.update", json!({"asset_id":id,"expected_revision":version,"patch":patch}))
}

#[test]
fn valid_patch_preserves_unedited_columns_and_physical_files() {
    let (dir, db) = fixture();
    let real = dir.path().join("sample.txt");
    std::fs::write(&real, "stay here").unwrap();
    db.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,delivery_form,created_at,updated_at) VALUES('d','a','run',?1,?1,'dev_repo','past','past')", [real.to_str().unwrap()]).unwrap();
    assert_eq!(update(dir.path(),"a",1,json!({"display_name":"项目甲","primary_purpose":"练习","is_favorite":true,"quick_note":"一\n二"})).unwrap(),json!({"asset_id":"a","revision":2,"global_revision":2}));
    let asset: (String,String,String,bool,String,String,String) = db.query_row(
        "SELECT display_name,primary_purpose,purpose_source,is_favorite,quick_note,kind,slug FROM assets WHERE id='a'",
        [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap();
    assert_eq!(asset,("项目甲".into(),"练习".into(),"user_confirmed".into(),true,"一\n二".into(),"project".into(),"a".into()));
    assert_eq!(db.query_row("SELECT canonical_path FROM deployments WHERE id='d'",[],|r|r.get::<_,String>(0)).unwrap(),real.to_str().unwrap());
    assert_eq!(std::fs::read_to_string(real).unwrap(),"stay here");
    assert_eq!(update(dir.path(),"b",1,json!({"is_favorite":false})).unwrap()["global_revision"],3);
    assert_eq!(db.query_row("SELECT purpose_source FROM assets WHERE id='b'",[],|r| r.get::<_,String>(0)).unwrap(),"local_doc");
    assert_eq!(update(dir.path(),"a",2,json!({"primary_purpose":"","quick_note":""})).unwrap()["revision"],3);
    assert_eq!(db.query_row("SELECT purpose_source FROM assets WHERE id='a'",[],|r|r.get::<_,String>(0)).unwrap(),"unknown");
}

#[test]
fn malformed_or_forbidden_requests_and_stale_rows_never_write() {
    let (dir, db) = fixture();
    for patch in [json!({}),json!({"root_path":null}),json!({"display_name":"valid","kind":"app"}),
      json!({"is_favorite":1}),json!({"quick_note":null}),json!({"display_name":" "}),
      json!({"display_name":"bad\u{0}"}),json!({"purpose_source":"user_confirmed"}),json!({"tags_json":[]})] {
        assert_eq!(update(dir.path(),"a",1,patch).unwrap_err().code,"ERR_VALIDATION");
    }
    for request in [json!({"asset_id":"a","expected_revision":1.0,"patch":{"quick_note":"x"}}),
      json!({"asset_id":"a","expected_revision":1,"patch":{"quick_note":"x"},"path":null})] {
        assert_eq!(invoke(dir.path(),"assets.update",request).unwrap_err().code,"ERR_VALIDATION");
    }
    assert_eq!(update(dir.path(),"none",1,json!({"quick_note":"x"})).unwrap_err().code,"ERR_NOT_FOUND");
    assert_eq!(update(dir.path(),"a",2,json!({"quick_note":"x"})).unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(invoke(dir.path(),"assets.get",json!({"asset_id":"a"})).unwrap()["display_name"],"旧名称");
    assert_eq!(invoke(dir.path(),"assets.search",json!({})).unwrap()["total_assets"],2);
    assert_eq!(invoke(dir.path(),"system.health",json!({})).unwrap()["global_revision"],1);
    assert_eq!(db.query_row("SELECT revision,updated_at,quick_note FROM assets WHERE id='a'",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).unwrap(),(1,"past".into(),"".into()));
}

#[test]
fn two_connections_with_same_expected_revision_have_exactly_one_winner() {
    let (dir, db) = fixture();
    let gate = Arc::new(Barrier::new(3));
    let jobs: Vec<_> = ["writer A","writer B"].into_iter().map(|note| {
        let gate = Arc::clone(&gate);
        let dir = dir.path().to_owned();
        std::thread::spawn(move || { gate.wait(); (note, update(&dir,"a",1,json!({"quick_note":note}))) })
    }).collect();
    gate.wait();
    let results: Vec<_> = jobs.into_iter().map(|t|t.join().unwrap()).collect();
    let (winner,ok) = results.iter().find(|(_, r)| r.is_ok()).unwrap();
    assert_eq!(ok.as_ref().unwrap()["revision"],2);
    let (_,observed_error) = results.iter().find(|(_, r)| r.is_err()).unwrap();
    assert_eq!(observed_error.as_ref().unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(db.query_row("SELECT quick_note,revision FROM assets WHERE id='a'",[],|r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).unwrap(),(winner.to_string(),2));
    assert_eq!(invoke(dir.path(),"system.health",json!({})).unwrap()["global_revision"],2);
}

#[test]
fn broken_global_revision_rolls_back_an_otherwise_valid_row_update() {
    let (dir, db) = fixture();
    db.execute("UPDATE catalog_meta SET global_revision=?1",[i64::MAX]).unwrap();
    assert_eq!(update(dir.path(),"a",1,json!({"display_name":"不应写入"})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(invoke(dir.path(),"assets.get",json!({"asset_id":"a"})).unwrap()["display_name"],"旧名称");
    assert_eq!(invoke(dir.path(),"assets.get",json!({"asset_id":"a"})).unwrap()["revision"],1);
}

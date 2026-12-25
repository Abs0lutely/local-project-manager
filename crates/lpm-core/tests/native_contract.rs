//! Local fixture contracts; no external targets or persistent user data.
use lpm_core::{consume, initialize, invoke, issue};
use rusqlite::{params, Connection};
use serde_json::json;
use std::sync::{Arc,Barrier};

fn count(db:&Connection,q:&str)->i64{db.query_row(q,[],|r|r.get(0)).unwrap()}
const ADD:&str="INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('synthetic','synthetic','Synthetic','project','fake','fake')";
#[test]
fn two_writers_at_most_once_and_no_plaintext() {
    let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();
    let proof=json!({"id":"synthetic","metadata":11});
    let token=issue(d.path(),"restore","cli",&proof).unwrap();
    let gate=Arc::new(Barrier::new(3));
    let workers:Vec<_>=(0..2).map(|_|{
        let path=d.path().to_owned();let token=token.clone();let proof=proof.clone();let gate=gate.clone();
        std::thread::spawn(move||{gate.wait();consume(&path,"restore",&token,&proof,|tx|{tx.execute(ADD,[])?;Ok(())}).map_err(|e|e.code)})
    }).collect();
    gate.wait();
    let results:Vec<_>=workers.into_iter().map(|w|w.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r|r.is_ok()).count(),1);
    assert_eq!(results.iter().filter(|r|**r==Err("ERR_CONFIRM_REQUIRED")).count(),1);
    let db=Connection::open(d.path().join("catalog.sqlite3")).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM assets"),1);
    assert_eq!(count(&db,"SELECT global_revision FROM catalog_meta"),2);
    assert_eq!(count(&db,"SELECT count(*) FROM confirm_tokens WHERE consumed_at IS NOT NULL"),1);
    let stored:String=db.query_row("SELECT token_hash FROM confirm_tokens",[],|r|r.get(0)).unwrap();
    use sha2::{Digest,Sha256};
    assert_eq!(stored,format!("{:x}",Sha256::digest(token.as_bytes())));
    drop(db);
    for f in std::fs::read_dir(d.path()).unwrap() {
        let contents=std::fs::read(f.unwrap().path()).unwrap();
        assert!(!contents.windows(token.len()).any(|p|p==token.as_bytes()));
    }
}
#[test]
fn failing_apply_rolls_back_effect_and_consumption() {
    let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();
    let proof=json!({"id":"synthetic"});
    let token=issue(d.path(),"restore","cli",&proof).unwrap();
    assert!(consume(d.path(),"restore",&token,&proof,|tx|{tx.execute(ADD,[])?;Err(rusqlite::Error::InvalidQuery)}).is_err());
    let db=Connection::open(d.path().join("catalog.sqlite3")).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM assets"),0);
    assert_eq!(count(&db,"SELECT global_revision FROM catalog_meta"),1);
    assert_eq!(count(&db,"SELECT count(*) FROM confirm_tokens WHERE consumed_at IS NULL"),1);
    consume(d.path(),"restore",&token,&proof,|tx|{tx.execute(ADD,[])?;Ok(())}).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM assets"),1);
}
#[test]
fn ddl_foreign_keys_and_trigram_trigger_lifecycle() {
    let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();
    let db=Connection::open(d.path().join("catalog.sqlite3")).unwrap();
    db.pragma_update(None,"foreign_keys",true).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM pragma_foreign_key_check"),0);
    let insert="INSERT INTO kb_documents(id,asset_id,doc_type,title,content_md,created_at,updated_at) VALUES('doc',?1,'quick_note','学习记录','测试四字示例','fake','fake')";
    assert!(db.execute(insert,params!["does-not-exist"]).is_err());
    db.execute(ADD,[]).unwrap();
    db.execute(insert,params!["synthetic"]).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM kb_fts WHERE kb_fts MATCH '四字示'"),1);
    db.execute("UPDATE kb_documents SET content_md='替换内容检查' WHERE id='doc'",[]).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM kb_fts WHERE kb_fts MATCH '四字示'"),0);
    assert_eq!(count(&db,"SELECT count(*) FROM kb_fts WHERE kb_fts MATCH '内容检'"),1);
    db.execute("DELETE FROM assets WHERE id='synthetic'",[]).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM kb_documents WHERE asset_id IS NULL"),1);
    db.execute("DELETE FROM kb_documents WHERE id='doc'",[]).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM kb_fts WHERE kb_fts MATCH '内容检'"),0);
    assert_eq!(count(&db,"SELECT count(*) FROM pragma_foreign_key_check"),0);
}
#[test]
fn missing_metadata_is_rejected_not_regenerated() {
    let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();
    let p=d.path().join("catalog.sqlite3");
    let db=Connection::open(&p).unwrap();
    db.execute("DELETE FROM catalog_meta",[]).unwrap();
    drop(db);
    let before=std::fs::read(&p).unwrap();
    assert_eq!(invoke(d.path(),"system.health",json!({})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(invoke(d.path(),"assets.search",json!({})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(std::fs::read(&p).unwrap(),before);
    let db=Connection::open(&p).unwrap();
    assert_eq!(count(&db,"SELECT count(*) FROM catalog_meta"),0);
}

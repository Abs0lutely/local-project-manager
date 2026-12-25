//! All fixtures created by test; no personal/real catalog.
use lpm_core::{invoke,prepare_catalog_on_startup};
use rusqlite::{Connection,OpenFlags};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{fs,path::Path,sync::{Arc,Barrier}};
const V1:&str=include_str!("../../../migrations/001.sql");
const DB:&str="catalog.sqlite3";
fn old(dir:&Path)->Connection{
    assert_eq!(format!("{:x}",Sha256::digest(V1.as_bytes())),"0c301d4dd5961b27c9101904fb3e24f94fb3ddd5302ad0bba7e026cd406f9734");
    let c=Connection::open(dir.join(DB)).unwrap();
    c.pragma_update(None,"journal_mode","WAL").unwrap();
    c.pragma_update(None,"wal_autocheckpoint",0).unwrap();
    c.pragma_update(None,"foreign_keys",true).unwrap();
    c.execute_batch(V1).unwrap();c
}
fn ro(path:&Path)->Connection{Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()}
fn scalar(c:&Connection,sql:&str)->i64{c.query_row(sql,[],|r|r.get(0)).unwrap()}
fn account(c:&Connection)->(String,String,String,i64,String,String,String){
    c.query_row("SELECT a.id,a.display_name,a.quick_note,a.revision,d.id,e.id,e.env_secret_keys_json FROM assets a
        JOIN deployments d ON a.id=d.asset_id JOIN entrypoints e ON d.id=e.deployment_id WHERE a.id='a-01'",[],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap()
}
#[test]
fn v1_catalog_upgrades_and_preserves_wal_assets(){
    let root=tempfile::tempdir().unwrap();let d=root.path();let existing=old(d);
    existing.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,revision,purpose_source,primary_purpose,created_at,updated_at)
         VALUES('a-01','slug','Original','project','private synthetic note',12,'user_confirmed','learn','t','t')",[]).unwrap();
    existing.execute("INSERT INTO deployments(id,asset_id,label,delivery_form,created_at,updated_at)
         VALUES('dep-01','a-01','work','dev_repo','t','t')",[]).unwrap();
    existing.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,env_secret_keys_json,created_at,updated_at)
         VALUES('entry-01','dep-01','main','cli','command','synthetic-not-launched','[\"@cred:synthetic-ref\"]','t','t')",[]).unwrap();
    existing.execute("UPDATE assets SET display_name='WAL only title' WHERE id='a-01'",[]).unwrap();
    existing.execute("UPDATE catalog_meta SET global_revision=43 WHERE id=1",[]).unwrap();
    existing.execute("INSERT INTO app_settings VALUES('fixture.setting','{\"on\":true}','original-time')",[]).unwrap();
    let expected=account(&existing);
    assert!(fs::metadata(d.join("catalog.sqlite3-wal")).unwrap().len()>32);
    let h=invoke(d,"system.health",json!({})).unwrap();
    assert_eq!(h["schema_version"],1);assert_eq!(h["migration_pending"],true);assert!(!d.join("backups").exists());
    assert_eq!(invoke(d,"assets.update",json!({"asset_id":"a-01","expected_revision":12,"patch":{"display_name":"No"}})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(invoke(d,"catalog.upgrade",json!({})).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
    let result=prepare_catalog_on_startup(d).unwrap().unwrap();
    assert_eq!(result["migrated"],true);
    assert_eq!(result["global_revision"],44);
    let relative=result["backup"]["backup_relative_path"].as_str().unwrap();
    let backup=d.join(relative);assert!(backup.starts_with(d.join("backups")));
    let backup_db=ro(&backup);
    assert_eq!(scalar(&backup_db,"PRAGMA user_version"),1);
    assert_eq!(scalar(&backup_db,"SELECT global_revision FROM catalog_meta"),43);
    assert_eq!(account(&backup_db),expected);
    assert_eq!(scalar(&backup_db,"SELECT count(*) FROM operation_journal"),0);
    let receipt:Value=serde_json::from_slice(&fs::read(backup.parent().unwrap().join("verified-backup.json")).unwrap()).unwrap();
    assert_eq!(receipt["state"],"verified_pre_migration");
    assert_eq!(receipt["sha256"],format!("{:x}",Sha256::digest(fs::read(&backup).unwrap())));
    assert_eq!(receipt["revision"],43);
    let live=ro(&d.join(DB));
    assert_eq!(scalar(&live,"PRAGMA user_version"),9);
    assert_eq!(scalar(&live,"SELECT global_revision FROM catalog_meta"),44);
    assert_eq!(account(&live),expected);
    assert_eq!(live.query_row("SELECT value_json FROM app_settings WHERE key='fixture.setting'",[],|r|r.get::<_,String>(0)).unwrap(),"{\"on\":true}");
    assert_eq!(scalar(&live,"SELECT count(*) FROM schema_migrations"),9);
    assert_eq!(scalar(&live,"SELECT count(*) FROM operation_journal WHERE operation_type='schema_upgrade' AND status='completed'"),1);
    assert_eq!(scalar(&live,"SELECT count(*) FROM sqlite_schema WHERE name='idx_assets_active_display_name'"),1);
    let mut plan=live.prepare("EXPLAIN QUERY PLAN SELECT id,display_name FROM assets WHERE archive_status='active' ORDER BY display_name,id").unwrap();
    assert!(plan.query_map([],|r|r.get::<_,String>(3)).unwrap().map(Result::unwrap)
        .any(|line|line.contains("idx_assets_active_display_name")));
    assert_eq!(invoke(d,"system.health",json!({})).unwrap()["migration_pending"],false);
    assert_eq!(invoke(d,"assets.search",json!({"query":"WAL only"})).unwrap()["items"][0]["id"],"a-01");
    assert_eq!(invoke(d,"catalog.upgrade",json!({"confirm":true})).unwrap()["migrated"],false);
    assert_eq!(fs::read_dir(d.join("backups")).unwrap().count(),1);
}
#[test]
fn future_or_invalid_is_never_migrated(){
    let root=tempfile::tempdir().unwrap();let d=root.path();
    assert!(prepare_catalog_on_startup(d).unwrap().is_none());
    assert_eq!(invoke(d,"system.health",json!({})).unwrap_err().code,"ERR_NOT_FOUND");
    assert_eq!(fs::read_dir(d).unwrap().count(),0);
    assert_eq!(invoke(d,"catalog.upgrade",json!({"confirm":true})).unwrap_err().code,"ERR_NOT_FOUND");
    assert_eq!(fs::read_dir(d).unwrap().count(),0);
    let c=old(d);c.pragma_update(None,"user_version",99).unwrap();drop(c);
    let before=fs::read(d.join(DB)).unwrap();
    let e=prepare_catalog_on_startup(d).unwrap_err();assert_eq!(e.code,"ERR_DB_INCOMPATIBLE");assert!(e.message.contains("升级"));
    assert_eq!(invoke(d,"catalog.upgrade",json!({"confirm":true})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(fs::read(d.join(DB)).unwrap(),before);
    assert!(!d.join("backups").exists());
    let c=Connection::open(d.join(DB)).unwrap();
    c.pragma_update(None,"user_version",1).unwrap();
    c.execute("DROP INDEX idx_deployments_asset",[]).unwrap();
    drop(c);
    let before=fs::read(d.join(DB)).unwrap();
    assert_eq!(invoke(d,"catalog.upgrade",json!({"confirm":true})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(fs::read(d.join(DB)).unwrap(),before);
    assert!(!d.join("backups").exists());
    // A stale/downgraded header with a newer migration journal is not v1.
    let second=tempfile::tempdir().unwrap();
    lpm_core::initialize(second.path()).unwrap();
    let c=Connection::open(second.path().join(DB)).unwrap();
    c.pragma_update(None,"user_version",1).unwrap();drop(c);
    assert_eq!(invoke(second.path(),"catalog.upgrade",json!({"confirm":true})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert!(!second.path().join("backups").exists());
}
#[test]
fn concurrent_upgrade_is_idempotent(){
    let root=tempfile::tempdir().unwrap();let d=root.path().to_path_buf();
    drop(old(&d));
    let barrier=Arc::new(Barrier::new(2));
    let workers=(0..2).map(|_|{let p=d.clone();let b=barrier.clone();std::thread::spawn(move||{
        b.wait();invoke(&p,"catalog.upgrade",json!({"confirm":true})).unwrap()["migrated"].as_bool().unwrap()
    })}).collect::<Vec<_>>();
    assert_eq!(workers.into_iter().map(|w|w.join().unwrap() as u32).sum::<u32>(),1);
    let c=ro(&d.join(DB));assert_eq!(scalar(&c,"PRAGMA user_version"),9);
    assert_eq!(scalar(&c,"SELECT count(*) FROM operation_journal WHERE operation_type='schema_upgrade'"),1);
    assert_eq!(fs::read_dir(d.join("backups")).unwrap().count(),1);
}
#[test]
fn blocked_backup_aborts_without_schema_changes(){
    let root=tempfile::tempdir().unwrap();let d=root.path();
    drop(old(d));
    fs::write(d.join("backups"),b"unrelated synthetic marker").unwrap();
    let e=invoke(d,"catalog.upgrade",json!({"confirm":true})).unwrap_err();
    assert_eq!(e.code,"ERR_IO_PERMISSION");
    assert!(e.message.contains("迁移编号"));
    assert_eq!(fs::read(d.join("backups")).unwrap(),b"unrelated synthetic marker");
    let c=ro(&d.join(DB));
    assert_eq!(scalar(&c,"PRAGMA user_version"),1);
    assert_eq!(scalar(&c,"SELECT global_revision FROM catalog_meta"),1);
    assert_eq!(scalar(&c,"SELECT count(*) FROM schema_migrations"),1);
    assert_eq!(scalar(&c,"SELECT count(*) FROM operation_journal"),0);
}

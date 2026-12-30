use super::*;

#[test]
fn removal_upgrade_24_to_25_preserves_receipts_and_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let old = Connection::open(dir.path().join(DB)).unwrap();
    for sql in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17,DDL18,DDL19,DDL20,DDL21,DDL22,DDL23,DDL24] {
        old.execute_batch(sql).unwrap();
    }
    old.execute("INSERT INTO confirm_tokens VALUES('old','merge_assets','cli',1,'digest',1,'{}',datetime('now','+900 seconds'),NULL,datetime('now'))",[]).unwrap();
    old.execute("INSERT INTO assign_parent_tokens VALUES(?1,'gui',2,?1,?1,1,datetime('now'),datetime('now','+900 seconds'),NULL)",["a".repeat(64)]).unwrap();
    old.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('a','a','Preserved','app','keep','t','t')",[]).unwrap();
    let original_schema=schema(&old).unwrap();
    let preserved=|c:&Connection| {
        assert_eq!(c.query_row("SELECT count(*) FROM confirm_tokens WHERE token_hash='old' AND operation_type='merge_assets' AND consumed_at IS NULL",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        assert_eq!(c.query_row("SELECT count(*) FROM assign_parent_tokens WHERE actor_kind='gui' AND consumed_at IS NULL",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='a'",[],|r|r.get::<_,String>(0)).unwrap(),"keep");
    };
    drop(old);
    let plan=startup_migration_plan(dir.path()).unwrap().unwrap();
    assert_eq!((plan.from,plan.to,plan.revision),(24,25,1));
    let err=migrate_bound_impl(dir.path(),Some(&plan),|tx|{
        assert_eq!(validate_header(tx).unwrap(),25);
        assert_eq!(tx.query_row("SELECT count(*) FROM remove_catalog_tokens",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        preserved(tx);
        Err(err("ERR_DB_INCOMPATIBLE","controlled remove token rollback"))
    }).unwrap_err();
    assert!(err.message.contains("controlled remove token rollback"));
    let live=raw_connection(dir.path(),false).unwrap();
    assert_eq!(schema(&live).unwrap(),original_schema);
    assert_eq!(validate_header(&live).unwrap(),24);
    assert_eq!(revision(&live).unwrap(),1);
    preserved(&live);
    drop(live);
    assert_eq!(apply_startup_migration(dir.path(),&plan).unwrap()["global_revision"],2);
    let live=raw_connection(dir.path(),false).unwrap();
    assert_eq!(validate_header(&live).unwrap(),25);
    preserved(&live);
    assert!(original_schema.iter().all(|row|schema(&live).unwrap().contains(row)));
    verify_integrity(&live).unwrap();
    for path in fs::read_dir(dir.path().join("backups")).unwrap() {
        let dir=path.unwrap().path();
        assert!(dir.join("verified-backup.json").is_file());
        let backup=Connection::open_with_flags(dir.join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&backup).unwrap(),24);
        assert_eq!(schema(&backup).unwrap(),original_schema);
        preserved(&backup);
    }
}

#[test]
fn prior_23_catalog_upgrades_directly_to_25_without_recreating_old_rows() {
    let dir=tempfile::tempdir().unwrap();
    let c=Connection::open(dir.path().join(DB)).unwrap();
    for sql in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17,DDL18,DDL19,DDL20,DDL21,DDL22,DDL23] {
        c.execute_batch(sql).unwrap();
    }
    c.execute("INSERT INTO confirm_tokens VALUES('prior','split_deployment','cli',1,'digest',1,'{}',datetime('now','+900 seconds'),NULL,datetime('now'))",[]).unwrap();
    let schema23=schema(&c).unwrap();
    drop(c);
    let plan=startup_migration_plan(dir.path()).unwrap().unwrap();
    assert_eq!((plan.from,plan.to,plan.revision),(23,25,1));
    apply_startup_migration(dir.path(),&plan).unwrap();
    let live=raw_connection(dir.path(),false).unwrap();
    assert_eq!(validate_header(&live).unwrap(),25);
    assert_eq!(revision(&live).unwrap(),2);
    assert_eq!(live.query_row("SELECT count(*) FROM confirm_tokens WHERE token_hash='prior' AND operation_type='split_deployment'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    assert_eq!(live.query_row("SELECT count(*) FROM assign_parent_tokens",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(live.query_row("SELECT count(*) FROM remove_catalog_tokens",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert!(schema23.iter().all(|row|schema(&live).unwrap().contains(row)));
    verify_integrity(&live).unwrap();
}

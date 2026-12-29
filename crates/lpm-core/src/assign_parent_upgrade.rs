use super::*;

#[test]
fn parent_token_upgrade_rolls_back_and_preserves_existing_confirmations() {
    let dir = tempfile::tempdir().unwrap();
    let old = Connection::open(dir.path().join(DB)).unwrap();
    for sql in [
        DDL, DDL2, DDL3, DDL4, DDL5, DDL6, DDL7, DDL8, DDL9, DDL10, DDL11, DDL12, DDL13, DDL14,
        DDL15, DDL16, DDL17, DDL18, DDL19, DDL20, DDL21, DDL22, DDL23,
    ] {
        old.execute_batch(sql).unwrap();
    }
    old.execute("INSERT INTO confirm_tokens VALUES('existing','split_deployment','cli',1,'digest',1,'{}',datetime('now','+900 seconds'),NULL,datetime('now'))",[]).unwrap();
    let before = schema(&old).unwrap();
    drop(old);
    let plan = startup_migration_plan(dir.path()).unwrap().unwrap();
    assert_eq!((plan.from, plan.to, plan.revision), (23, 24, 1));
    assert!(!dir.path().join("backups").exists());
    let failure = migrate_bound_impl(dir.path(), Some(&plan), |tx| {
        assert_eq!(validate_header(tx).unwrap(), 24);
        assert_eq!(
            tx.query_row("SELECT count(*) FROM assign_parent_tokens", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        Err(err(
            "ERR_DB_INCOMPATIBLE",
            "controlled parent token rollback",
        ))
    })
    .unwrap_err();
    assert!(failure.message.contains("controlled parent token rollback"));
    let check = |db: &Connection| {
        assert_eq!(db.query_row("SELECT count(*) FROM confirm_tokens WHERE token_hash='existing' AND operation_type='split_deployment' AND consumed_at IS NULL",[],|r|r.get::<_,i64>(0)).unwrap(),1)
    };
    let live = raw_connection(dir.path(), false).unwrap();
    assert_eq!(schema(&live).unwrap(), before);
    assert_eq!(validate_header(&live).unwrap(), 23);
    assert_eq!(revision(&live).unwrap(), 1);
    check(&live);
    drop(live);
    let result = apply_startup_migration(dir.path(), &plan).unwrap();
    assert_eq!(result["global_revision"], 2);
    let live = raw_connection(dir.path(), false).unwrap();
    assert_eq!(validate_header(&live).unwrap(), 24);
    check(&live);
    let mut count = 0;
    for entry in fs::read_dir(dir.path().join("backups")).unwrap() {
        let path = entry.unwrap().path();
        assert!(path.join("verified-backup.json").is_file());
        let backup =
            Connection::open_with_flags(path.join(DB), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&backup).unwrap(), 23);
        assert_eq!(schema(&backup).unwrap(), before);
        check(&backup);
        count += 1;
    }
    assert_eq!(count, 2);
}

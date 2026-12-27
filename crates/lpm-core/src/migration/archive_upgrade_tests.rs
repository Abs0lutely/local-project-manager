use super::*;
fn old_v10(dir:&Path){
    let c=Connection::open(dir.join(DB)).unwrap();
    for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10]{c.execute_batch(ddl).unwrap();}
    c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','project','keep note','now','now')",[]).unwrap();
    c.execute("INSERT INTO provisional_shallow_reports VALUES('report','vol','root','X:/old','{}','first','last',1)",[]).unwrap();
    c.execute("INSERT INTO provisional_shallow_candidates VALUES('stable','vol','root','project_names','old','unclassified','{}','report','first','last',1)",[]).unwrap();
}
#[test]
fn s1_v10_upgrade_explicit_backup_and_old_records_preserved(){
    let tmp=tempfile::tempdir().unwrap();old_v10(tmp.path());let path=tmp.path().join(DB);
    let before=fs::read(&path).unwrap();
    let plan=startup_migration_plan(tmp.path()).unwrap().unwrap();
    assert_eq!((plan.from,plan.to),(10,11));
    assert_eq!(fs::read(&path).unwrap(),before);
    let result=apply_startup_migration(tmp.path(),&plan).unwrap();
    assert_eq!(result["schema_version"],11);
    let backup=tmp.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
    let old=Connection::open_with_flags(&backup,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let live=raw_connection(tmp.path(),false).unwrap();
    assert_eq!(validate_header(&old).unwrap(),10);assert_eq!(validate_header(&live).unwrap(),11);
    for db in [&old,&live]{
        assert_eq!(db.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep note");
        assert_eq!(db.query_row("SELECT first_seen FROM provisional_shallow_candidates WHERE provisional_id='stable'",[],|r|r.get::<_,String>(0)).unwrap(),"first");
        assert_eq!(db.query_row("SELECT report_json FROM provisional_shallow_reports WHERE report_digest='report'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
        verify_integrity(db).unwrap();
    }
    assert_eq!(live.query_row("SELECT count(*) FROM provisional_shallow_file_candidates",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(revision(&live).unwrap(),2);assert_eq!(revision(&old).unwrap(),1);
}
#[test]
fn s1_v10_fault_does_not_half_upgrade(){
    let tmp=tempfile::tempdir().unwrap();old_v10(tmp.path());
    assert!(migrate_impl(tmp.path(),|_|Err(schema_error("fixture fault after DDL11"))).is_err());
    let c=raw_connection(tmp.path(),false).unwrap();assert_eq!(validate_header(&c).unwrap(),10);
    assert_eq!(revision(&c).unwrap(),1);
    assert_eq!(c.query_row("SELECT count(*) FROM sqlite_schema WHERE name='provisional_shallow_file_candidates'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(c.query_row("SELECT provisional_id FROM provisional_shallow_candidates",[],|r|r.get::<_,String>(0)).unwrap(),"stable");
    verify_integrity(&c).unwrap();
}

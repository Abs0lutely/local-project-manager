use super::*;
use std::{cell::Cell,time::Instant};

thread_local! {
    static BUILDS:Cell<(usize,u128)>=const{Cell::new((0,0))};
}
// Only the actual, uncached program-DDL constructor uses this test probe.
pub(super) struct BuildProbe(Instant);
impl BuildProbe {
    pub(super) fn start()->Self{Self(Instant::now())}
}
impl Drop for BuildProbe{
    fn drop(&mut self){
        BUILDS.with(|s|{let (n,us)=s.get();s.set((n+1,us+self.0.elapsed().as_micros()))});
    }
}
fn stats()->(usize,u128){BUILDS.with(Cell::get)}

#[test]
fn repeated_real_header_validation_does_not_rebuild_program_ddl(){
    let d=tempfile::tempdir().unwrap();
    initialize(d.path()).unwrap();
    let c=Connection::open(d.path().join(DB)).unwrap();
    let before=stats();let t=Instant::now();
    assert_eq!(validate_header(&c).unwrap(),CURRENT);
    let first_total=t.elapsed().as_micros();let first=stats();
    let t=Instant::now();assert_eq!(validate_header(&c).unwrap(),CURRENT);
    let second_total=t.elapsed().as_micros();let second=stats();
    println!("P4_SCHEMA_BUILD_RED_GREEN first_builds={} first_build_us={} first_total_us={} second_builds={} second_build_us={} second_total_us={}",
        first.0-before.0,first.1-before.1,first_total,second.0-first.0,second.1-first.1,second_total);
    assert_eq!(second.0-first.0,0,"a second real DB header validation must reuse the immutable program DDL expectation");
}

#[test]
fn cached_reference_never_accepts_another_or_changed_live_catalog(){
    let a=tempfile::tempdir().unwrap();let b=tempfile::tempdir().unwrap();
    initialize(a.path()).unwrap();initialize(b.path()).unwrap();
    let a=Connection::open(a.path().join(DB)).unwrap();
    let b=Connection::open(b.path().join(DB)).unwrap();
    assert_eq!(validate_header(&a).unwrap(),CURRENT);
    assert_eq!(validate_header(&b).unwrap(),CURRENT);
    // A different real schema may have the identical user_version.
    b.execute_batch("ALTER TABLE assign_parent_tokens ADD COLUMN bad_column TEXT").unwrap();
    assert_eq!(validate_header(&b).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    assert_eq!(validate_header(&a).unwrap(),CURRENT);
    // The same warm database also has to have current, valid migration rows.
    a.execute("UPDATE schema_migrations SET name='invalid-test-ledger' WHERE version=?",[CURRENT]).unwrap();
    assert_eq!(validate_header(&a).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
    a.pragma_update(None,"user_version",CURRENT+1).unwrap();
    assert_eq!(validate_header(&a).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
}

#[test]
fn fixed_expectations_keep_schema_version_and_picker_separate(){
    let v3=expected_schema_with_picker(3,false).unwrap();
    let v4=expected_schema_with_picker(4,false).unwrap();
    assert!(!v3.iter().any(|r|r.1=="archive_package_details"));
    assert!(v4.iter().any(|r|r.1=="archive_package_details"));
    let plain=expected_schema_with_picker(CURRENT,false).unwrap();
    let picker=expected_schema_with_picker(CURRENT,true).unwrap();
    assert!(!plain.iter().any(|r|r.1=="scope_picker_meta"||r.1=="scope_picker_root"));
    assert!(picker.iter().any(|r|r.1=="scope_picker_meta"));
    assert!(picker.iter().any(|r|r.1=="scope_picker_root"));
    let again=expected_schema_with_picker(3,false).unwrap();
    assert_eq!(again,v3);
}

#![cfg(feature="fixture-lab")]
use lpm_core::cleanup_fixture::{Interrupt,Lab,Recovery};

#[test]
fn denial_and_expiry_never_move_file(){
    let lab=Lab::new().unwrap();
    lab.deny(lab.preview().unwrap());
    assert_eq!(lab.recovery().unwrap(),Recovery::NoAttempt);
    let p=lab.preview().unwrap();lab.expire_for_test().unwrap();
    assert_eq!(lab.apply(&p,Interrupt::None).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
    assert!(lab.source_present());
    assert!(!lab.quarantine_present());
    assert_eq!(lab.recovery().unwrap(),Recovery::NoAttempt);
}
#[test]
fn replacement_at_same_path_invalidates_preview(){
    let lab=Lab::new().unwrap();let p=lab.preview().unwrap();
    lab.replace_for_test(b"other inert bytes").unwrap();
    assert_eq!(lab.apply(&p,Interrupt::None).unwrap_err().code,"ERR_STALE_REVISION");
    assert!(lab.source_present());
    assert!(!lab.quarantine_present());
}
#[test]
fn accepted_move_preserves_all_bytes_one_time(){
    let lab=Lab::new().unwrap();let p=lab.preview().unwrap();
    lab.apply(&p,Interrupt::None).unwrap();
    assert_eq!(lab.recovery().unwrap(),Recovery::MovedAndCommitted);
    assert_eq!(lab.quarantine_bytes().unwrap(),b"isolated synthetic fixture bytes; never execute");
    assert_eq!(lab.apply(&p,Interrupt::None).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
    assert!(!lab.source_present());
}
#[test]
fn interruption_before_move_leaves_retriable_source(){
    let lab=Lab::new().unwrap();let p=lab.preview().unwrap();
    assert!(lab.apply(&p,Interrupt::AfterPrepare).is_err());
    assert_eq!(lab.recovery().unwrap(),Recovery::PreparedSourceIntact);
    assert!(lab.source_present());assert!(!lab.quarantine_present());
    lab.apply(&p,Interrupt::None).unwrap();
    assert_eq!(lab.recovery().unwrap(),Recovery::MovedAndCommitted);
}
#[test]
fn interruption_after_move_preserves_quarantine_and_never_replays(){
    let lab=Lab::new().unwrap();let p=lab.preview().unwrap();
    assert!(lab.apply(&p,Interrupt::AfterMove).is_err());
    assert_eq!(lab.recovery().unwrap(),Recovery::MovedButUncommitted);
    assert!(!lab.source_present());assert!(lab.quarantine_present());
    assert_eq!(lab.apply(&p,Interrupt::None).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
    assert_eq!(lab.recovery().unwrap(),Recovery::MovedButUncommitted);
}

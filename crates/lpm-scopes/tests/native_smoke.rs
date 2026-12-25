#[cfg(windows)]
#[test]
#[ignore = "Opt-in on a real Windows test host. Opens only the local mount and child temp fixture; does not scan."]
fn native_win32_temporary_directory_lease_and_volume() {
    use pandian_m1_scopes::{Windows,Platform,lease,DriveKind};
    use std::{fs,path::PathBuf};
    let base = std::env::temp_dir();
    let path = base.join(format!("pandian-scope-native-{}",std::process::id()));
    fs::create_dir(&path).expect("fresh temp fixture");
    struct Owned(PathBuf);
    impl Drop for Owned {fn drop(&mut self){let _=fs::remove_dir(&self.0);}}
    let _owned=Owned(path.clone());
    let path=path.to_str().expect("valid Unicode path");
    let leaf = lease(path).expect("ordinary local folder; move TEMP to an ordinary NTFS test volume if necessary");
    let d = leaf.directories.last().unwrap();
    assert!(d.identity.volume_id.starts_with("win-") && d.identity.volume_instance.is_some());
    assert_ne!(leaf.directories.first().unwrap().identity.file_id,d.identity.file_id);
    let drives=Windows.drive_letters().expect("local OS drive mask");
    let letter=d.path.chars().next().unwrap();
    assert!(drives.contains(&letter));
    assert_eq!(Windows.drive_kind(letter),DriveKind::Fixed);
}

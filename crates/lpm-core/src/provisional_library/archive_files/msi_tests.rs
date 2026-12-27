use super::super::QualificationCatalog;
use std::{fs, os::fd::AsRawFd, path::Path};

const MSI: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lpm-scanner/src/shallow_msi_format/fixture/basic.msi"
));

fn report(root: &Path) -> crate::shallow_project_preview::TrustedShallowReport {
    let identity = pandian_scanner::observe_item_identity(root).unwrap();
    let handle = fs::File::open(root).unwrap();
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", handle.as_raw_fd())).unwrap();
    let mount = info
        .lines()
        .find_map(|line| line.strip_prefix("mnt_id:"))
        .unwrap()
        .trim();
    crate::shallow_project_preview::observe_expected_root_with_archives(
        root,
        &identity,
        &format!("mount-{mount}"),
        &mut |_, _| {},
    )
    .unwrap()
}

#[test]
fn s1b_msi_persists_in_existing_archive_library_and_reopens_without_rescan() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("scope");
    let data = temp.path().join("catalog");
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(root.join("a/b/c/d")).unwrap();
    for name in [
        "a/b/c/Package.MSI",
        "a/b/c/d/TooDeep.msi",
        "WrongExtension.zip",
        "Private.msi",
    ] {
        fs::write(root.join(name), MSI).unwrap();
    }
    fs::hard_link(root.join("a/b/c/Package.MSI"), root.join("alias.msi")).unwrap();
    fs::write(root.join("truncated.msi"), &MSI[..440]).unwrap();
    fs::write(root.join("fake.msi"), b"PK\x03\x04 fake installer").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(root.join("Private.msi"), fs::Permissions::from_mode(0)).unwrap();
    std::os::unix::fs::symlink(root.join("a/b/c/Package.MSI"), root.join("linked.msi")).unwrap();

    let observed = report(&root);
    let files = &observed.as_json()["archive_files"];
    assert_eq!(files["name_candidates"], 1);
    assert_eq!(files["rejected"], 1);
    assert_eq!(files["msi"]["name_candidates"], 5);
    assert_eq!(files["msi"]["rejected"], 1);
    assert_eq!(files["items"].as_array().unwrap().len(), 3);
    crate::initialize(&data).unwrap();
    let catalog = QualificationCatalog::open(&data).unwrap();
    let save = catalog.save(&observed).unwrap();
    assert_eq!(save["inserted"], 3);
    let first = catalog.list_normal_roles().unwrap();
    let rows = first["items"].as_array().unwrap();
    let package = rows
        .iter()
        .find(|row| row["category"] == "archive")
        .unwrap();
    assert_eq!(package["relative_file_path"], "a/b/c/Package.MSI");
    assert_eq!(package["file_evidence"]["proof"]["format"], "msi");
    assert_eq!(
        package["file_evidence"]["proof"]["installer_verified"],
        false
    );
    assert_eq!(
        package["file_evidence"]["aliases"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for (name, reason) in [
        ("truncated.msi", "msi_database_unconfirmed"),
        ("Private.msi", "content_unavailable"),
    ] {
        let row = rows
            .iter()
            .find(|row| row["relative_file_path"] == name)
            .unwrap();
        assert_eq!(row["category"], "unclassified");
        assert_eq!(row["file_evidence"]["proof"]["reason"], reason);
    }
    assert!(catalog.list().unwrap()["items"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(catalog.save(&report(&root)).unwrap()["inserted"], 0);
    let latest = catalog.list_normal_roles().unwrap();
    assert_eq!(
        latest["items"][0]["provisional_id"],
        first["items"][0]["provisional_id"]
    );
    drop(catalog);
    fs::rename(&root, temp.path().join("unavailable")).unwrap();
    let reopened = QualificationCatalog::open(&data)
        .unwrap()
        .list_normal_roles()
        .unwrap();
    assert_eq!(reopened, latest);
    println!("S1B_NORMAL_LIST={reopened}");
}

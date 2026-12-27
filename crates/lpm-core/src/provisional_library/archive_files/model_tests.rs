use super::super::{read_report, QualificationCatalog};
use std::{fs, os::fd::AsRawFd, path::Path};

const GGUF: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf"
));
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

fn row<'a>(response: &'a serde_json::Value, path: &str) -> &'a serde_json::Value {
    response["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["relative_file_path"] == path)
        .unwrap()
}

#[test]
fn s2a_gguf_normal_catalog_preserves_archives_and_reopens_without_a_scan() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("scope");
    let data = temporary.path().join("catalog");
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(root.join("a/b/c/d")).unwrap();
    fs::write(root.join("Original.msi"), MSI).unwrap();
    fs::write(root.join("Changed.msi"), MSI).unwrap();
    // Standard empty ZIP, kept in its existing category.
    fs::write(
        root.join("Original.zip"),
        [b"PK\x05\x06".as_slice(), &[0; 18]].concat(),
    )
    .unwrap();
    crate::initialize(&data).unwrap();
    let catalog = QualificationCatalog::open(&data).unwrap();
    let old_save = catalog.save(&report(&root)).unwrap();
    let old_list = catalog.list_normal_roles().unwrap();

    fs::write(root.join("a/b/c/Observed.GGUF"), GGUF).unwrap();
    fs::hard_link(
        root.join("a/b/c/Observed.GGUF"),
        root.join("model-alias.gguf"),
    )
    .unwrap();
    fs::write(root.join("a/b/c/d/TooDeep.gguf"), GGUF).unwrap();
    fs::write(root.join("fake.gguf"), b"PK\x03\x04").unwrap();
    fs::write(root.join("truncated.gguf"), &GGUF[..24]).unwrap();
    let mut budget = GGUF.to_vec();
    budget[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
    fs::write(root.join("budget.gguf"), budget).unwrap();
    fs::rename(root.join("Changed.msi"), root.join("Changed.gguf")).unwrap();
    fs::write(root.join("Changed.gguf"), GGUF).unwrap(); // same physical file
    std::os::unix::fs::symlink(root.join("a/b/c/Observed.GGUF"), root.join("linked.gguf")).unwrap();

    let observed = report(&root);
    assert_eq!(observed.as_json()["model_files"]["name_candidates"], 6);
    assert_eq!(observed.as_json()["model_files"]["rejected"], 1);
    assert_eq!(catalog.save(&observed).unwrap()["inserted"], 3);
    let current = catalog.list_normal_roles().unwrap();
    for path in ["Original.msi", "Original.zip"] {
        assert_eq!(row(&current, path)["category"], "archive");
        assert_eq!(
            row(&current, path)["provisional_id"],
            row(&old_list, path)["provisional_id"]
        );
        assert_eq!(
            row(&current, path)["file_evidence"],
            row(&old_list, path)["file_evidence"]
        );
    }
    let model = row(&current, "a/b/c/Observed.GGUF");
    assert_eq!(model["category"], "model");
    assert_eq!(model["source_family"], "model_files");
    assert_eq!(
        model["file_evidence"]["aliases"].as_array().unwrap().len(),
        2
    );
    assert_eq!(
        row(&current, "Changed.gguf")["provisional_id"],
        row(&old_list, "Changed.msi")["provisional_id"]
    );
    assert_eq!(
        row(&current, "Changed.gguf")["first_seen"],
        row(&old_list, "Changed.msi")["first_seen"]
    );
    assert_eq!(current["items"].as_array().unwrap().len(), 6);
    for (path, reason) in [
        ("budget.gguf", "gguf_metadata_budget"),
        ("truncated.gguf", "gguf_structure_unconfirmed"),
    ] {
        assert_eq!(row(&current, path)["category"], "unclassified");
        assert_eq!(
            row(&current, path)["file_evidence"]["proof"]["reason"],
            reason
        );
    }
    let old_report = read_report(
        &data,
        &serde_json::json!({"report_digest":old_save["report_digest"]}),
    )
    .unwrap();
    assert_eq!(
        old_report["report"]["archive_files"]["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(catalog.save(&report(&root)).unwrap()["inserted"], 0);
    let latest = catalog.list_normal_roles().unwrap();
    assert!(catalog.list().unwrap()["items"]
        .as_array()
        .unwrap()
        .is_empty());
    drop(catalog);
    fs::rename(&root, temporary.path().join("unavailable")).unwrap();
    let reopened = QualificationCatalog::open(&data)
        .unwrap()
        .list_normal_roles()
        .unwrap();
    assert_eq!(reopened, latest);
    println!("S2A_NORMAL_LIST={reopened}");
}

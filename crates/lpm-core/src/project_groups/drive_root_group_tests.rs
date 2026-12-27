use super::*;
use crate::shallow_software::SoftwareCandidateCollector;
use pandian_scanner::shallow_inventory::enumerate;
use serde_json::json;
use std::{fs, path::Path};

fn collect(root: &Path, files: &[&str]) -> SoftwareCandidateReport {
    fs::create_dir_all(root).unwrap();
    for name in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"inert synthetic name evidence").unwrap();
    }
    let mut collector = SoftwareCandidateCollector::new().unwrap();
    let summary = enumerate(root, |event| collector.observe(event)).unwrap();
    collector.finish(&summary).unwrap()
}

#[test]
fn isolated_drive_root_keeps_original_name_and_ancestor_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let files = [
        "root-run.exe",
        "root-script.cmd",
        "Product-v1/product.exe",
        "Product-v1/data/bin/runtime.exe",
        "Product-v10/prefix-other.exe",
        "Second/second.exe",
        "Context/Cargo.toml",
        "Context/project-tool.exe",
    ];
    let path = temp.path().join("first");
    #[cfg(target_os = "linux")]
    {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let nested = path.join("Product-v1/data/bin");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join(OsString::from_vec(vec![0xff])), b"not read").unwrap();
    }
    let original = collect(&path, &files);
    let before = serde_json::to_value(&original).unwrap();
    let legacy = group_software_candidates(&original);
    assert_eq!(legacy.group_count, Some(1));
    assert_eq!(legacy.nested_candidate_count, Some(4));
    // This is a synthetic policy exercise. The temporary directory is not
    // passed off as a physical Windows drive root.
    let isolated = software_groups(&original, true);
    assert_eq!(isolated.group_count, Some(4));
    assert_eq!(isolated.observed_candidate_count, 5);
    assert_eq!(isolated.nested_candidate_count, Some(1));
    assert_eq!(isolated.root_identity, original.root_identity);
    assert_eq!(isolated.groups[0].relative_root, ".");
    assert_eq!(isolated.groups[0].members.len(), 1);
    assert_eq!(original.candidates[0].evidence.len(), 2);
    assert_eq!(isolated.groups[1].relative_root, "Product-v1");
    assert_eq!(
        isolated.groups[1].members,
        [
            GroupMember {
                relative_root: "Product-v1".into(),
                nearest_candidate_ancestor: Some(".".into()),
            },
            GroupMember {
                relative_root: "Product-v1/data/bin".into(),
                nearest_candidate_ancestor: Some("Product-v1".into()),
            }
        ]
    );
    assert_eq!(isolated.groups[2].relative_root, "Product-v10");
    assert_eq!(isolated.groups[3].relative_root, "Second");
    assert_eq!(before, serde_json::to_value(&original).unwrap());
    assert_eq!(original.deferred.len(), 1);
    assert_eq!(
        original.deferred[0].nearest_candidate_ancestor.as_deref(),
        Some(".")
    );
    #[cfg(target_os = "linux")]
    assert!(!original.inventory_scope_complete);

    let other = collect(&temp.path().join("other"), &files);
    let other_groups = software_groups(&other, true);
    assert_ne!(other_groups.root_identity, isolated.root_identity);
    assert_eq!(other_groups.groups, isolated.groups);
    let dto = software_groups_for_preview(&original, true);
    assert_eq!(dto["boundary_policy"], "windows_drive_root_isolated");
    println!("R15_TEST_GROUPS={dto}");
}

#[test]
fn validates_raw_links_even_if_the_drive_root_isolated() {
    let temp = tempfile::tempdir().unwrap();
    let report = collect(
        &temp.path().join("ordinary"),
        &["product.exe", "data/bin/runtime.exe"],
    );
    let ordinary = group_software_candidates(&report);
    assert_eq!(ordinary.group_count, Some(1));
    assert_eq!(ordinary.observed_candidate_count, 2);
    assert_eq!(ordinary.nested_candidate_count, Some(1));
    assert!(serde_json::to_value(ordinary)
        .unwrap()
        .get("boundary_policy")
        .is_none());

    for bad_parent in [None, Some("missing"), Some("data/bin")] {
        let mut invalid = report.clone();
        invalid.candidates[1].nearest_candidate_ancestor = bad_parent.map(str::to_owned);
        assert_unavailable(&invalid);
    }
    let mut invalid = report.clone();
    invalid.candidates.push(invalid.candidates[0].clone());
    assert_unavailable(&invalid);
    let mut invalid = report.clone();
    invalid.root_identity = json!({"volume_id":"incomplete"});
    assert_unavailable(&invalid);

    let no_root = collect(&temp.path().join("no-root"), &["plain/program.exe"]);
    let grouped = software_groups(&no_root, true);
    assert_eq!(grouped.group_count, Some(1));
    assert_eq!(grouped.groups[0].relative_root, "plain");
    let empty = collect(&temp.path().join("empty"), &[]);
    let grouped = software_groups(&empty, true);
    assert_eq!(grouped.group_count, Some(0));
    assert_eq!(grouped.observed_candidate_count, 0);
    assert_eq!(grouped.nested_candidate_count, Some(0));
}

fn assert_unavailable(report: &SoftwareCandidateReport) {
    let groups = software_groups(report, true);
    assert_eq!(groups.state, "unavailable");
    assert_eq!(groups.reason, Some("invalid_candidate_ancestry"));
    assert_eq!(groups.root_identity, report.root_identity);
    assert_eq!(groups.observed_candidate_count, report.candidates.len());
    assert_eq!(groups.group_count, None);
    assert_eq!(groups.nested_candidate_count, None);
    assert!(groups.groups.is_empty());
}

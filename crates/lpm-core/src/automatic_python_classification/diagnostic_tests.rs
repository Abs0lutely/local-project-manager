use super::*;
use crate::{shallow_project_preview::observe_shallow_report, QualificationCatalog};
use std::fs;

#[cfg(any(target_os = "linux", windows))]
#[test]
fn diagnosed_pipeline_retains_same_decision_and_persists_fixed_stage() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    let data = t.path().join("catalog");
    fs::create_dir(&data).unwrap();
    for (relative, source) in [
        ("good", b"import os\ndef f(): pass\n".as_slice()),
        ("bad", b"import os bogus\ndef f(!!!): pass\n".as_slice()),
    ] {
        let p = root.join(relative);
        fs::create_dir_all(p.join(".git")).unwrap();
        fs::write(p.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
        fs::write(p.join("requirements.txt"), b"fastapi==0.1\n").unwrap();
        fs::write(p.join("README.md"), b"synthetic marker").unwrap();
        fs::write(p.join("web.py"), source).unwrap();
    }
    crate::initialize(&data).unwrap();
    let mut report = observe_shallow_report(&root).unwrap();
    assert!(report
        .as_json()
        .get("automatic_project_classification")
        .is_none());
    report.classify_python_projects(&root, None);
    let decisions = report.as_json()["automatic_project_classification"]["groups"]
        .as_array()
        .unwrap();
    let good = decisions
        .iter()
        .find(|d| d["relative_root"] == "good")
        .unwrap();
    let bad = decisions
        .iter()
        .find(|d| d["relative_root"] == "bad")
        .unwrap();
    assert_eq!(
        good["category"],
        "project",
        "synthetic pipeline stage {:?}",
        good.get("probe_rejection")
    );
    assert_eq!(bad["category"], "unclassified");
    assert_eq!(bad["reason"], "structure_not_verified");
    assert_eq!(
        bad["probe_rejection"],
        json!({"stage":"source_shape","detail":"shape_not_recognized"})
    );
    assert!(!bad.to_string().contains("bogus"));
    let cat = QualificationCatalog::open(&data).unwrap();
    let save = cat.save(&report).unwrap();
    drop(cat);
    let cat = QualificationCatalog::open(&data).unwrap();
    let list = cat.list().unwrap();
    let row = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["relative_group_path"] == "bad")
        .unwrap();
    let stored = &row["group_evidence"]["automatic_classification"];
    assert_eq!(stored["probe_rejection"], bad["probe_rejection"]);
    assert_eq!(stored["basis_report_digest"], save["report_digest"]);
    assert_eq!(stored["category"], "unclassified");
}

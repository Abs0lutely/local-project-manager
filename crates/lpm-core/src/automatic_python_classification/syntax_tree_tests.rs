use super::*;
use crate::{shallow_project_preview::observe_shallow_report, QualificationCatalog};
use std::fs;

#[cfg(any(target_os = "linux", windows))]
#[test]
fn multiline_syntax_tree_is_new_positive_and_persists_method_without_source() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    let data = t.path().join("catalog");
    fs::create_dir(&data).unwrap();
    const MULTI: &str = r#"from fastapi import (
    FastAPI,
    Request,
)
app = FastAPI()
@app.get("/")
async def route(
    request: Request,
    values: list[int] | None = None,
) -> dict[str, object]:
    return {"synthetic_source_marker": sum(values or [])}
"#;
    for (name, source) in [
        ("valid", MULTI),
        ("broken", "import os\ndef f(): not python ???\n"),
    ] {
        let p = root.join(name);
        fs::create_dir_all(p.join(".git")).unwrap();
        fs::write(p.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
        fs::write(p.join("requirements.txt"), b"fastapi==0.1\n").unwrap();
        fs::write(p.join("README.md"), b"fixture").unwrap();
        fs::write(p.join("web.py"), source).unwrap();
    }
    let mut report = observe_shallow_report(&root).unwrap();
    assert!(report
        .as_json()
        .get("automatic_project_classification")
        .is_none());
    report.classify_python_projects(&root, None);
    let rows = report.as_json()["automatic_project_classification"]["groups"]
        .as_array()
        .unwrap();
    let valid = rows.iter().find(|d| d["relative_root"] == "valid").unwrap();
    let broken = rows
        .iter()
        .find(|d| d["relative_root"] == "broken")
        .unwrap();
    assert_eq!(
        valid["category"],
        "project",
        "actual diagnostic {:?}",
        valid.get("probe_rejection")
    );
    assert_eq!(
        valid["proof"]["source_entry"]["parser_method"],
        "tree_sitter_python_0_25_0"
    );
    assert_eq!(broken["category"], "unclassified");
    assert_eq!(broken["probe_rejection"]["stage"], "source_shape");
    assert!(!report
        .as_json()
        .to_string()
        .contains("synthetic_source_marker"));
    crate::initialize(&data).unwrap();
    let cat = QualificationCatalog::open(&data).unwrap();
    let saved = cat.save(&report).unwrap();
    drop(cat);
    let cat = QualificationCatalog::open(&data).unwrap();
    let list = cat.list().unwrap();
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["relative_group_path"] == "valid")
        .unwrap();
    let proof = &item["group_evidence"]["automatic_classification"];
    assert_eq!(
        proof["proof"]["source_entry"]["parser_method"],
        "tree_sitter_python_0_25_0"
    );
    assert_eq!(proof["basis_report_digest"], saved["report_digest"]);
    assert!(!list.to_string().contains("synthetic_source_marker"));
}

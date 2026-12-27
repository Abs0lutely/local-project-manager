use super::*;
use crate::{shallow_project_preview::observe_shallow_report, QualificationCatalog};
use std::fs;
fn make_python(root: &Path, relative: &str, git: bool, req: &[u8], source: &[u8]) {
    let p = root.join(relative);
    fs::create_dir_all(&p).unwrap();
    if git {
        fs::create_dir_all(p.join(".git")).unwrap();
        fs::write(p.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
    }
    fs::write(p.join("requirements.txt"), req).unwrap();
    fs::write(p.join("README.md"), b"private evidence").unwrap();
    fs::write(p.join("web.py"), source).unwrap();
}
const DEPS: &[u8] = b"fastapi==0.1\nuvicorn>=0.2";
const SOURCE: &[u8] = b"import fastapi\ndef index():\n    return 1\n";
fn classified(root: &Path) -> crate::shallow_project_preview::TrustedShallowReport {
    let mut report = observe_shallow_report(root).unwrap();
    assert!(
        report
            .as_json()
            .get("automatic_project_classification")
            .is_none(),
        "R4/R6 ordinary preview stays name only"
    );
    report.classify_python_projects(root, None);
    report
}
fn outcome<'a>(report: &'a Value, root: &str) -> &'a Value {
    report["automatic_project_classification"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["relative_root"] == root)
        .unwrap()
}
#[cfg(any(target_os = "linux", windows))]
#[test]
fn actual_source_positive_and_contextual_negatives() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_python(root, "source", true, DEPS, SOURCE);
    make_python(root, "mcp_bridge", false, DEPS, SOURCE);
    make_python(
        root,
        "comment_fake",
        true,
        DEPS,
        b"# import x\n# def f(): pass",
    );
    make_python(
        root,
        "string_fake",
        true,
        DEPS,
        b"\"\"\"from x import y\ndef f(): pass\"\"\"",
    );
    make_python(root, "invalid_req", true, b"pip install fastapi", SOURCE);
    make_python(root, "empty_req", true, b"", SOURCE);
    make_python(root, "resources/component", true, DEPS, SOURCE);
    make_python(root, "distribution/subproject", true, DEPS, SOURCE);
    fs::write(root.join("distribution/launcher.exe"), b"not executed").unwrap();
    make_python(root, "same_exe", true, DEPS, SOURCE);
    fs::write(root.join("same_exe/launcher.exe"), b"not executed").unwrap();
    make_python(root, "outer/nested", true, DEPS, SOURCE);
    fs::write(root.join("outer/package.json"), b"only parent marker").unwrap();
    fs::create_dir_all(root.join("plugins/old")).unwrap();
    fs::write(root.join("plugins/old/package.json"), b"manifest only").unwrap();
    let r = classified(root);
    let v = r.as_json();
    assert_eq!(outcome(v, "source")["category"], "project");
    for h in [
        "mcp_bridge",
        "comment_fake",
        "string_fake",
        "invalid_req",
        "empty_req",
        "resources/component",
        "distribution/subproject",
        "same_exe",
        "outer",
        "plugins/old",
    ] {
        assert_eq!(outcome(v, h)["category"], "unclassified", "fixture {h}");
    }
    assert!(v["automatic_project_classification"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .all(|g| g["relative_root"] != "outer/nested"));
    assert!(
        !v.to_string().contains("private evidence")
            && !v.to_string().contains("return 1")
            && !v.to_string().contains("fastapi==0.1")
    );
}
#[cfg(any(target_os = "linux", windows))]
#[test]
fn changed_size_and_missing_or_invalid_git_withhold_classification() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_python(root, "changed", true, DEPS, SOURCE);
    make_python(root, "fake_head", true, DEPS, SOURCE);
    fs::write(root.join("fake_head/.git/HEAD"), b"gitdir: ../outside").unwrap();
    make_python(root, "worktree", false, DEPS, SOURCE);
    fs::write(root.join("worktree/.git"), b"gitdir: ../outside").unwrap();
    let mut observed = observe_shallow_report(root).unwrap();
    fs::write(root.join("changed/web.py"), b"import x\ndef f(): pass").unwrap();
    observed.classify_python_projects(root, None);
    for h in ["changed", "fake_head", "worktree"] {
        assert_eq!(outcome(observed.as_json(), h)["category"], "unclassified");
    }
}
#[cfg(any(target_os = "linux", windows))]
#[test]
fn classification_history_stable_id_and_ordinary_assets_preserved() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("catalog");
    let root = t.path().join("root");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    make_python(&root, "known", true, DEPS, SOURCE);
    crate::initialize(&data).unwrap();
    let db = data.join("catalog.sqlite3");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch("INSERT INTO assets(id,slug,display_name,kind,primary_purpose,purpose_source,description,tags_json,quick_note,revision,created_at,updated_at) VALUES('manual','manual','Manual','project','purpose','user_confirmed','description','[\"tag\"]','note',7,'before','before');").unwrap();
    let formal = || {
        c.query_row("SELECT json_object('id',id,'kind',kind,'primary_purpose',primary_purpose,'tags',tags_json,'note',quick_note,'revision',revision) FROM assets",[],|r|r.get::<_,String>(0)).unwrap()
    };
    let manual = formal();
    let cat = QualificationCatalog::open(&data).unwrap();
    let first = cat.save(&classified(&root)).unwrap();
    assert_eq!(first["inserted"], 1);
    let list = cat.list().unwrap();
    let row = &list["items"][0];
    let id = row["provisional_id"].clone();
    let first_seen = row["first_seen"].clone();
    assert_eq!(row["category"], "unclassified");
    let proof = row["group_evidence"]["automatic_classification"].clone();
    assert_eq!(proof["category"], "project");
    assert_eq!(proof["basis_report_digest"], first["report_digest"]);
    assert_eq!(proof["policy"], POLICY);
    drop(cat);
    let cat = QualificationCatalog::open(&data).unwrap();
    assert_eq!(cat.list().unwrap(), list);
    let repeat = cat.save(&classified(&root)).unwrap();
    assert_eq!(repeat["inserted"], 0);
    assert_eq!(repeat["revisited"], 1);
    let legacy = observe_shallow_report(&root).unwrap();
    assert!(legacy
        .as_json()
        .get("automatic_project_classification")
        .is_none());
    let old_refresh = cat.save(&legacy).unwrap();
    assert_eq!(old_refresh["inserted"], 0);
    let listed = cat.list().unwrap();
    assert_eq!(
        listed["items"][0]["group_evidence"]["automatic_classification"],
        proof
    );
    // A new verified attempt with changed/unreliable source withholds only
    // the automatic category. All previous raw reports remain retrievable.
    fs::write(
        root.join("known/web.py"),
        b"# source no longer structurally verified",
    )
    .unwrap();
    let new = cat.save(&classified(&root)).unwrap();
    assert_eq!(new["inserted"], 0);
    let listed = cat.list().unwrap();
    let row = &listed["items"][0];
    assert_eq!(row["provisional_id"], id);
    assert_eq!(row["first_seen"], first_seen);
    assert_eq!(
        row["group_evidence"]["automatic_classification"]["category"],
        "unclassified"
    );
    assert_eq!(
        row["group_evidence"]["automatic_classification"]["basis_report_digest"],
        new["report_digest"]
    );
    let original = crate::invoke(
        &data,
        "discovery.provisional_report",
        json!({"report_digest":first["report_digest"]}),
    )
    .unwrap();
    assert_eq!(
        original["report"]["automatic_project_classification"]["groups"][0]["category"],
        "project"
    );
    assert_eq!(formal(), manual);
}

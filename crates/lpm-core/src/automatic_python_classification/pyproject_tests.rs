use super::*;
use crate::shallow_project_preview::observe_shallow_report;
use std::fs;

const PROJECT: &str = r#"
[build-system]
requires = ["setuptools==80.9.0"]
build-backend = "setuptools.build_meta"
[project]
name = "fixture-tools"
version = "0.4.0rc1"
readme = "README.md"
requires-python = ">=3.10"
dependencies = []
[project.scripts]
test = "private_module.cli:main"
[project.gui-scripts]
desktop = "private_module.gui:main"
[tool.setuptools.packages.find]
include = ["private_module*"]
"#;

fn fixture(root: &Path, path: &str, manifest: &str) {
    let dir = root.join(path);
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::create_dir(dir.join("docs")).unwrap();
    fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(dir.join("README.md"), "private readme").unwrap();
    fs::write(dir.join("pyproject.toml"), manifest).unwrap();
}

#[test]
fn only_direct_project_metadata_in_an_independent_root() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    for (path, text) in [
        ("work/repo", PROJECT),
        ("tools", "[tool.ruff]\nline-length=80"),
        ("backend", "[build-system]\nrequires=['setuptools']"),
        ("invalid", "[project]\nname='fake'\nversion='1'\n[bad"),
        ("empty", ""),
        ("cache/pkg", PROJECT),
        ("site-packages/pkg", PROJECT),
        ("venv/pkg", PROJECT),
        ("custom-env", PROJECT),
        ("resources/pkg", PROJECT),
        ("embedded/pkg", PROJECT),
        ("outer/inner", PROJECT),
        ("changed", PROJECT),
    ] {
        fixture(root, path, text);
    }
    fs::write(root.join("outer/package.json"), "{}").unwrap();
    fs::write(root.join("custom-env/pyvenv.cfg"), "home=fixture").unwrap();
    fs::create_dir(root.join("single")).unwrap();
    fs::write(root.join("single/pyproject.toml"), PROJECT).unwrap();
    let mut report = observe_shallow_report(root).unwrap().into_json();
    assert!(report.get("automatic_project_classification").is_none());
    report["bundle_collections"] =
        json!({"items":[{"relative_root":"embedded","category":"bundle"}]});
    fs::write(root.join("changed/pyproject.toml"), format!("{PROJECT}\n")).unwrap();
    let output = classify(root, &report, None);
    let positive: Vec<_> = output["groups"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["category"] == "project")
        .collect();
    assert_eq!(positive.len(), 1, "{output}");
    assert_eq!(positive[0]["relative_root"], "work/repo");
    assert_eq!(
        positive[0]["proof"]["manifest"]["package_name"],
        "fixture-tools"
    );
    assert!(positive[0]["proof"].get("source_entry").is_none());
    assert!(!output.to_string().contains("private"));
}

#[cfg(target_os = "linux")]
#[test]
fn rescan_preserves_identity_and_manual_history_across_same_named_roots() {
    use std::os::fd::AsRawFd;
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("scan");
    let db = t.path().join("db");
    fs::create_dir(&db).unwrap();
    crate::initialize(&db).unwrap();
    fixture(&root, "a/Same", "[tool.ruff]");
    fixture(&root, "b/Same", PROJECT);
    let id = pandian_scanner::observe_item_identity(&root).unwrap();
    let file = fs::File::open(&root).unwrap();
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd())).unwrap();
    let mount = info
        .lines()
        .find_map(|l| l.strip_prefix("mnt_id:"))
        .unwrap()
        .trim();
    let instance = format!("mount-{mount}");
    let cat = crate::QualificationCatalog::open(&db).unwrap();
    let save = || {
        let mut report = crate::shallow_project_preview::observe_expected_root_with_archives(
            &root,
            &id,
            &instance,
            &mut |_, _| {},
        )
        .unwrap();
        report
            .classify_python_stoppable(&root, Some(&instance), None)
            .unwrap();
        cat.save(&report).unwrap()
    };
    save();
    let row = |view: &Value, path: &str| {
        let mut rows = view["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["relative_group_path"] == path);
        let item = rows.next().unwrap().clone();
        assert!(rows.next().is_none());
        item
    };
    let before = cat.list_normal_roles().unwrap();
    let a = row(&before, "a/Same");
    let b = row(&before, "b/Same");
    let key = a["provisional_id"].as_str().unwrap();
    assert_ne!(key, b["provisional_id"]);
    assert_eq!(
        a["group_evidence"]["automatic_classification"]["category"],
        "unclassified"
    );
    let edited = cat
        .change_candidate_category(key, "resource", before["global_revision"].as_i64().unwrap())
        .unwrap();
    cat.set_candidate_ignored(key, true, edited["global_revision"].as_i64().unwrap())
        .unwrap();
    fs::write(root.join("a/Same/pyproject.toml"), PROJECT).unwrap();
    assert_eq!(save()["inserted"], 0);
    let after = crate::QualificationCatalog::open(&db)
        .unwrap()
        .list_normal_roles()
        .unwrap();
    println!("synthetic_catalog={after}");
    let updated = row(&after, "a/Same");
    assert_eq!(updated["provisional_id"], key);
    assert_eq!(
        updated["group_evidence"]["automatic_classification"]["category"],
        "project"
    );
    assert_eq!(updated["manual_category"], "resource");
    assert_eq!(updated["manual_ignored"], true);
    let other = row(&after, "b/Same");
    assert_eq!(other["provisional_id"], b["provisional_id"]);
    assert!(other.get("manual_category").is_none() && other.get("manual_ignored").is_none());
}

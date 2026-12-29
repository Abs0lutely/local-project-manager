use crate::{shallow_project_preview::observe_expected_root_with_archives, QualificationCatalog};
use serde_json::Value;
use std::{fs, os::fd::AsRawFd, path::Path};

fn scan(root: &Path) -> crate::shallow_project_preview::TrustedShallowReport {
    let id = pandian_scanner::observe_item_identity(root).unwrap();
    let h = fs::File::open(root).unwrap();
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", h.as_raw_fd())).unwrap();
    let mount = info
        .lines()
        .find_map(|l| l.strip_prefix("mnt_id:"))
        .unwrap()
        .trim();
    observe_expected_root_with_archives(root, &id, &format!("mount-{mount}"), &mut |_, _| {})
        .unwrap()
}

// Header-shaped inert fixtures, never executed.
fn header() -> Vec<u8> {
    let mut bytes = vec![0; 512];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 64;
    bytes[64..68].copy_from_slice(b"PE\0\0");
    for (i, n) in [
        (68, 0x8664u16),
        (70, 1),
        (84, 112),
        (86, 2),
        (88, 0x20b),
        (156, 3),
    ] {
        bytes[i..i + 2].copy_from_slice(&n.to_le_bytes());
    }
    bytes
}
fn distribution(p: &Path) {
    for sub in ["Scripts", "condabin", "conda-meta", "pkgs", "Lib", "DLLs"] {
        fs::create_dir_all(p.join(sub)).unwrap();
    }
    for name in [
        "_conda.exe",
        "Scripts/conda.exe",
        "python.exe",
        "Uninstall-Test.exe",
    ] {
        fs::write(p.join(name), header()).unwrap();
    }
    for name in ["condabin/conda.bat", "conda-meta/history"] {
        fs::write(p.join(name), "PRIVATE_NOT_READ").unwrap();
    }
}
fn one<'a>(list: &'a Value, name: &str) -> &'a Value {
    let mut matching = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["relative_group_path"] == name);
    let row = matching.next().unwrap();
    assert!(matching.next().is_none());
    row
}
#[test]
fn pending_becomes_one_tool_with_same_id_manual_history_and_no_launcher() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("drive");
    let db = t.path().join("db");
    let p = root.join("Renamed");
    fs::create_dir(&db).unwrap();
    crate::initialize(&db).unwrap();
    distribution(&p);
    fs::write(p.join("start.cmd"), "unknown").unwrap();
    fs::create_dir_all(p.join("envs/example")).unwrap();
    fs::write(p.join("envs/example/python.exe"), header()).unwrap();
    fs::write(p.join("_conda.exe"), "not a PE").unwrap();
    let cat = QualificationCatalog::open(&db).unwrap();
    cat.save(&scan(&root)).unwrap();
    let before = cat.list_normal_roles().unwrap();
    let prior = one(&before, "Renamed");
    assert_eq!(
        prior["bundle_evidence"]["proof"]["reason"],
        "ai_bundle_static_binding_unconfirmed"
    );
    let id = prior["provisional_id"].as_str().unwrap();
    let edited = cat
        .change_candidate_category(id, "resource", before["global_revision"].as_i64().unwrap())
        .unwrap();
    cat.set_candidate_ignored(id, true, edited["global_revision"].as_i64().unwrap())
        .unwrap();
    fs::write(p.join("_conda.exe"), header()).unwrap();
    let observed = scan(&root);
    assert!(!observed.as_json().to_string().contains("PRIVATE_NOT_READ"));
    assert_eq!(cat.save(&observed).unwrap()["inserted"], 0);
    let after = QualificationCatalog::open(&db)
        .unwrap()
        .list_normal_roles()
        .unwrap();
    let current = one(&after, "Renamed");
    assert_eq!(after["items"].as_array().unwrap().len(), 1);
    assert_eq!(current["category"], "independent");
    assert_eq!(current["provisional_id"], id);
    assert_eq!(current["manual_category"], "resource");
    assert_eq!(current["manual_ignored"], true);
    assert!(current.get("launch_choices").is_none());
    println!("conda_catalog={after}");
}
#[test]
fn bare_distribution_and_owner_boundaries() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    for name in [
        "Tools",
        "envs/test",
        "pkgs/test",
        "cache",
        "venv",
        "site-packages",
        "Project/Runtime",
        "Project",
        "Virtual",
        "AI",
        "Fake",
    ] {
        distribution(&root.join(name));
    }
    fs::write(root.join("Project/pyproject.toml"), "[project]").unwrap();
    fs::write(root.join("Virtual/pyvenv.cfg"), "configuration").unwrap();
    fs::write(root.join("Fake/Scripts/conda.exe"), "not a PE").unwrap();
    fs::create_dir(root.join("Interpreter")).unwrap();
    fs::write(root.join("Interpreter/python.exe"), header()).unwrap();
    fs::create_dir(root.join("miniconda3")).unwrap();
    let ai = root.join("AI");
    fs::create_dir(ai.join("runtime")).unwrap();
    fs::create_dir(ai.join("models")).unwrap();
    fs::write(ai.join("runtime/python.exe"), header()).unwrap();
    fs::write(
        ai.join("start.bat"),
        r"runtime\python.exe webui.py --model-dir models",
    )
    .unwrap();
    fs::write(ai.join("webui.py"), "source").unwrap();
    fs::write(ai.join("models/weights.pth"), "model").unwrap();
    let report = scan(root);
    let items = report.as_json()["bundle_collections"]["items"]
        .as_array()
        .unwrap();
    let tools: Vec<_> = items
        .iter()
        .filter(|i| i["proof"]["status"] == "independent")
        .collect();
    assert_eq!(tools.len(), 1, "{items:?}");
    assert_eq!(tools[0]["relative_root"], "Tools");
    assert!(items
        .iter()
        .any(|i| i["relative_root"] == "AI"
            && i["proof"]["reason"] == "ai_python_bundle_structure_v1"));
}

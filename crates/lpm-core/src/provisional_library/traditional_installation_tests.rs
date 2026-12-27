use super::*;
use crate::{
    automatic_installed_classification::pin,
    shallow_project_preview::observe_expected_root_with_installations,
};
use lpm_os_win::{InstallationObservation, InstallationSnapshot, ProductRegistration};
use pandian_m1_scopes::{Directory, Identity};
use std::{fs, os::fd::AsRawFd};

fn registration(digest: char) -> InstallationObservation {
    InstallationObservation {
        location: r"C:\Example".into(),
        product: Some(ProductRegistration {
            key_digest: digest.to_string().repeat(64),
            display_name: "Synthetic Registry Example".into(),
            publisher: "Synthetic publisher".into(),
            version: "1.2".into(),
        }),
    }
}

fn listed_item<'a>(list: &'a Value, name: &str) -> &'a Value {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["relative_group_path"] == name)
        .unwrap()
}

#[test]
fn r22_traditional_evidence_roundtrips_real_shallow_walk_and_sqlite() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("catalog");
    let root = temp.path().join("synthetic");
    fs::create_dir(&data).unwrap();
    for (relative, contents) in [
        ("Example/application.exe", "inert"),
        ("Portable/Example/application.exe", "inert"),
        ("PythonProject/.git/HEAD", "ref: refs/heads/main\n"),
        (
            "PythonProject/requirements.txt",
            "fastapi==0.1\nuvicorn>=0.2\n",
        ),
        ("PythonProject/README.md", "Synthetic Python project\n"),
        (
            "PythonProject/web.py",
            "import fastapi\ndef index():\n    return 1\n",
        ),
    ] {
        let file = root.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    crate::initialize(&data).unwrap();
    let db = connection(&data, true).unwrap();
    db.execute(
        "INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at)
        VALUES('preserved','preserved','Manual name','app','Manual note','now','now')",
        [],
    )
    .unwrap();
    drop(db);

    let root_id = pandian_scanner::observe_item_identity(&root).unwrap();
    let scope = Directory {
        path: "C:\\".into(),
        identity: Identity {
            volume_id: root_id["volume_id"].as_str().unwrap().into(),
            file_id: root_id["file_id"].as_str().unwrap().into(),
            volume_instance: Some("11111111-2222-3333-4444-555555555555".into()),
        },
    };
    let directory = Directory {
        path: r"C:\Example".into(),
        identity: Identity {
            file_id: pandian_scanner::observe_item_identity(&root.join("Example")).unwrap()
                ["file_id"]
                .as_str()
                .unwrap()
                .into(),
            ..scope.identity.clone()
        },
    };
    let handle = fs::File::open(&root).unwrap();
    let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{}", handle.as_raw_fd())).unwrap();
    let instance = format!(
        "mount-{}",
        fdinfo
            .lines()
            .find_map(|line| line.strip_prefix("mnt_id:"))
            .unwrap()
            .trim()
    );
    let lease =
        |path: &str| (path == directory.path).then(|| vec![scope.clone(), directory.clone()]);
    let make_report = |snapshot: &InstallationSnapshot, legacy: bool| {
        let pinned = pin(snapshot, &scope, |path| {
            lease(path).map(|chain| (chain, ()))
        });
        let mut witness = BTreeMap::new();
        let mut report = observe_expected_root_with_installations(
            &root,
            &root_id,
            &instance,
            &mut |path, identity| {
                if pinned.wants(path) {
                    witness.insert(path.to_owned(), identity.clone());
                }
            },
        )
        .unwrap();
        report.classify_python_projects(&root, None);
        let mut evidence = pinned.classify(report.as_json(), &witness, lease);
        if legacy {
            // Historical R21 did not include the optional typed source list.
            evidence["groups"][0]["proof"]
                .as_object_mut()
                .unwrap()
                .remove("registration_sources");
        }
        report.attach_installed_classification(evidence);
        report
    };

    let old = InstallationSnapshot {
        complete: true,
        observations: vec![registration('a')],
        ..Default::default()
    };
    let old_report = make_report(&old, true);
    let legacy_saved = QualificationCatalog::open(&data)
        .unwrap()
        .save(&old_report)
        .unwrap();
    let list = || QualificationCatalog::open(&data).unwrap().list().unwrap();
    let old_list = list();
    let old_row = listed_item(&old_list, "Example");
    let legacy_proof = &old_row["group_evidence"]["automatic_installed_classification"]["proof"];
    assert_eq!(
        legacy_proof["registration_digests"],
        json!(["a".repeat(64)])
    );
    assert!(legacy_proof.get("registration_sources").is_none());
    println!("R22_LEGACY_LIST={old_list}");

    let current = InstallationSnapshot {
        complete: true,
        traditional_digests: BTreeSet::from(["b".repeat(64)]),
        observations: vec![registration('b')],
        ..Default::default()
    };
    let observed = make_report(&current, false);
    let first = QualificationCatalog::open(&data)
        .unwrap()
        .save(&observed)
        .unwrap();
    assert_eq!(first["inserted"], 0);
    assert_eq!(first["revisited"], 3);
    let new_list = list();
    let new_row = listed_item(&new_list, "Example");
    let installation = &new_row["group_evidence"]["automatic_installed_classification"];
    let sources = installation["proof"]["registration_sources"]
        .as_array()
        .unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["kind"], "traditional_uninstall_registration");
    assert_eq!(installation["basis_report_digest"], first["report_digest"]);
    assert_eq!(old_row["first_seen"], new_row["first_seen"]);
    assert_eq!(old_row["provisional_id"], new_row["provisional_id"]);
    assert_eq!(
        listed_item(&new_list, "Portable/Example")["group_evidence"]
            ["automatic_installed_classification"]["category"],
        "unclassified"
    );
    assert_eq!(
        listed_item(&new_list, "PythonProject")["group_evidence"]["automatic_classification"]
            ["category"],
        "project"
    );
    assert_eq!(new_list["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        QualificationCatalog::open(&data)
            .unwrap()
            .save(&observed)
            .unwrap()["report_digest"],
        first["report_digest"]
    );
    let old_read = read_report(
        &data,
        &json!({"report_digest":legacy_saved["report_digest"]}),
    )
    .unwrap();
    assert_eq!(old_read["report"], *old_report.as_json());
    println!("R22_FIRST_LIST={new_list}");
    println!(
        "R22_RECEIPT={}",
        json!({
            "saved":first,"gaps":0,"automatic_project_groups":1,"automatic_installed_groups":1,
            "installation_coverage":{"registry_partial":false,"position_limited":false},
        })
    );
    let original = connection(&data, false).unwrap();
    let formal: (i64, i64, i64, String) = original.query_row("SELECT
        (SELECT count(*) FROM assets),(SELECT count(*) FROM deployments),(SELECT count(*) FROM entrypoints),
        (SELECT quick_note FROM assets WHERE id='preserved')", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        }).unwrap();
    assert_eq!(formal, (1, 0, 0, "Manual note".into()));
}

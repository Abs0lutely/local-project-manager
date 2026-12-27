use super::*;
use crate::automatic_installed_classification::pin;
use lpm_os_win::{InstallationObservation, InstallationSnapshot, ProductRegistration};
use pandian_m1_scopes::{Directory, Identity};
use std::{fs::File, os::fd::AsRawFd};

#[test]
fn real_r4_installation_evidence_survives_close_repeat_legacy_and_downgrade() {
    let temp = tempfile::tempdir().unwrap();
    let catalog = temp.path().join("catalog");
    let root = temp.path().join("synthetic");
    std::fs::create_dir(&catalog).unwrap();
    for relative in [
        "Example/application.exe",
        "Example/helper.exe",
        "SameName/application.exe",
    ] {
        let file = root.join(relative);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"inert").unwrap();
    }
    let python = root.join("PythonProject");
    std::fs::create_dir_all(python.join(".git")).unwrap();
    for (path, content) in [
        (
            ".git/HEAD",
            "ref: refs/heads/main
",
        ),
        (
            "requirements.txt",
            "fastapi==0.1
uvicorn>=0.2
",
        ),
        (
            "README.md",
            "Synthetic Python project
",
        ),
        (
            "web.py",
            "import fastapi
def index():
    return 1
",
        ),
    ] {
        std::fs::write(python.join(path), content).unwrap();
    }
    crate::initialize(&catalog).unwrap();
    let db = connection(&catalog, true).unwrap();
    db.execute(
        "INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at)
         VALUES('fixture','fixture','Manual name','app','Keep me','now','now')",
        [],
    )
    .unwrap();
    drop(db);

    let identity = pandian_scanner::observe_item_identity(&root).unwrap();
    let scope = |instance: &str| Directory {
        path: "C:\\".into(),
        identity: Identity {
            volume_id: identity["volume_id"].as_str().unwrap().into(),
            file_id: identity["file_id"].as_str().unwrap().into(),
            volume_instance: Some(instance.into()),
        },
    };
    let scope = scope("11111111-2222-3333-4444-555555555555");
    let pin_location = Directory {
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
    let snap = InstallationSnapshot {
        complete: true,
        field_errors: 1,
        observations: vec![InstallationObservation {
            location: pin_location.path.clone(),
            product: Some(ProductRegistration {
                key_digest: "a".repeat(64),
                display_name: "Synthetic Registry Example".into(),
                publisher: "Synthetic publisher".into(),
                version: "1.2".into(),
            }),
        }],
        ..Default::default()
    };
    let lease =
        |path: &str| (path == pin_location.path).then(|| vec![scope.clone(), pin_location.clone()]);
    let pinned = pin(&snap, &scope, |a| lease(a).map(|v| (v, ())));
    let root_handle = File::open(&root).unwrap();
    let fdinfo =
        std::fs::read_to_string(format!("/proc/self/fdinfo/{}", root_handle.as_raw_fd())).unwrap();
    let mount = fdinfo
        .lines()
        .find_map(|line| line.strip_prefix("mnt_id:").map(str::trim))
        .unwrap();
    let mut witness = BTreeMap::new();
    let mut report = crate::shallow_project_preview::observe_expected_root_with_installations(
        &root,
        &identity,
        &format!("mount-{mount}"),
        &mut |rel, id| {
            if pinned.wants(rel) {
                witness.insert(rel.to_owned(), id.clone());
            }
        },
    )
    .unwrap();
    report.classify_python_projects(&root, None);
    let classified = pinned.classify(report.as_json(), &witness, lease);
    assert_eq!(classified["groups"][0]["category"], "installed");
    assert_eq!(classified["registry_fields_complete"], false);
    report.attach_installed_classification(classified.clone());
    let guard = QualificationCatalog::open(&catalog).unwrap();
    let first = guard.save(&report).unwrap();
    drop(guard);
    let read = || {
        QualificationCatalog::open(&catalog)
            .unwrap()
            .list()
            .unwrap()
    };
    let entry = |value: &Value| {
        value["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["relative_group_path"] == "Example")
            .unwrap()
            .clone()
    };
    let first_row = entry(&read());
    let id = first_row["provisional_id"].clone();
    let proof = first_row["group_evidence"]["automatic_installed_classification"].clone();
    assert_eq!(proof["basis_report_digest"], first["report_digest"]);
    assert_eq!(proof["proof"]["display_name"], "Synthetic Registry Example");
    assert_eq!(first_row["category"], "unclassified");
    assert_eq!(read()["items"].as_array().unwrap().len(), 3);
    let classified_groups = |key: &str, category: &str| {
        report.as_json()[key]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|group| group["category"] == category)
            .count()
    };
    let projects = classified_groups("automatic_project_classification", "project");
    let installed = classified_groups("automatic_installed_classification", "installed");
    assert_eq!((projects, installed), (1, 1));
    println!("R21_FIRST_LIST={}", read());
    println!(
        "R21_RECEIPT={}",
        json!({
            "saved":first, "gaps":report.as_json()["inventory"]["gaps"],
            "automatic_project_groups":projects,"automatic_installed_groups":installed,
            "installation_coverage":{"registry_partial":true,"position_limited":false},
        })
    );
    let repeated = QualificationCatalog::open(&catalog)
        .unwrap()
        .save(&report)
        .unwrap();
    assert_eq!(repeated["inserted"], 0);
    assert_eq!(repeated["report_digest"], first["report_digest"]);
    assert_eq!(entry(&read())["first_seen"], first_row["first_seen"]);

    let mut cloned_volume = classified.clone();
    cloned_volume["root_volume_instance"] = json!("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
    cloned_volume["groups"][0]["proof"]["directory_identity"]["volume_instance"] =
        cloned_volume["root_volume_instance"].clone();
    let mut collision = observe_shallow_report(&root).unwrap();
    collision.attach_installed_classification(cloned_volume);
    assert!(
        matches!(QualificationCatalog::open(&catalog).unwrap().save(&collision), Err(error) if error.code=="ERR_STALE_REVISION")
    );
    assert_eq!(
        entry(&read())["group_evidence"]["automatic_installed_classification"],
        proof
    );
    let legacy = observe_shallow_report(&root).unwrap();
    QualificationCatalog::open(&catalog)
        .unwrap()
        .save(&legacy)
        .unwrap();
    let historical = entry(&read());
    assert_eq!(
        historical["group_evidence"]["automatic_installed_classification"],
        proof
    );
    assert_ne!(
        historical["last_report_digest"],
        proof["basis_report_digest"]
    );
    assert_eq!(entry(&read())["provisional_id"], id);

    let previous_directory = temp.path().join("original-directory");
    std::fs::rename(root.join("Example"), previous_directory).unwrap();
    std::fs::create_dir(root.join("Example")).unwrap();
    std::fs::write(root.join("Example/application.exe"), b"inert replacement").unwrap();
    let replacement = Directory {
        path: pin_location.path.clone(),
        identity: Identity {
            file_id: pandian_scanner::observe_item_identity(&root.join("Example")).unwrap()
                ["file_id"]
                .as_str()
                .unwrap()
                .into(),
            ..scope.identity.clone()
        },
    };
    assert_ne!(replacement.identity.file_id, pin_location.identity.file_id);
    let mut invalidated = observe_shallow_report(&root).unwrap();
    let denied = pinned.classify(invalidated.as_json(), &witness, |path| {
        (path == replacement.path).then(|| vec![scope.clone(), replacement.clone()])
    });
    assert_eq!(denied["groups"][0]["reason"], "position_identity_changed");
    invalidated.attach_installed_classification(denied);
    QualificationCatalog::open(&catalog)
        .unwrap()
        .save(&invalidated)
        .unwrap();
    assert_eq!(
        entry(&read())["group_evidence"]["automatic_installed_classification"]["category"],
        "unclassified"
    );
    let saved_old =
        read_report(&catalog, &json!({"report_digest":first["report_digest"]})).unwrap();
    assert_eq!(
        saved_old["report"]["automatic_installed_classification"],
        classified
    );
    let db = connection(&catalog, false).unwrap();
    let legacy_state: (i64,i64,i64,String) = db.query_row("SELECT
        (SELECT count(*) FROM assets),(SELECT count(*) FROM deployments),(SELECT count(*) FROM entrypoints),
        (SELECT quick_note FROM assets WHERE id='fixture')",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
    assert_eq!(legacy_state, (1, 0, 0, "Keep me".into()));
}

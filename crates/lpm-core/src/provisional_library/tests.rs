use super::*;
use crate::{initialize, invoke, preview_shallow_projects, DB, DDL};
use std::fs;

fn create(root: &Path, name: &str) {
    let p = root.join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b"metadata only -- never run").unwrap();
}
fn import(data: &Path, root: &Path) -> Value {
    invoke(data, "discovery.import_shallow", json!({"root":root})).unwrap()
}
fn read(data: &Path) -> Value {
    invoke(data, "discovery.provisional_list", json!({})).unwrap()
}
fn report(data: &Path, hash: &Value) -> Value {
    invoke(
        data,
        "discovery.provisional_report",
        json!({"report_digest":hash}),
    )
    .unwrap()["report"]
        .clone()
}
fn seed_manual(c: &Connection) {
    c.execute_batch(
        "INSERT INTO assets(id,slug,display_name,kind,primary_purpose,purpose_source,description,tags_json,quick_note,archive_status,revision,created_at,updated_at)
         VALUES ('manual','manual','Manual name','project','manual purpose','user_confirmed','manual description','[\"user tag\"]','manual note','archived',7,'t','t');
         INSERT INTO deployments(id,asset_id,label,root_path,delivery_form,version,revision,created_at,updated_at)
         VALUES ('deployment','manual','Manual deployment','manual-local','dev_repo','manual-version',5,'t','t');
         INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,created_by,created_at,updated_at)
         VALUES ('entry','deployment','Manual entry','primary','script','manual-script.py','user','t','t');"
    ).unwrap();
}
fn manual_state(c: &Connection) -> (String, String, String) {
    let a = c.query_row("SELECT json_array(display_name,kind,primary_purpose,purpose_source,description,tags_json,quick_note,archive_status,revision,created_at,updated_at) FROM assets WHERE id='manual'",[],|r|r.get(0)).unwrap();
    let d = c.query_row("SELECT json_array(asset_id,label,root_path,delivery_form,version,revision,created_at,updated_at) FROM deployments WHERE id='deployment'",[],|r|r.get(0)).unwrap();
    let e = c.query_row("SELECT json_array(deployment_id,name,role,kind,created_by,created_at,updated_at) FROM entrypoints WHERE id='entry'",[],|r|r.get(0)).unwrap();
    (a, d, e)
}
fn count(c: &Connection, name: &str) -> i64 {
    c.query_row(&format!("SELECT count(*) FROM {name}"), [], |r| r.get(0))
        .unwrap()
}
fn revision(c: &Connection) -> i64 {
    c.query_row("SELECT global_revision FROM catalog_meta", [], |r| r.get(0))
        .unwrap()
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn real_report_members_history_identity_and_formal_data() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("catalog");
    let root = temp.path().join("source");
    let different = temp.path().join("different");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&different).unwrap();
    initialize(&data).unwrap();
    {
        let c = connection(&data, true).unwrap();
        seed_manual(&c);
    }
    let before = manual_state(&connection(&data, false).unwrap());
    for name in [
        "app/package.json",
        "app/sub/Cargo.toml",
        "tools/Foo.exe",
        "tools/helper.exe",
        "tools/child/Bar.exe",
        "scripts/start.cmd",
        "a/b/c/d/file.exe",
    ] {
        create(&root, name);
    }
    let original = preview_shallow_projects(&root).unwrap();
    let first = import(&data, &root);
    assert_eq!(first["category"], "unclassified");
    assert_eq!(first["formal_assets_registered"], 0);
    assert_eq!(first["inserted"], 2);
    assert_eq!(first["revisited"], 0);
    assert_eq!(report(&data, &first["report_digest"]), original);
    let a = read(&data);
    let rows = a["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|v| v["category"] == "unclassified"
        && v["group_evidence"]["observed_members"]
            .as_array()
            .unwrap()
            .len()
            == 2));
    assert_eq!(a["reports"].as_array().unwrap().len(), 1);
    assert!(a["reports"][0]["software_deferred"].as_u64().unwrap() > 0);
    assert!(!original["coverage"].as_array().unwrap().is_empty());
    let again = import(&data, &root);
    assert_eq!(again["report_digest"], first["report_digest"]);
    assert_eq!(again["inserted"], 0);
    assert_eq!(again["revisited"], 2);
    let b = read(&data);
    for (x, y) in rows.iter().zip(b["items"].as_array().unwrap()) {
        assert_eq!(x["provisional_id"], y["provisional_id"]);
        assert_eq!(x["first_seen"], y["first_seen"]);
        assert!(y["last_seen_revision"].as_i64() > x["last_seen_revision"].as_i64());
    }
    create(&root, "tools/Another.exe");
    let changed = import(&data, &root);
    assert_eq!(changed["inserted"], 0);
    assert_eq!(changed["revisited"], 2);
    assert_ne!(changed["report_digest"], first["report_digest"]);
    assert_eq!(report(&data, &first["report_digest"]), original);
    let moved = temp.path().join("moved");
    fs::rename(&root, &moved).unwrap();
    let alias = import(&data, &moved);
    assert_eq!(alias["root_identity"], first["root_identity"]);
    assert_eq!(alias["inserted"], 0);
    create(&different, "tools/Foo.exe");
    let other = import(&data, &different);
    assert_ne!(other["root_identity"], first["root_identity"]);
    assert_eq!(other["inserted"], 1);
    let c = connection(&data, false).unwrap();
    assert_eq!(manual_state(&c), before);
    assert_eq!(count(&c, "assets"), 1);
    assert_eq!(count(&c, "deployments"), 1);
    assert_eq!(count(&c, "entrypoints"), 1);
    assert_eq!(count(&c, "discovery_candidates"), 0);
    assert_eq!(count(&c, "provisional_shallow_candidates"), 3);
    assert_eq!(count(&c, "provisional_shallow_reports"), 4);
    assert_eq!(
        c.pragma_query_value(None, "quick_check", |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(!c
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn partial_empty_and_same_path_different_family_retain_observations() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("catalog");
    let root = temp.path().join("root");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    initialize(&data).unwrap();
    create(&root, "same/package.json");
    let first = import(&data, &root);
    assert_eq!(first["inserted"], 1);
    let original_id = read(&data)["items"][0]["provisional_id"].clone();
    fs::remove_file(root.join("same/package.json")).unwrap();
    create(&root, "same/Runner.exe");
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStringExt;
        let invalid = std::ffi::OsString::from_vec(vec![b'x', 0xff]);
        fs::write(root.join(&invalid), b"gap").unwrap();
        let partial = import(&data, &root);
        assert_eq!(partial["scope_complete"], false);
        assert_eq!(partial["inserted"], 1);
        assert!(!report(&data, &partial["report_digest"])["coverage"]
            .as_array()
            .unwrap()
            .is_empty());
        fs::remove_file(root.join(invalid)).unwrap();
    }
    #[cfg(windows)]
    assert_eq!(import(&data, &root)["inserted"], 1);
    let items = read(&data);
    assert_eq!(items["items"].as_array().unwrap().len(), 2);
    assert!(items["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["provisional_id"] == original_id && v["source_family"] == "project_names"));
    assert!(items["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["source_family"] == "software_names" && v["category"] == "unclassified"));
    fs::remove_file(root.join("same/Runner.exe")).unwrap();
    let empty = import(&data, &root);
    assert_eq!(empty["candidates_observed"], 0);
    assert_eq!(empty["inserted"], 0);
    // No disappearance is interpreted as missing/removed/verified.
    assert_eq!(read(&data)["items"], items["items"]);
    assert!(
        report(&data, &empty["report_digest"])["projects"]["candidates"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn error_rolls_back_report_candidates_and_revision() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let root = temp.path().join("root");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    initialize(&data).unwrap();
    create(&root, "one/package.json");
    create(&root, "two/Run.exe");
    let before = {
        let c = connection(&data, true).unwrap();
        seed_manual(&c);
        // Fault after the first project insert, not before the transaction.
        c.execute_batch("CREATE TRIGGER reject_software_provisional BEFORE INSERT ON provisional_shallow_candidates WHEN NEW.source_family='software_names' BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        (revision(&c), manual_state(&c))
    };
    assert!(invoke(&data, "discovery.import_shallow", json!({"root":root})).is_err());
    let c = connection(&data, false).unwrap();
    assert_eq!(count(&c, "provisional_shallow_reports"), 0);
    assert_eq!(count(&c, "provisional_shallow_candidates"), 0);
    assert_eq!((revision(&c), manual_state(&c)), before);
}

#[test]
fn actual_v9_upgrade_keeps_formal_data_and_old_reads() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let c = Connection::open(data.join(DB)).unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    for sql in [
        DDL,
        migration::DDL2,
        migration::DDL3,
        migration::DDL4,
        migration::DDL5,
        migration::DDL6,
        migration::DDL7,
        migration::DDL8,
        migration::DDL9,
    ] {
        c.execute_batch(sql).unwrap();
    }
    seed_manual(&c);
    let before = manual_state(&c);
    assert_eq!(migration::version(&c).unwrap(), 9);
    drop(c);
    assert_eq!(
        invoke(data, "system.health", json!({})).unwrap()["schema_version"],
        9
    );
    assert!(!data.join("backups").exists());
    assert_eq!(
        invoke(data, "discovery.provisional_list", json!({}))
            .unwrap_err()
            .code,
        "ERR_DB_INCOMPATIBLE"
    );
    assert_eq!(
        invoke(data, "discovery.import_shallow", json!({"root":data}))
            .unwrap_err()
            .code,
        "ERR_DB_INCOMPATIBLE"
    );
    assert!(!data.join("backups").exists());
    let upgraded = invoke(data, "catalog.upgrade", json!({"confirm":true})).unwrap();
    assert_eq!(upgraded["schema_version"], 10);
    let saved =
        Connection::open(data.join(upgraded["backup"]["backup_relative_path"].as_str().unwrap()))
            .unwrap();
    assert_eq!(migration::version(&saved).unwrap(), 9);
    assert_eq!(manual_state(&saved), before);
    assert_eq!(revision(&saved), 1);
    let live = connection(data, false).unwrap();
    assert_eq!(migration::version(&live).unwrap(), 10);
    assert_eq!(manual_state(&live), before);
    assert_eq!(revision(&live), 2);
    assert!(read(data)["items"].as_array().unwrap().is_empty());
    // Existing library query must open v10 without treating it as unsupported.
    assert!(invoke(data, "assets.search", json!({})).is_ok());
    assert_eq!(
        invoke(data, "catalog.upgrade", json!({"confirm":true})).unwrap()["migrated"],
        false
    );
}

#[test]
fn no_catalog_creation_or_forged_payload() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("catalog");
    fs::create_dir(&data).unwrap();
    assert_eq!(
        invoke(&data, "discovery.provisional_list", json!({}))
            .unwrap_err()
            .code,
        "ERR_NOT_FOUND"
    );
    assert_eq!(
        invoke(
            &data,
            "discovery.import_shallow",
            json!({"root":temp.path(),"report":{}})
        )
        .unwrap_err()
        .code,
        "ERR_VALIDATION"
    );
    assert_eq!(
        invoke(
            &data,
            "discovery.import_shallow",
            json!({"root":temp.path()})
        )
        .unwrap_err()
        .code,
        "ERR_NOT_FOUND"
    );
    assert_eq!(fs::read_dir(&data).unwrap().count(), 0);
    initialize(&data).unwrap();
    assert_eq!(
        invoke(
            &data,
            "discovery.provisional_report",
            json!({"report_digest":"not-a-hash"})
        )
        .unwrap_err()
        .code,
        "ERR_VALIDATION"
    );
    assert_eq!(
        invoke(
            &data,
            "discovery.provisional_report",
            json!({"report_digest":"0".repeat(64)})
        )
        .unwrap_err()
        .code,
        "ERR_NOT_FOUND"
    );
    assert_eq!(
        invoke(&data, "discovery.import_shallow", json!({"root":"."}))
            .unwrap_err()
            .code,
        "ERR_VALIDATION"
    );
    assert!(invoke(
        &data,
        "discovery.import_shallow",
        json!({"root":temp.path().join("absent")})
    )
    .is_err());
    assert_eq!(read(&data)["reports"].as_array().unwrap().len(), 0);
}

#[test]
fn damaged_schema10_is_not_silently_recreated() {
    let temp = tempfile::tempdir().unwrap();
    initialize(temp.path()).unwrap();
    let c = Connection::open(temp.path().join(DB)).unwrap();
    c.execute_batch("DROP TABLE provisional_shallow_candidates;")
        .unwrap();
    drop(c);
    assert_eq!(
        invoke(temp.path(), "discovery.provisional_list", json!({}))
            .unwrap_err()
            .code,
        "ERR_DB_INCOMPATIBLE"
    );
    assert_eq!(
        invoke(temp.path(), "catalog.upgrade", json!({"confirm":true}))
            .unwrap_err()
            .code,
        "ERR_DB_INCOMPATIBLE"
    );
}

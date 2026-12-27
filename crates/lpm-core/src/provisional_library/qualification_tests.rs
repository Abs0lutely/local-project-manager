use super::*;

#[cfg(any(target_os = "linux", windows))]
#[test]
fn bound_catalogue_saves_one_actual_trusted_observation_and_reopens() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("catalog");
    let root = temp.path().join("root");
    std::fs::create_dir(&data).unwrap();
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::create_dir_all(root.join("tools")).unwrap();
    std::fs::write(root.join("app/package.json"), b"not parsed").unwrap();
    std::fs::write(root.join("tools/run.exe"), b"not executed").unwrap();
    assert!(QualificationCatalog::open(&data).is_err());
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
    crate::initialize(&data).unwrap();
    let catalog = QualificationCatalog::open(&data).unwrap();
    let observed = observe_shallow_report(&root).unwrap();
    let expected = observed.as_json().clone();
    // One trusted report, no second scan in the save method. The source may
    // disappear before saving, but this is the already observed history.
    std::fs::remove_file(root.join("app/package.json")).unwrap();
    let saved = catalog.save(&observed).unwrap();
    assert_eq!(saved["inserted"], 2);
    assert_eq!(saved["formal_assets_registered"], 0);
    assert_eq!(
        saved["scope_complete"],
        expected["inventory"]["scope_complete"]
    );
    assert_eq!(catalog.save(&observed).unwrap()["inserted"], 0);
    drop(catalog);
    let reopened = QualificationCatalog::open(&data).unwrap();
    let listed = reopened.list().unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);
    assert_eq!(listed["reports"].as_array().unwrap().len(), 1);
    assert!(listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| x["category"] == "unclassified"));
    let full = read_report(&data, &json!({"report_digest":saved["report_digest"]})).unwrap();
    assert_eq!(full["report"], expected);
    let c = connection(&data, false).unwrap();
    let formal: i64 = c
        .query_row("SELECT count(*) FROM assets", [], |r| r.get(0))
        .unwrap();
    assert_eq!(formal, 0);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn guarded_write_failure_preserves_old_observations() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("db");
    let root = t.path().join("root");
    std::fs::create_dir(&data).unwrap();
    std::fs::create_dir_all(root.join("project")).unwrap();
    std::fs::write(root.join("project/package.json"), b"metadata").unwrap();
    crate::initialize(&data).unwrap();
    let cat = QualificationCatalog::open(&data).unwrap();
    cat.save(&observe_shallow_report(&root).unwrap()).unwrap();
    let before = cat.list().unwrap();
    std::fs::create_dir(root.join("software")).unwrap();
    std::fs::write(root.join("software/runner.exe"), b"metadata").unwrap();
    let c = connection(&data, true).unwrap();
    c.execute_batch("CREATE TRIGGER reject_bound_save BEFORE INSERT ON provisional_shallow_candidates WHEN NEW.source_family='software_names' BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
    drop(c);
    assert!(cat.save(&observe_shallow_report(&root).unwrap()).is_err());
    assert_eq!(cat.list().unwrap(), before);
}

#[cfg(unix)]
#[test]
fn replacement_catalogue_is_not_silently_adopted() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("db");
    let other = t.path().join("other");
    std::fs::create_dir(&data).unwrap();
    std::fs::create_dir(&other).unwrap();
    crate::initialize(&data).unwrap();
    crate::initialize(&other).unwrap();
    let bound = QualificationCatalog::open(&data).unwrap();
    std::fs::rename(data.join(crate::DB), t.path().join("before.sqlite3")).unwrap();
    std::fs::rename(other.join(crate::DB), data.join(crate::DB)).unwrap();
    assert!(bound.list().is_err());
    assert!(bound
        .save(&observe_shallow_report(t.path()).unwrap())
        .is_err());
    assert_eq!(
        list(&data, &json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn bound_open_refuses_v9_and_damaged_v10_without_repair() {
    let t = tempfile::tempdir().unwrap();
    let old = t.path().join("old");
    let damaged = t.path().join("damaged");
    std::fs::create_dir(&old).unwrap();
    std::fs::create_dir(&damaged).unwrap();
    let c = Connection::open(old.join(crate::DB)).unwrap();
    for sql in [
        crate::DDL,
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
    drop(c);
    let before = std::fs::read(old.join(crate::DB)).unwrap();
    assert_eq!(
        QualificationCatalog::open(&old).err().unwrap().code,
        "ERR_DB_INCOMPATIBLE"
    );
    assert_eq!(std::fs::read(old.join(crate::DB)).unwrap(), before);
    assert!(!old.join("backups").exists());
    crate::initialize(&damaged).unwrap();
    let c = Connection::open(damaged.join(crate::DB)).unwrap();
    c.execute_batch("DROP TABLE provisional_shallow_candidates;")
        .unwrap();
    drop(c);
    assert_eq!(
        QualificationCatalog::open(&damaged).err().unwrap().code,
        "ERR_DB_INCOMPATIBLE"
    );
    assert!(!damaged.join("backups").exists());
}

use super::*;
fn call(host: &SimpleInventory, method: &str, params: Value) -> Value {
    host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
}
#[test]
fn status_is_readonly_and_only_empty_can_initialize() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("m0-catalog");
    let host = SimpleInventory::new(missing.clone(), true);
    assert_eq!(
        call(&host, "scope.simple_status", json!({}))["result"]["state"],
        "needs_initialization"
    );
    assert!(!missing.exists());
    assert!(call(&host, "scope.simple_begin", json!({}))
        .get("error")
        .is_some());
    assert!(!missing.exists());
    let custom = SimpleInventory::new(missing.clone(), false);
    assert_eq!(
        call(&custom, "scope.simple_status", json!({}))["error"]["data"]["internal_code"],
        "ERR_IO_PERMISSION"
    );
    fs::create_dir(&missing).unwrap();
    fs::write(missing.join("unrelated.txt"), b"do not replace").unwrap();
    assert!(call(&host, "scope.simple_status", json!({}))
        .get("error")
        .is_some());
    assert_eq!(
        fs::read(missing.join("unrelated.txt")).unwrap(),
        b"do not replace"
    );
    fs::remove_file(missing.join("unrelated.txt")).unwrap();
    assert_eq!(
        call(&host, "scope.simple_status", json!({}))["result"]["state"],
        "needs_initialization"
    );
    // This is the existing explicit initializer, not the new scan API.
    lpm_core::initialize(&missing).unwrap();
    assert_eq!(
        call(&host, "scope.simple_status", json!({}))["result"]["state"],
        "ready"
    );
    let db = missing.join("catalog.sqlite3");
    let before = fs::read(&db).unwrap();
    assert_eq!(
        call(&host, "scope.simple_list", json!({}))["result"]["items"],
        json!([])
    );
    assert_eq!(fs::read(&db).unwrap(), before);
    let selected = json!({"letter":"C","volume_id":"win-12345678"});
    assert_eq!(
        call(&host, "scope.simple_import", selected)["error"]["data"]["internal_code"],
        "ERR_STALE_REVISION"
    );
    assert_eq!(fs::read(&db).unwrap(), before);
}
#[test]
fn precise_methods_and_parameters_no_renderer_catalog() {
    let root = tempfile::tempdir().unwrap();
    let host = SimpleInventory::new(root.path().to_owned(), false);
    for method in [
        "scope.simple_status",
        "scope.simple_begin",
        "scope.simple_list",
    ] {
        assert_eq!(
            call(&host, method, json!({"path":"/wrong"}))["error"]["code"],
            -32602
        );
    }
    assert_eq!(
        call(
            &host,
            "scope.simple_import",
            json!({"letter":"C","volume_id":"win-12345678","report":{}})
        )["error"]["code"],
        -32602
    );
    assert_eq!(
        call(&host, "discovery.import_shallow", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(
        host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_begin"}))["error"]
            ["code"],
        -32602
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}
#[test]
fn profile_creation_not_catalog_creation() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("webview2");
    // Reproduce the old normal-entry failure with the unchanged catalog API.
    assert!(super::super::create_preview(&profile).is_err());
    assert!(!profile.exists());
    super::super::create_webview_profile(&profile).unwrap();
    assert!(profile.is_dir());
    let data = root.path().join("m0-catalog");
    assert!(super::super::create_webview_profile(&data).is_err());
    assert!(!data.exists());
    super::super::create_preview(&data).unwrap();
    assert!(data.is_dir());
    #[cfg(unix)]
    {
        let link = root.path().join("linked");
        std::os::unix::fs::symlink(&data, &link).unwrap();
        assert!(super::super::create_webview_profile(&link.join("webview2")).is_err());
    }
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn normal_library_query_reads_same_real_persisted_observations() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("db");
    let root = t.path().join("root");
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(root.join("app")).unwrap();
    fs::write(root.join("app/package.json"), b"name only").unwrap();
    lpm_core::initialize(&data).unwrap();
    // Independent actual synthetic name discovery; the normal library must
    // show precisely these existing persisted rows without another scan.
    let saved = lpm_core::invoke(
        &data,
        "discovery.import_shallow",
        json!({"root":root.to_str().unwrap()}),
    )
    .unwrap();
    assert_eq!(saved["inserted"], 1);
    let expected = lpm_core::invoke(&data, "discovery.provisional_list", json!({})).unwrap();
    let db = data.join("catalog.sqlite3");
    let before = fs::read(&db).unwrap();
    let host = SimpleInventory::new(data.clone(), false);
    assert_eq!(
        call(&host, "scope.simple_list", json!({}))["result"],
        expected
    );
    drop(host);
    let reopen = SimpleInventory::new(data.clone(), false);
    assert_eq!(
        call(&reopen, "scope.simple_list", json!({}))["result"],
        expected
    );
    assert_eq!(fs::read(&db).unwrap(), before);
    let c = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap();
    let count: i64 = c
        .query_row("SELECT count(*) FROM assets", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}
#[test]
fn old_catalog_status_never_migrates_or_creates() {
    let t = tempfile::tempdir().unwrap();
    let db = t.path().join("catalog.sqlite3");
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        for sql in [
            include_str!("../../../../migrations/001.sql"),
            include_str!("../../../../migrations/002.sql"),
            include_str!("../../../../migrations/003.sql"),
            include_str!("../../../../migrations/004.sql"),
            include_str!("../../../../migrations/005.sql"),
            include_str!("../../../../migrations/006.sql"),
            include_str!("../../../../migrations/007.sql"),
            include_str!("../../../../migrations/008.sql"),
            include_str!("../../../../migrations/009.sql"),
        ] {
            c.execute_batch(sql).unwrap();
        }
    }
    let before = fs::read(&db).unwrap();
    let host = SimpleInventory::new(t.path().to_owned(), false);
    assert_eq!(
        call(&host, "scope.simple_status", json!({}))["error"]["data"]["internal_code"],
        "ERR_DB_INCOMPATIBLE"
    );
    assert_eq!(
        call(&host, "scope.simple_begin", json!({}))["error"]["data"]["internal_code"],
        "ERR_DB_INCOMPATIBLE"
    );
    assert_eq!(fs::read(&db).unwrap(), before);
    assert!(!t.path().join("backups").exists());
    assert!(
        !super::super::prepare_catalog_with_confirmation(t.path(), |plan| {
            assert_eq!((plan.from, plan.to), (9, 10));
            false
        })
        .unwrap()
    );
    assert_eq!(fs::read(&db).unwrap(), before);
    assert!(!t.path().join("backups").exists());
    assert!(
        super::super::prepare_catalog_with_confirmation(t.path(), |plan| {
            assert_eq!((plan.from, plan.to), (9, 10));
            true
        })
        .unwrap()
    );
    assert!(t.path().join("backups").is_dir());
    assert_eq!(
        call(&host, "scope.simple_status", json!({}))["result"]["state"],
        "ready"
    );
}

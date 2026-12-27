use super::*;
use crate::volume_preview_host::launch_paths;

#[test]
fn explicit_binding_paths_and_catalogue_only_scope() {
    let t = tempfile::tempdir().unwrap();
    let profile = t.path().join("profile");
    let data = t.path().join("data");
    std::fs::create_dir(&profile).unwrap();
    std::fs::create_dir(&data).unwrap();
    let args = vec!["--profile-dir".into(), profile.clone().into_os_string()];
    assert!(launch_paths(&args).unwrap().1.is_none());
    let mut q = args.clone();
    q.extend([
        "--qualification-catalog-dir".into(),
        data.clone().into_os_string(),
    ]);
    let paths = launch_paths(&q).unwrap();
    assert!(paths.1.is_some());
    assert!(QualificationCatalog::open(paths.1.as_ref().unwrap()).is_err());
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
    let mut overlapping = args.clone();
    overlapping.extend([
        "--qualification-catalog-dir".into(),
        profile.clone().into_os_string(),
    ]);
    assert!(launch_paths(&overlapping).is_err());
    lpm_core::initialize(&data).unwrap();
    let host = QualificationProjects::with_catalog(QualificationCatalog::open(&data).unwrap());
    let rpc =
        |method: &str, params| json!({"jsonrpc":"2.0","id":9,"method":method,"params":params});
    let query = rpc("scope.provisional_list", json!({}));
    assert_eq!(host.dispatch(query.clone())["result"]["items"], json!([]));
    assert!(QualificationProjects::default().dispatch(query)["error"].is_object());
    for invalid in [
        json!({"catalog_dir":data}),
        json!({"report":{}}),
        json!({"letter":"C","volume_id":"win-12345678","report":{}}),
        json!({"letter":"C","volume_id":"win-12345678","path":"C:\\"}),
    ] {
        assert_eq!(
            host.dispatch(rpc("scope.import_volume_provisional", invalid))["error"]["code"],
            -32602
        );
    }
    // A real unopened session cannot save; it has not accepted this volume.
    assert_eq!(
        host.dispatch(rpc(
            "scope.import_volume_provisional",
            json!({"letter":"C","volume_id":"win-12345678"})
        ))["error"]["data"]["internal_code"],
        "ERR_STALE_REVISION"
    );
    assert_eq!(
        host.dispatch(rpc("catalog.initialize", json!({})))["error"]["code"],
        -32601
    );
    assert_eq!(
        host.dispatch(rpc("scope.provisional_list", json!({"external":true})))["error"]["code"],
        -32602
    );
    let locked = host.session.lock().unwrap();
    assert_eq!(
        host.dispatch(rpc("scope.provisional_list", json!({})))["error"]["data"]["internal_code"],
        "ERR_BUSY"
    );
    drop(locked);
    assert_eq!(
        host.dispatch(rpc("scope.provisional_list", json!({})))["result"]["reports"],
        json!([])
    );
}

#[cfg(not(windows))]
#[test]
fn capability_only_present_in_bound_mode() {
    let t = tempfile::tempdir().unwrap();
    lpm_core::initialize(t.path()).unwrap();
    let host = QualificationProjects::with_catalog(QualificationCatalog::open(t.path()).unwrap());
    let r = json!({"jsonrpc":"2.0","id":9,"method":"scope.preview_volumes","params":{}});
    assert_eq!(
        host.dispatch(r.clone())["result"]["provisional_save_enabled"],
        true
    );
    assert!(QualificationProjects::default().dispatch(r)["result"]
        .get("provisional_save_enabled")
        .is_none());
}

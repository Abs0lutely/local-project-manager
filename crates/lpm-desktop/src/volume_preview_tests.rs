use super::*;

#[test]
fn r1_exact_preview_method_only_preclaim() {
    let valid = json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":{}});
    assert!(is_volume_preview_request(&valid));
    for method in [
        "scope.view",
        "scope.save",
        "scope.preview_volumes ",
        "catalog.initialize",
        "review.apply",
        "discovery.prepare",
    ] {
        let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":{}});
        assert!(!is_volume_preview_request(&request));
        assert!(dispatch_volume_preview(request).get("error").is_some());
    }
    for request in [
        json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes"}),
        json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":null}),
        json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":{"path":"C:\\"}}),
        json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":{"actor":"gui"}}),
        json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":{"data_dir":"C:\\"}}),
        json!({"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":{},"path":"C:\\"}),
        json!({"jsonrpc":"1.0","id":1,"method":"scope.preview_volumes","params":{}}),
        json!({"jsonrpc":"2.0","id":{},"method":"scope.preview_volumes","params":{}}),
    ] {
        assert!(is_volume_preview_request(&request));
        let reply = dispatch_volume_preview(request.clone());
        assert_eq!(reply["error"]["data"]["internal_code"], "ERR_VALIDATION");
        let missing = tempfile::tempdir().unwrap().path().join("missing");
        assert_eq!(dispatch_with_preview(&missing, request, true), reply);
        assert!(!missing.exists());
    }
}
#[cfg(not(windows))]
#[test]
fn r1_actual_desktop_dispatch_never_creates_or_changes_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let request =
        json!({"jsonrpc":"2.0","id":"preview","method":"scope.preview_volumes","params":{}});
    let result = dispatch_volume_preview(request.clone());
    assert_eq!(result["jsonrpc"], "2.0");
    assert_eq!(result["id"], "preview");
    assert_eq!(result["result"]["supported"], false);
    assert_eq!(result["result"]["state"], "unsupported");
    assert_eq!(
        dispatch_with_preview(&missing, request.clone(), true),
        result
    );
    assert!(!missing.exists());
    let existing = temp.path().join("existing");
    std::fs::create_dir(&existing).unwrap();
    std::fs::write(existing.join("marker"), b"synthetic").unwrap();
    assert_eq!(
        dispatch_with_preview(&existing, request.clone(), true),
        result
    );
    assert_eq!(
        std::fs::read(existing.join("marker")).unwrap(),
        b"synthetic"
    );
    assert_eq!(std::fs::read_dir(&existing).unwrap().count(), 1);
    let catalog = temp.path().join("catalog");
    std::fs::create_dir(&catalog).unwrap();
    lpm_core::initialize(&catalog).unwrap();
    let snapshot = || -> std::collections::BTreeMap<_, _> {
        std::fs::read_dir(&catalog)
            .unwrap()
            .map(|r| {
                let item = r.unwrap();
                (item.file_name(), std::fs::read(item.path()).unwrap())
            })
            .collect()
    };
    let before = snapshot();
    assert_eq!(dispatch_with_preview(&catalog, request, false), result);
    assert_eq!(snapshot(), before);
    let old = dispatch_with_preview(
        &missing,
        json!({"jsonrpc":"2.0","id":"init","method":"catalog.initialize","params":{}}),
        true,
    );
    assert_eq!(
        old["error"]["data"]["internal_code"],
        "ERR_CONFIRM_REQUIRED"
    );
    assert!(!missing.exists());
}

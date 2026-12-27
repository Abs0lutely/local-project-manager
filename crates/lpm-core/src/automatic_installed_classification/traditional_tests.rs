use super::*;
use pandian_m1_scopes::Identity;

fn identity(file_id: &str) -> Identity {
    Identity {
        volume_id: "win-12345678".into(),
        file_id: file_id.into(),
        volume_instance: Some("11111111-2222-3333-4444-555555555555".into()),
    }
}

fn registration(location: &str, number: usize) -> InstallationObservation {
    InstallationObservation {
        location: location.into(),
        product: Some(ProductRegistration {
            key_digest: format!("{number:064x}"),
            display_name: "Synthetic tool".into(),
            publisher: "Example publisher".into(),
            version: "2".into(),
        }),
    }
}

fn report(names: &[&str]) -> Value {
    let candidates: Vec<_> = names
        .iter()
        .map(|name| {
            json!({
                "relative_root":name,"direct_coverage":"completed","observed_gap_in_subtree":false,
            })
        })
        .collect();
    json!({
        "software_candidates":{"candidates":candidates},
        "software_groups":{"groups":candidates},
        "projects":{"candidates":[]},
        "coverage":[]
    })
}

#[test]
fn mixed_position_budget_reserves_msi_and_never_splits_a_conflict_group() {
    let root = Directory {
        path: "C:\\".into(),
        identity: identity("root"),
    };
    let mut snapshot = InstallationSnapshot {
        complete: true,
        ..Default::default()
    };
    for n in 0..62 {
        snapshot
            .observations
            .push(registration(&format!(r"C:\Zulu{n:02}"), n));
    }
    // This rejected registration spends the 63rd lease because it can conflict
    // with the MSI spelling at Zulu00. Its metadata deliberately stays unknown.
    snapshot.observations.push(InstallationObservation {
        location: r"C:\zulu00".into(),
        product: None,
    });
    for (n, path) in [
        (100, r"C:\AliasGroup"),
        (101, r"C:\ALIASGROUP"),
        (102, r"C:\Beta"),
        (103, r"C:\Gamma"),
        (104, r"C:\Zulu01"),
        (105, r"D:\Beta"),
        (106, r"C:\Deep\one\two\three"),
        (107, r"C:\%BASE%\Portable"),
        (108, r"\\server\share\Beta"),
    ] {
        let record = registration(path, n);
        snapshot
            .traditional_digests
            .insert(record.product.as_ref().unwrap().key_digest.clone());
        snapshot.observations.push(record);
    }
    // Reverse the provider order to ensure selection uses normalized path order.
    snapshot.observations.reverse();
    let chain = |path: &str| {
        let name = path.strip_prefix(r"C:\").unwrap();
        let canonical_name = if name == "zulu00" { "Zulu00" } else { name };
        vec![
            root.clone(),
            Directory {
                path: format!("C:\\{canonical_name}"),
                identity: identity(canonical_name),
            },
        ]
    };
    let mut opened = Vec::new();
    let plan = pin(&snapshot, &root, |path| {
        opened.push(path.to_owned());
        Some((chain(path), ()))
    });
    assert_eq!(opened.len(), 64);
    assert!(opened[..63]
        .iter()
        .all(|path| path.to_ascii_lowercase().starts_with(r"c:\zulu")));
    assert_eq!(opened[63], r"C:\Beta");
    assert!(!plan.wants("AliasGroup"));
    let witness = BTreeMap::from_iter(["Beta", "Zulu00", "Zulu01"].map(|name| {
        (
            name.into(),
            json!({"file_id":name,"volume_id":"win-12345678"}),
        )
    }));
    let result = plan.classify(
        &report(&[
            "Zulu00",
            "Zulu01",
            "AliasGroup",
            "Beta",
            "Gamma",
            "Portable",
        ]),
        &witness,
        |path| Some(chain(path)),
    );
    let rows = result["groups"].as_array().unwrap();
    assert_eq!(result["scope_counts"]["positions_over_budget"], 3);
    assert_eq!(rows[0]["reason"], "registration_conflict");
    assert_eq!(rows[1]["category"], "installed");
    let sources = rows[1]["proof"]["registration_sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0]["kind"], "msi_guid");
    assert_eq!(sources[1]["kind"], "traditional_uninstall_registration");
    assert_eq!(rows[2]["reason"], "position_budget");
    assert_eq!(rows[3]["category"], "installed");
    assert_eq!(rows[4]["reason"], "position_budget");
    assert_eq!(rows[5]["reason"], "no_exact_position");
    assert!(!result.to_string().contains("%BASE%"));
}

#[test]
fn known_conflicting_traditional_metadata_or_unavailable_identity_blocks_promotion() {
    let root = Directory {
        path: "C:\\".into(),
        identity: identity("root"),
    };
    let directory = Directory {
        path: r"C:\SameFolder".into(),
        identity: identity("folder"),
    };
    let msi = registration(&directory.path, 0);
    let mut traditional = registration(&directory.path, 1);
    traditional.product.as_mut().unwrap().version = "3".into();
    let snapshot = InstallationSnapshot {
        complete: true,
        traditional_digests: BTreeSet::from([traditional
            .product
            .as_ref()
            .unwrap()
            .key_digest
            .clone()]),
        observations: vec![msi, traditional],
        ..Default::default()
    };
    let input = report(&["SameFolder"]);
    let witness = BTreeMap::from([(
        "SameFolder".into(),
        json!({"file_id":"folder","volume_id":"win-12345678"}),
    )]);
    let lease = |_: &str| Some(vec![root.clone(), directory.clone()]);
    let rejected = pin(&snapshot, &root, |_| -> Option<(Vec<Directory>, ())> {
        None
    });
    assert_eq!(
        rejected.classify(&input, &witness, lease)["groups"][0]["reason"],
        "no_exact_position"
    );
    let pinned = pin(&snapshot, &root, |path| {
        lease(path).map(|chain| (chain, ()))
    });
    assert_eq!(
        pinned.classify(&input, &witness, lease)["groups"][0]["reason"],
        "registration_conflict"
    );
    assert_eq!(
        pinned.classify(&input, &witness, |_| None)["groups"][0]["reason"],
        "position_identity_changed"
    );
    let mut wrong_volume = directory.clone();
    wrong_volume.identity.volume_instance = Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into());
    let rejected = pin(&snapshot, &root, |_| {
        Some((vec![root.clone(), wrong_volume.clone()], ()))
    });
    let evidence = rejected.classify(&input, &witness, lease);
    assert_eq!(evidence["scope_counts"]["position_identity_mismatch"], 1);
    assert_eq!(evidence["groups"][0]["category"], "unclassified");
}

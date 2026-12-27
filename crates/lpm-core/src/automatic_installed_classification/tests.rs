use super::*;
use pandian_m1_scopes::Identity;

fn dir(path: &str, file_id: &str) -> Directory {
    Directory {
        path: path.into(),
        identity: Identity {
            volume_id: "win-aabbccdd".into(),
            file_id: file_id.into(),
            volume_instance: Some("11111111-2222-3333-4444-555555555555".into()),
        },
    }
}

fn registration(path: &str, version: &str, key: char) -> InstallationObservation {
    InstallationObservation {
        location: path.into(),
        product: Some(ProductRegistration {
            display_name: "Example".into(),
            publisher: "Publisher".into(),
            version: version.into(),
            key_digest: key.to_string().repeat(64),
        }),
    }
}

fn report(coverage: Value, projects: Value) -> Value {
    json!({
        "coverage":coverage,"projects":{"candidates":projects},
        "software_candidates":{"candidates":[
            {"relative_root":"One","direct_coverage":"completed","observed_gap_in_subtree":false},
            {"relative_root":"Two","direct_coverage":"completed","observed_gap_in_subtree":false},
            {"relative_root":"One/sub","direct_coverage":"completed","observed_gap_in_subtree":false},
            {"relative_root":"Unknown","direct_coverage":"completed","observed_gap_in_subtree":false}
        ]},
        "software_groups":{"groups":[{"relative_root":"One"},{"relative_root":"Two"},{"relative_root":"Unknown"}]}
    })
}
use serde_json::json;

#[test]
fn joins_top_groups_one_row_per_actual_root_and_all_consistent_registrations() {
    let root = dir("C:\\", "root");
    let one = dir("C:\\One", "one");
    let two = dir("C:\\Two", "two");
    let child = dir("C:\\One\\sub", "child");
    let snapshot = InstallationSnapshot {
        complete: true,
        observations: vec![
            registration(&one.path, "1", 'a'),
            registration(&one.path, "1", 'b'),
            registration(&two.path, "2", 'c'),
            registration(&child.path, "3", 'd'),
            registration(r"\\remote\share", "1", 'e'),
            registration(r"C:\%APP%\Unknown", "1", 'f'),
            registration(r"C:\Too\Many\Components\Here", "1", '1'),
            registration(r"C:\Unknown", "1", '2'),
        ],
        ..Default::default()
    };
    let lease = |p: &str| {
        let parent = if p == child.path {
            Some(one.clone())
        } else {
            None
        };
        let found = [&one, &two, &child]
            .into_iter()
            .find(|entry| entry.path == p)?;
        Some(
            std::iter::once(root.clone())
                .chain(parent)
                .chain(Some(found.clone()))
                .collect::<Vec<_>>(),
        )
    };
    let pinned = pin(&snapshot, &root, |p| lease(p).map(|chain| (chain, ())));
    let witness = BTreeMap::from([
        (
            "One".into(),
            json!({"volume_id":"win-aabbccdd","file_id":"one"}),
        ),
        (
            "Two".into(),
            json!({"volume_id":"win-aabbccdd","file_id":"two"}),
        ),
    ]);
    let result = pinned.classify(&report(json!([]), json!([])), &witness, lease);
    assert_eq!(result["groups"].as_array().unwrap().len(), 3);
    assert_eq!(
        result["groups"][0]["proof"]["registration_digests"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(result["groups"][0]["proof"]["version"], "1");
    assert_eq!(result["groups"][1]["proof"]["version"], "2");
    assert_eq!(result["groups"][2]["category"], "unclassified");
    assert_eq!(result["scope_counts"]["positions_without_top_group"], 1);
    assert_eq!(result["scope_counts"]["position_unavailable"], 1);
    assert_eq!(result["scope_counts"]["outside_position_policy"], 2);
    assert!(!result.to_string().contains("remote"));
}

#[test]
fn stale_replaced_partial_project_conflict_and_budgets_withhold() {
    let root = dir("C:\\", "root");
    let one = dir("C:\\One", "one");
    let lease = |p: &str| (p == one.path).then(|| vec![root.clone(), one.clone()]);
    let verified = BTreeMap::from([(
        "One".into(),
        json!({"volume_id":"win-aabbccdd","file_id":"one"}),
    )]);
    let conflict = InstallationSnapshot {
        complete: true,
        observations: vec![
            registration(&one.path, "1", 'a'),
            registration(&one.path, "2", 'b'),
        ],
        ..Default::default()
    };
    let pinned = pin(&conflict, &root, |p| lease(p).map(|c| (c, ())));
    assert_eq!(
        pinned.classify(&report(json!([]), json!([])), &verified, lease)["groups"][0]["reason"],
        "registration_conflict"
    );
    let ordinary = InstallationSnapshot {
        complete: true,
        observations: vec![registration(&one.path, "1", 'a')],
        ..Default::default()
    };
    let pinned = pin(&ordinary, &root, |p| lease(p).map(|c| (c, ())));
    let cases = [
        (
            report(
                json!([{"relative_path":"One/child","status":"gap"}]),
                json!([]),
            ),
            "scope_incomplete",
        ),
        (
            report(json!([]), json!([{"relative_root":"One/sub"}])),
            "project_context",
        ),
    ];
    for (input, reason) in cases {
        assert_eq!(
            pinned.classify(&input, &verified, lease)["groups"][0]["reason"],
            reason
        );
    }
    let base = report(json!([]), json!([]));
    let replaced = BTreeMap::from([(
        "One".into(),
        json!({"volume_id":"win-aabbccdd","file_id":"different"}),
    )]);
    assert_eq!(
        pinned.classify(&base, &replaced, lease)["groups"][0]["reason"],
        "position_identity_changed"
    );
    assert_eq!(
        pinned.classify(&base, &verified, |_| None)["groups"][0]["reason"],
        "position_identity_changed"
    );
    let over = InstallationSnapshot {
        complete: true,
        observations: (0..=MAX_POSITIONS)
            .map(|n| registration(&format!(r"C:\Scope-{n}"), "1", 'a'))
            .collect(),
        ..Default::default()
    };
    let pinned = pin(&over, &root, |_| -> Option<(Vec<Directory>, ())> {
        panic!("budget must run before opens")
    });
    assert_eq!(
        pinned.classify(&base, &verified, lease)["groups"][0]["reason"],
        "position_budget"
    );
}

#[test]
fn disqualified_only_paths_need_no_probe_and_unresolved_aliases_withhold() {
    let root = dir(r"C:\", "root");
    let one = dir(r"C:\One", "one");
    let registry = InstallationSnapshot {
        complete: true,
        observations: vec![
            registration(&one.path, "1", 'a'),
            InstallationObservation {
                location: r"C:\one".into(),
                product: None,
            },
            InstallationObservation {
                location: r"C:\Other".into(),
                product: None,
            },
        ],
        ..Default::default()
    };
    let mut opened = Vec::new();
    let pinned = pin(&registry, &root, |path| {
        opened.push(path.to_owned());
        (path == one.path).then(|| (vec![root.clone(), one.clone()], ()))
    });
    assert_eq!(opened, [one.path.as_str(), r"C:\one"]);
    let witnessed = BTreeMap::from([(
        "One".into(),
        json!({"volume_id":"win-aabbccdd","file_id":"one"}),
    )]);
    let decision = pinned.classify(&report(json!([]), json!([])), &witnessed, |_| {
        panic!("uncertain registry spelling must be rejected before rechecking")
    });
    assert_eq!(
        decision["groups"][0]["reason"],
        "registration_position_uncertain"
    );
    assert_eq!(
        decision["scope_counts"]["registrations_at_ineligible_position"],
        1
    );
}

#[test]
fn partial_fields_do_not_erase_other_independent_proof_but_known_conflict_withholds() {
    let root=dir(r"C:\", "root");
    let one=dir(r"C:\One", "one");
    let two=dir(r"C:\Two", "two");
    let snapshot=InstallationSnapshot {
        complete:true,
        field_errors:2,
        observations:vec![
            registration(&one.path,"1",'a'),
            InstallationObservation{location:one.path.clone(),product:None},
            registration(&two.path,"2",'b'),
        ],
        ..Default::default()
    };
    let lease=|path:&str| [&one,&two].into_iter().find(|d|d.path==path)
        .map(|d|vec![root.clone(),d.clone()]);
    let pinned=pin(&snapshot,&root,|p|lease(p).map(|c|(c,())));
    let witnessed=BTreeMap::from([
        ("One".into(),json!({"volume_id":"win-aabbccdd","file_id":"one"})),
        ("Two".into(),json!({"volume_id":"win-aabbccdd","file_id":"two"})),
    ]);
    let result=pinned.classify(&report(json!([]),json!([])),&witnessed,lease);
    assert_eq!(result["registry_complete"],true);
    assert_eq!(result["registry_fields_complete"],false);
    assert_eq!(result["groups"][0]["reason"],"registration_conflict");
    assert_eq!(result["groups"][1]["category"],"installed");
    assert_eq!(result["groups"][2]["category"],"unclassified");
}

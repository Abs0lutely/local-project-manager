use super::*;
use crate::{
    shallow_projects::DirectCoverage,
    shallow_software::{
        DeferredSoftwareReason, EntryNameHint, EntryNameKind, InstalledState, SoftwareCandidate,
        SoftwareNameEvidence,
    },
};
use serde_json::json;

fn candidate(path: &str, ancestor: Option<&str>) -> SoftwareCandidate {
    SoftwareCandidate {
        relative_root: path.into(),
        evidence: vec![SoftwareNameEvidence {
            relative_path: format!("{path}/entry.exe"),
            kind: EntryNameKind::Exe,
            size_bytes: Some(12),
            name_hint: EntryNameHint::PotentialExecutableName,
        }],
        non_auxiliary_exe_names: 1,
        independent_software_verified: false,
        primary_entry_verified: false,
        ownership_verified: false,
        installed_state: InstalledState::NotEvaluated,
        direct_coverage: DirectCoverage::Completed,
        observed_gap_in_subtree: false,
        nearest_candidate_ancestor: ancestor.map(str::to_owned),
        context_evidence_paths: Vec::new(),
        reason: None,
    }
}

fn report(candidates: Vec<SoftwareCandidate>) -> SoftwareCandidateReport {
    SoftwareCandidateReport {
        root_identity: json!({"volume_id":"synthetic-device","file_id":"root-one"}),
        inventory_scope_complete: false,
        candidates,
        deferred: Vec::new(),
    }
}

#[test]
fn software_grouping_preserves_observations_and_scope() {
    let mut original = report(vec![
        candidate("Product-v1/data/bin", Some("Product-v1")),
        candidate("Other/Product-v1", None),
        candidate("Product-v1", None),
        candidate("Product-v1-other", None),
    ]);
    let mut deferred = candidate("Product-v1/project", Some("Product-v1"));
    deferred.reason = Some(DeferredSoftwareReason::ProjectNameContext);
    original.deferred.push(deferred);
    let before = original.clone();
    let grouped = group_software_candidates(&original);
    assert_eq!(grouped.root_identity, original.root_identity);
    assert_eq!(grouped.group_count, Some(3));
    assert_eq!(grouped.observed_candidate_count, 4);
    assert_eq!(grouped.nested_candidate_count, Some(1));
    assert_eq!(grouped.groups[1].relative_root, "Product-v1");
    assert_eq!(
        grouped.groups[1].members[1],
        GroupMember {
            relative_root: "Product-v1/data/bin".into(),
            nearest_candidate_ancestor: Some("Product-v1".into()),
        }
    );
    assert_eq!(original, before);

    let mut other = original;
    other.root_identity["file_id"] = json!("root-two");
    let same_names = group_software_candidates(&other);
    assert_eq!(same_names.groups, grouped.groups);
    assert_ne!(same_names.root_identity, grouped.root_identity);

    other.candidates.clear();
    assert_eq!(group_software_candidates(&other).group_count, Some(0));
}

#[test]
fn inconsistent_software_ancestry_withholds_only_the_projection() {
    for rows in [
        vec![candidate("app", None), candidate("app", None)],
        vec![candidate("app/child", Some("app"))],
        vec![candidate("app", None), candidate("app/child", None)],
        vec![
            candidate("app", None),
            candidate("app-new/bin", Some("app")),
        ],
        vec![
            candidate("app", None),
            candidate("app/child", Some("app")),
            candidate("app/child/bin", Some("app")),
        ],
        vec![candidate("app", Some("app"))],
    ] {
        let original = report(rows);
        let before = original.clone();
        let groups = group_software_candidates(&original);
        assert_eq!(groups.state, "unavailable");
        assert_eq!(groups.reason, Some("invalid_candidate_ancestry"));
        assert_eq!(groups.root_identity, original.root_identity);
        assert_eq!(groups.observed_candidate_count, original.candidates.len());
        assert_eq!(groups.group_count, None);
        assert_eq!(groups.nested_candidate_count, None);
        assert!(groups.groups.is_empty());
        assert_eq!(original, before);
    }
}

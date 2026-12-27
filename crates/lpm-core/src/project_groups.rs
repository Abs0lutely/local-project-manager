//! Read-only lexical grouping of candidates observed under one root.
//! Paths are references to observations, not verified ownership or assets.
use crate::shallow_projects::ProjectCandidateReport;
use crate::shallow_software::SoftwareCandidateReport;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GroupMember {
    pub relative_root: String,
    pub nearest_candidate_ancestor: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectGroup {
    pub relative_root: String,
    pub members: Vec<GroupMember>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectGroups {
    pub state: &'static str,
    pub reason: Option<&'static str>,
    pub root_identity: Value,
    pub group_count: Option<usize>,
    pub observed_candidate_count: usize,
    pub nested_candidate_count: Option<usize>,
    pub groups: Vec<ProjectGroup>,
}

fn ordinary_relative(path: &str) -> bool {
    path == "."
        || (!path.is_empty()
            && path.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && !part.chars().any(|c| {
                        c.is_control()
                            || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '*' | '?')
                    })
            }))
}

fn valid_root_identity(identity: &Value) -> bool {
    identity.as_object().is_some_and(|v| {
        v.len() == 2
            && ["volume_id", "file_id"].iter().all(|key| {
                v.get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            })
    })
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(p, _)| p)
}

fn depth(path: &str) -> usize {
    if path == "." {
        0
    } else {
        path.split('/').count()
    }
}

/// Group paths from exactly one observed root. Verify the caller's reported
/// nearest candidate ancestor against the actual candidate path set before
/// any grouping; missing, forged, non-nearest, invalid or duplicate links
/// cannot turn unrelated candidates into one group.
pub fn group_candidate_paths(
    root_identity: &Value,
    candidates: &[(String, Option<String>)],
) -> Result<ProjectGroups, &'static str> {
    group_paths(root_identity, candidates, false)
}

fn group_paths(
    root_identity: &Value,
    candidates: &[(String, Option<String>)],
    isolate_drive_root: bool,
) -> Result<ProjectGroups, &'static str> {
    if !valid_root_identity(root_identity) {
        return Err("invalid_candidate_root_identity");
    }
    let mut paths = BTreeMap::new();
    for (path, ancestor) in candidates {
        if !ordinary_relative(path)
            || ancestor
                .as_deref()
                .is_some_and(|ancestor| !ordinary_relative(ancestor))
            || paths.insert(path.as_str(), ancestor.as_deref()).is_some()
        {
            return Err("invalid_candidate_ancestry");
        }
    }
    for (&path, &reported) in &paths {
        let mut at = path;
        let mut expected = None;
        while at != "." {
            at = parent(at);
            if paths.contains_key(at) {
                expected = Some(at);
                break;
            }
        }
        if reported != expected {
            return Err("invalid_candidate_ancestry");
        }
    }
    // Every accepted ancestor is a strict lexical ancestor. Walking this
    // verified chain terminates and cannot cross into another report/root.
    let mut sets: BTreeMap<&str, Vec<GroupMember>> = BTreeMap::new();
    for (&path, &ancestor) in &paths {
        let mut top = path;
        while let Some(next) = paths[top].filter(|&next| !isolate_drive_root || next != ".") {
            top = next;
        }
        sets.entry(top).or_default().push(GroupMember {
            relative_root: path.into(),
            nearest_candidate_ancestor: ancestor.map(str::to_owned),
        });
    }
    let groups = sets
        .into_iter()
        .map(|(top, mut members)| {
            members.sort_by(|a, b| {
                depth(&a.relative_root)
                    .cmp(&depth(&b.relative_root))
                    .then_with(|| a.relative_root.cmp(&b.relative_root))
            });
            ProjectGroup {
                relative_root: top.into(),
                members,
            }
        })
        .collect::<Vec<_>>();
    Ok(ProjectGroups {
        state: "grouped",
        reason: None,
        root_identity: root_identity.clone(),
        group_count: Some(groups.len()),
        observed_candidate_count: candidates.len(),
        nested_candidate_count: Some(candidates.len() - groups.len()),
        groups,
    })
}

pub fn group_project_candidates(
    report: &ProjectCandidateReport,
) -> Result<ProjectGroups, &'static str> {
    let paths = report
        .candidates
        .iter()
        .map(|c| (c.relative_root.clone(), c.nested_candidate_ancestor.clone()))
        .collect::<Vec<_>>();
    group_candidate_paths(&report.root_identity, &paths)
}

pub(crate) fn group_software_candidates(report: &SoftwareCandidateReport) -> ProjectGroups {
    software_groups(report, false)
}

pub(crate) fn software_groups_for_preview(
    report: &SoftwareCandidateReport,
    drive_root: bool,
) -> Value {
    if drive_root {
        let mut projected = serde_json::json!(software_groups(report, true));
        projected["boundary_policy"] = serde_json::json!("windows_drive_root_isolated");
        projected
    } else {
        serde_json::json!(group_software_candidates(report))
    }
}

fn software_groups(report: &SoftwareCandidateReport, isolate_drive_root: bool) -> ProjectGroups {
    let paths = report
        .candidates
        .iter()
        .map(|c| {
            (
                c.relative_root.clone(),
                c.nearest_candidate_ancestor.clone(),
            )
        })
        .collect::<Vec<_>>();
    group_paths(&report.root_identity, &paths, isolate_drive_root)
        .unwrap_or_else(|_| unavailable_for_root(&report.root_identity, paths.len()))
}

/// An inconsistent grouping must not suppress or overwrite the original
/// observations. Keep their count and identity while withholding group counts.
pub(crate) fn unavailable_groups(report: &ProjectCandidateReport) -> ProjectGroups {
    unavailable_for_root(&report.root_identity, report.candidates.len())
}

fn unavailable_for_root(root_identity: &Value, observed_candidate_count: usize) -> ProjectGroups {
    ProjectGroups {
        state: "unavailable",
        reason: Some("invalid_candidate_ancestry"),
        root_identity: root_identity.clone(),
        group_count: None,
        observed_candidate_count,
        nested_candidate_count: None,
        groups: Vec::new(),
    }
}

#[cfg(test)]
mod software_group_tests;

#[cfg(all(test, any(target_os = "linux", windows)))]
mod drive_root_group_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeSet;

    fn rows(values: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        values
            .iter()
            .map(|(p, a)| (p.to_string(), a.map(str::to_owned)))
            .collect()
    }
    fn identity() -> Value {
        json!({"volume_id":"dev-synthetic","file_id":"root-one"})
    }

    #[test]
    fn nearest_ancestry_not_prefix_or_name_merge() {
        let data = rows(&[
            ("app-old", None),
            ("app/child/grand", Some("app/child")),
            ("app", None),
            ("sibling/same", None),
            ("app/child", Some("app")),
            ("other/same", None),
        ]);
        let grouped = group_candidate_paths(&identity(), &data).unwrap();
        assert_eq!(grouped.group_count, Some(4));
        assert_eq!(grouped.observed_candidate_count, 6);
        assert_eq!(grouped.nested_candidate_count, Some(2));
        assert_eq!(grouped.groups[0].relative_root, "app");
        assert_eq!(
            grouped.groups[0]
                .members
                .iter()
                .map(|m| m.relative_root.as_str())
                .collect::<Vec<_>>(),
            ["app", "app/child", "app/child/grand"]
        );
        assert_eq!(
            grouped.groups[0].members[2]
                .nearest_candidate_ancestor
                .as_deref(),
            Some("app/child")
        );
        assert_eq!(grouped.groups[1].relative_root, "app-old");
        assert_eq!(
            group_candidate_paths(&identity(), &[]).unwrap().group_count,
            Some(0)
        );
        let mut reversed = data.clone();
        reversed.reverse();
        assert_eq!(
            grouped,
            group_candidate_paths(&identity(), &reversed).unwrap()
        );
        let flattened: BTreeSet<_> = grouped
            .groups
            .iter()
            .flat_map(|g| g.members.iter().map(|m| m.relative_root.as_str()))
            .collect();
        assert_eq!(flattened.len(), data.len());
    }

    #[test]
    fn root_dot_and_invalid_report_links() {
        let valid = rows(&[
            ("a/b/c", Some("a/b")),
            (".", None),
            ("a/b", Some(".")),
            ("other", Some(".")),
        ]);
        let out = group_candidate_paths(&identity(), &valid).unwrap();
        assert_eq!(out.group_count, Some(1));
        assert_eq!(out.nested_candidate_count, Some(3));
        assert_eq!(out.groups[0].members[0].relative_root, ".");
        for bad in [
            rows(&[("a", None), ("a/b", None)]),
            rows(&[(".", None), ("a", Some(".")), ("a/b", Some("."))]),
            rows(&[("a", Some("b")), ("b", Some("a"))]),
            rows(&[("a", Some("a"))]),
            rows(&[("a", None), ("a", None)]),
            rows(&[("a/../b", None)]),
            rows(&[("a//b", None)]),
            rows(&[("a", None), ("ab/c", Some("a"))]),
            rows(&[(".", Some("a")), ("a", Some("."))]),
            rows(&[("a", Some("missing"))]),
        ] {
            assert!(group_candidate_paths(&identity(), &bad).is_err());
        }
        assert!(group_candidate_paths(&Value::Null, &valid).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn real_r4_same_name_nested_roots_partial_and_depth_boundary() {
        use crate::shallow_projects::ProjectCandidateCollector;
        use pandian_scanner::shallow_inventory::enumerate;
        use std::{ffi::OsString, fs, os::unix::ffi::OsStringExt};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("one");
        let other = temp.path().join("two");
        for base in [&root, &other] {
            for path in ["project/child/grand/deep", "same", "project-old"] {
                fs::create_dir_all(base.join(path)).unwrap();
            }
            for path in [
                "project/Cargo.toml",
                "project/child/package.json",
                "project/child/grand/pyproject.toml",
                "project/child/grand/deep/Cargo.toml",
                "same/Cargo.toml",
                "project-old/Cargo.toml",
            ] {
                fs::write(base.join(path), b"not parsed").unwrap();
            }
        }
        fs::write(root.join(OsString::from_vec(vec![0xff])), b"not read").unwrap();
        let scan = |path: &std::path::Path| {
            let mut coll = ProjectCandidateCollector::new().unwrap();
            let summary = enumerate(path, |e| coll.observe(e)).unwrap();
            let report = coll.finish(&summary).unwrap();
            let before = serde_json::to_value(&report).unwrap();
            let groups = group_project_candidates(&report).unwrap();
            assert_eq!(before, serde_json::to_value(&report).unwrap());
            (summary, report, groups)
        };
        let (a, ar, ag) = scan(&root);
        let (b, br, bg) = scan(&other);
        assert!(!a.scope_complete && b.scope_complete);
        assert_eq!(ag.group_count, Some(3));
        assert_eq!(ag.observed_candidate_count, 5);
        assert_eq!(ag.nested_candidate_count, Some(2));
        assert_eq!(bg.groups, ag.groups);
        assert_ne!(bg.root_identity, ag.root_identity);
        assert!(!ar.inventory_scope_complete && br.inventory_scope_complete);
        assert!(ag
            .groups
            .iter()
            .flat_map(|g| &g.members)
            .all(|m| !m.relative_root.ends_with("/deep")));
        let mut invalid = ar;
        invalid
            .candidates
            .iter_mut()
            .find(|c| c.relative_root == "project/child")
            .unwrap()
            .nested_candidate_ancestor = None;
        assert!(group_project_candidates(&invalid).is_err());
        let fallback = unavailable_groups(&invalid);
        assert_eq!(fallback.state, "unavailable");
        assert_eq!(fallback.group_count, None);
        assert_eq!(fallback.observed_candidate_count, 5);
        assert!(fallback.groups.is_empty());
    }
}

//! First-pass runnable-name groups from the R4 inventory. These are directory
//! observations, never verified products, portable packages or launch targets.
use crate::shallow_projects::{
    DirectCoverage, MarkerKind, NameEvidence, ProjectCandidateCollector,
};
use pandian_scanner::shallow_inventory::{
    CoverageStatus, EntryKind, InventoryEntry, InventoryEvent, InventorySummary,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryNameKind {
    Exe,
    Bat,
    Cmd,
    Sh,
    Ps1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryNameHint {
    PotentialExecutableName,
    AuxiliaryOrMaintenanceName,
    ScriptName,
    EmptyStem,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SoftwareNameEvidence {
    pub relative_path: String,
    pub kind: EntryNameKind,
    pub size_bytes: Option<u64>,
    pub name_hint: EntryNameHint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeferredSoftwareReason {
    RootNotObservedOrdinaryDirectory,
    PlannedUnenteredBoundary,
    InconsistentEntryEvidence,
    ProjectNameContext,
    DependencyOrEnvironmentContext,
    NoPotentialExecutableName,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstalledState {
    NotEvaluated,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SoftwareCandidate {
    pub relative_root: String,
    pub evidence: Vec<SoftwareNameEvidence>,
    pub non_auxiliary_exe_names: usize,
    pub independent_software_verified: bool,
    pub primary_entry_verified: bool,
    pub ownership_verified: bool,
    pub installed_state: InstalledState,
    pub direct_coverage: DirectCoverage,
    pub observed_gap_in_subtree: bool,
    pub nearest_candidate_ancestor: Option<String>,
    pub context_evidence_paths: Vec<String>,
    pub reason: Option<DeferredSoftwareReason>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SoftwareCandidateReport {
    pub root_identity: Value,
    pub inventory_scope_complete: bool,
    pub candidates: Vec<SoftwareCandidate>,
    pub deferred: Vec<SoftwareCandidate>,
}

/// One collector per inventory root. No files, registry, PE data, or database
/// access. Reuse the R5 name projection to distinguish project context, including
/// descriptor or unverified Git clues in its deferred records.
pub struct SoftwareCandidateCollector {
    project: ProjectCandidateCollector,
    directories: BTreeSet<String>,
    completed: BTreeSet<String>,
    gaps: BTreeSet<String>,
    planned: BTreeSet<String>,
    environment_markers: BTreeMap<String, BTreeSet<String>>,
    observed_entries: BTreeMap<String, InventoryEntry>,
    conflicting: BTreeSet<String>,
    groups: BTreeMap<String, BTreeMap<String, SoftwareNameEvidence>>,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(parent, _)| parent)
}

fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |p| (*p != ".").then(|| parent(p)))
}

fn contained_in(set: &BTreeSet<String>, path: &str) -> bool {
    ancestors(path).any(|p| set.contains(p))
}

fn subtree_has(set: &BTreeSet<String>, path: &str) -> bool {
    if path == "." {
        return !set.is_empty();
    }
    let prefix = format!("{path}/");
    set.contains(path)
        || set
            .range(prefix.clone()..)
            .next()
            .is_some_and(|v| v.starts_with(&prefix))
}

/// Positive extension names from the existing entry-name convention. The
/// Linux/Windows projection is identical for executable/script extensions.
fn entry_kind(name: &str) -> Option<(EntryNameKind, &str)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let kind = match ext.to_ascii_lowercase().as_str() {
        "exe" => EntryNameKind::Exe,
        "bat" => EntryNameKind::Bat,
        "cmd" => EntryNameKind::Cmd,
        "sh" => EntryNameKind::Sh,
        "ps1" => EntryNameKind::Ps1,
        _ => return None,
    };
    Some((kind, stem))
}

/// Pure name hints taken from the existing session-evidence maintenance and
/// provider App Paths basename checks; not proof of an auxiliary role and not
/// the complete installed/portable/distribution rules.
fn auxiliary_name(stem: &str) -> bool {
    let stem = stem.to_ascii_lowercase();
    crate::root_review::maintenance_like(&stem)
        || [
            "unins",
            "uninstall",
            "updat",
            "repair",
            "crash",
            "setup",
            "installer",
            "git-credential",
            "maintenance",
        ]
        .iter()
        .any(|p| stem.starts_with(p))
        || stem.split(|c: char| !c.is_alphanumeric()).any(|p| {
            matches!(
                p,
                "uninstall"
                    | "setup"
                    | "update"
                    | "updater"
                    | "repair"
                    | "crashreporter"
                    | "helper"
                    | "watchdog"
                    | "broker"
                    | "daemon"
                    | "redist"
            )
        })
        || ["卸载", "更新", "安装", "维护", "修复", "崩溃", "辅助"]
            .iter()
            .any(|p| stem.contains(p))
}

fn name_hint(kind: EntryNameKind, stem: &str) -> EntryNameHint {
    if stem.trim().is_empty() {
        EntryNameHint::EmptyStem
    } else if auxiliary_name(stem) {
        EntryNameHint::AuxiliaryOrMaintenanceName
    } else if kind == EntryNameKind::Exe {
        EntryNameHint::PotentialExecutableName
    } else {
        EntryNameHint::ScriptName
    }
}

fn project_context_paths(evidence: &[NameEvidence]) -> impl Iterator<Item = &str> {
    evidence.iter().filter_map(|marker| {
        matches!(
            marker.kind,
            MarkerKind::ManifestName
                | MarkerKind::EngineeringFileName
                | MarkerKind::WorkspaceFileName
                | MarkerKind::UnverifiedGitDirectory
                | MarkerKind::PossibleGitWorktreeFile
                // Emitted only for the complete same-directory Python name combination.
                | MarkerKind::PythonRequirementsName
        )
        .then_some(marker.relative_path.as_str())
    })
}

// Exact path components, not arbitrary substring matches. Generic build,
// dist, target, runtime, bin, and resource folders are not a blanket exclusion.
fn dependency_name(path: &str) -> bool {
    let name = leaf(path);
    [
        ".git",
        "node_modules",
        ".pnpm",
        ".venv",
        "venv",
        "__pycache__",
        "site-packages",
        "conda-meta",
        ".cache",
        "cache",
    ]
    .iter()
    .any(|v| name.eq_ignore_ascii_case(v))
        || (name.eq_ignore_ascii_case("_npx")
            && ["npm", "npm-cache", ".npm"]
                .iter()
                .any(|v| leaf(parent(path)).eq_ignore_ascii_case(v)))
        || (name.to_ascii_lowercase().ends_with(".asar.unpacked")
            && ancestors(parent(path)).any(|p| leaf(p).eq_ignore_ascii_case("resources")))
}

impl SoftwareCandidateCollector {
    pub fn new() -> Result<Self, &'static str> {
        Ok(Self {
            project: ProjectCandidateCollector::new()?,
            directories: BTreeSet::new(),
            completed: BTreeSet::new(),
            gaps: BTreeSet::new(),
            planned: BTreeSet::new(),
            environment_markers: BTreeMap::new(),
            observed_entries: BTreeMap::new(),
            conflicting: BTreeSet::new(),
            groups: BTreeMap::new(),
        })
    }

    pub fn observe(&mut self, event: InventoryEvent) {
        // The original R5 collector validates complete inventory event counts,
        // depth and root path before any result. It retains only relevant names.
        self.project.observe(event.clone());
        match event {
            InventoryEvent::Entry(row) => {
                let path = row.relative_path.as_str();
                if row.kind == EntryKind::Directory {
                    self.directories.insert(path.into());
                }
                if row.kind == EntryKind::File {
                    let env_root = if leaf(path) == "pyvenv.cfg" {
                        Some(parent(path))
                    } else if path == "conda-meta/history" {
                        Some(".")
                    } else {
                        path.strip_suffix("/conda-meta/history")
                    };
                    if let Some(root) = env_root {
                        self.environment_markers
                            .entry(root.into())
                            .or_default()
                            .insert(path.into());
                    }
                }
                let Some((kind, stem)) = entry_kind(leaf(path)) else {
                    return;
                };
                // Preserve the first observed positive name on disagreement,
                // but defer the group rather than assert the disputed evidence.
                if let Some(previous) = self.observed_entries.get(path) {
                    if previous != &row {
                        self.conflicting.insert(path.into());
                    }
                } else {
                    self.observed_entries.insert(path.into(), row.clone());
                }
                if row.kind == EntryKind::File {
                    self.groups
                        .entry(parent(path).into())
                        .or_default()
                        .entry(path.into())
                        .or_insert(SoftwareNameEvidence {
                            relative_path: path.into(),
                            kind,
                            size_bytes: row.size_bytes,
                            name_hint: name_hint(kind, stem),
                        });
                }
            }
            InventoryEvent::Coverage(row) => match row.status {
                CoverageStatus::Complete => {
                    self.completed.insert(row.relative_path);
                }
                CoverageStatus::PlannedBoundary => {
                    self.planned.insert(row.relative_path);
                }
                CoverageStatus::Gap => {
                    self.gaps.insert(row.relative_path);
                }
            },
        }
    }

    pub fn finish(
        self,
        summary: &InventorySummary,
    ) -> Result<SoftwareCandidateReport, &'static str> {
        self.finish_with_projects(summary)
            .map(|(_, software)| software)
    }

    /// The R11 preview also needs the original project report already derived
    /// by this collector. Return it directly instead of re-indexing the same
    /// stream, without changing the standalone R9 projection.
    pub(crate) fn finish_with_projects(
        self,
        summary: &InventorySummary,
    ) -> Result<
        (
            crate::shallow_projects::ProjectCandidateReport,
            SoftwareCandidateReport,
        ),
        &'static str,
    > {
        let projects = self.project.finish(summary)?;
        let identity = &summary.root_identity;
        if identity.as_object().is_none_or(|v| v.len() != 2)
            || ["volume_id", "file_id"]
                .iter()
                .any(|k| identity[*k].as_str().is_none_or(str::is_empty))
        {
            return Err("missing shallow inventory root identity");
        }
        let mut project_markers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (root, evidence) in projects
            .candidates
            .iter()
            .map(|x| (&x.relative_root, &x.evidence))
            .chain(
                projects
                    .deferred
                    .iter()
                    .map(|x| (&x.relative_root, &x.evidence)),
            )
        {
            project_markers
                .entry(root.clone())
                .or_default()
                .extend(project_context_paths(evidence).map(str::to_owned));
        }
        let mut candidates = Vec::new();
        let mut deferred = Vec::new();
        for (root, entries) in self.groups {
            let evidence: Vec<_> = entries.into_values().collect();
            let non_auxiliary_exe_names = evidence
                .iter()
                .filter(|m| m.name_hint == EntryNameHint::PotentialExecutableName)
                .count();
            let mut project_context = BTreeSet::new();
            let mut dependency_context = BTreeSet::new();
            for a in ancestors(&root) {
                if let Some(paths) = project_markers.get(a) {
                    project_context.extend(paths.iter().cloned());
                }
                if let Some(paths) = self.environment_markers.get(a) {
                    dependency_context.extend(paths.iter().cloned());
                }
                if dependency_name(a) && self.directories.contains(a) {
                    dependency_context.insert(a.to_owned());
                }
            }
            let reason = if !self.directories.contains(&root) {
                Some(DeferredSoftwareReason::RootNotObservedOrdinaryDirectory)
            } else if contained_in(&self.planned, &root) {
                Some(DeferredSoftwareReason::PlannedUnenteredBoundary)
            } else if evidence
                .iter()
                .any(|m| self.conflicting.contains(&m.relative_path))
            {
                Some(DeferredSoftwareReason::InconsistentEntryEvidence)
            } else if !dependency_context.is_empty() {
                Some(DeferredSoftwareReason::DependencyOrEnvironmentContext)
            } else if !project_context.is_empty() {
                Some(DeferredSoftwareReason::ProjectNameContext)
            } else if non_auxiliary_exe_names == 0 {
                Some(DeferredSoftwareReason::NoPotentialExecutableName)
            } else {
                None
            };
            let row = SoftwareCandidate {
                evidence,
                non_auxiliary_exe_names,
                independent_software_verified: false,
                primary_entry_verified: false,
                ownership_verified: false,
                installed_state: InstalledState::NotEvaluated,
                direct_coverage: if self.completed.contains(&root) && !self.gaps.contains(&root) {
                    DirectCoverage::Completed
                } else {
                    DirectCoverage::GapOrIncomplete
                },
                observed_gap_in_subtree: subtree_has(&self.gaps, &root),
                nearest_candidate_ancestor: None,
                context_evidence_paths: dependency_context
                    .union(&project_context)
                    .cloned()
                    .collect(),
                relative_root: root,
                reason,
            };
            if reason.is_none() {
                candidates.push(row);
            } else {
                deferred.push(row);
            }
        }
        let roots: BTreeSet<_> = candidates.iter().map(|c| c.relative_root.clone()).collect();
        for c in candidates.iter_mut().chain(deferred.iter_mut()) {
            c.nearest_candidate_ancestor = ancestors(&c.relative_root)
                .skip(1)
                .find(|a| roots.contains(*a))
                .map(str::to_owned);
        }
        Ok((
            projects,
            SoftwareCandidateReport {
                root_identity: summary.root_identity.clone(),
                inventory_scope_complete: summary.scope_complete,
                candidates,
                deferred,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandian_scanner::shallow_inventory::{self, CoverageReason, InventoryCoverage};
    use std::{fs, path::Path};

    fn file(root: &Path, relative: &str) {
        let p = root.join(relative);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        // Deliberately not a valid executable, script or descriptor.
        fs::write(p, b"inert name fixture").unwrap();
    }

    fn collect(root: &Path) -> SoftwareCandidateReport {
        let mut c = SoftwareCandidateCollector::new().unwrap();
        let summary = shallow_inventory::enumerate(root, |e| c.observe(e)).unwrap();
        c.finish(&summary).unwrap()
    }

    fn index(rows: &[SoftwareCandidate]) -> BTreeMap<&str, &SoftwareCandidate> {
        rows.iter().map(|r| (r.relative_root.as_str(), r)).collect()
    }

    #[test]
    fn r9_one_direct_parent_group_preserves_all_names_not_products() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for p in [
            "app/One.EXE",
            "app/Two.exe",
            "app/uninstall.exe",
            "app/my-helper.exe",
            "app/run.CMD",
            "app/setup.bat",
            "app/script.sh",
            "app/launch.ps1",
            "app/sub/One.EXE",
            "app2/One.EXE",
            "build/Build.exe",
            "dist/Ship.exe",
            "target/Target.exe",
            "a/b/c/Boundary.exe",
            "a/b/c/d/TooDeep.exe",
            "root.exe",
            "脚本/工具.exe",
        ] {
            file(root, p);
        }
        fs::create_dir(root.join("app/fake.exe")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("app/One.EXE"), root.join("app/linked.exe")).unwrap();
        let report = collect(root);
        let groups = index(&report.candidates);
        assert_eq!(groups.len(), 9);
        let a = groups["app"];
        assert_eq!(a.non_auxiliary_exe_names, 2);
        assert_eq!(a.evidence.len(), 8);
        assert!(a.evidence.iter().all(|e| e.size_bytes == Some(18)));
        assert!(a
            .evidence
            .iter()
            .any(|e| e.name_hint == EntryNameHint::AuxiliaryOrMaintenanceName));
        assert!(a.evidence.iter().any(|e| e.kind == EntryNameKind::Ps1));
        assert!(a
            .evidence
            .iter()
            .all(|e| !e.relative_path.contains("fake.exe")
                && !e.relative_path.contains("linked.exe")));
        assert_eq!(
            groups["app/sub"].nearest_candidate_ancestor.as_deref(),
            Some("app")
        );
        assert_eq!(
            groups["app2"].nearest_candidate_ancestor.as_deref(),
            Some(".")
        );
        assert_eq!(
            groups["app"].nearest_candidate_ancestor.as_deref(),
            Some(".")
        );
        assert!(groups.contains_key("a/b/c") && !groups.contains_key("a/b/c/d"));
        for row in &report.candidates {
            assert!(
                !row.independent_software_verified
                    && !row.primary_entry_verified
                    && !row.ownership_verified
            );
            assert_eq!(row.installed_state, InstalledState::NotEvaluated);
            assert!(row.reason.is_none());
        }
        assert!(report.inventory_scope_complete);
        let other = tempfile::tempdir().unwrap();
        file(other.path(), "app/One.EXE");
        let unrelated = collect(other.path());
        assert_ne!(report.root_identity, unrelated.root_identity);
        assert_eq!(unrelated.candidates.len(), 1);
    }

    #[test]
    fn r9_auxiliary_script_project_dependency_contexts_are_deferred() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for p in [
            "aux/unins123.exe",
            "aux/setup.exe",
            "aux/crash-pad.exe",
            "aux/word-helper.exe",
            "aux/维护.exe",
            "aux/redist.exe",
            "aux/install.exe",
            "aux/helper64.exe",
            "scripts/go.cmd",
            "scripts/start.sh",
            "scripts/run.ps1",
            "scripts/go.bat",
            "empty/.exe",
            "project/package.json",
            "project/tool.exe",
            "project/build/Tool.exe",
            "project/build/README.md",
            "repo/.git",
            "repo/Tools.exe",
            "env/pyvenv.cfg",
            "env/bin/python.exe",
            "conda/conda-meta/history",
            "conda/python.exe",
            "cache/tool.exe",
            "site-packages/pkg/tool.exe",
            "node_modules/dependency/tool.exe",
            "no-project/README.md",
            "no-project/main.py",
            "no-project/Go.exe",
            "res/resources/package.asar.unpacked/tool.exe",
        ] {
            file(root, p);
        }
        let report = collect(root);
        let good = index(&report.candidates);
        let deferred = index(&report.deferred);
        assert_eq!(good.keys().copied().collect::<Vec<_>>(), vec!["no-project"]);
        assert!(!deferred.contains_key("node_modules/dependency"));
        for path in ["aux", "scripts", "empty"] {
            assert_eq!(
                deferred[path].reason,
                Some(DeferredSoftwareReason::NoPotentialExecutableName)
            );
            assert_eq!(deferred[path].non_auxiliary_exe_names, 0);
        }
        for path in ["project", "project/build", "repo"] {
            assert_eq!(
                deferred[path].reason,
                Some(DeferredSoftwareReason::ProjectNameContext)
            );
            assert_eq!(deferred[path].non_auxiliary_exe_names, 1);
        }
        assert_eq!(
            deferred["project/build"].context_evidence_paths,
            ["project/package.json"]
        );
        assert_eq!(deferred["repo"].context_evidence_paths, ["repo/.git"]);
        for path in [
            "env/bin",
            "conda",
            "cache",
            "site-packages/pkg",
            "res/resources/package.asar.unpacked",
        ] {
            assert_eq!(
                deferred[path].reason,
                Some(DeferredSoftwareReason::DependencyOrEnvironmentContext)
            );
        }
        assert_eq!(
            deferred["env/bin"].context_evidence_paths,
            ["env/pyvenv.cfg"]
        );
        assert_eq!(
            deferred["conda"].context_evidence_paths,
            ["conda/conda-meta/history"]
        );
        assert!(deferred["scripts"]
            .evidence
            .iter()
            .all(|e| e.name_hint == EntryNameHint::ScriptName));
    }

    #[test]
    fn r9_coverage_and_conflicting_stream_are_not_negative_recognition() {
        let temp = tempfile::tempdir().unwrap();
        file(temp.path(), "app/run.exe");
        let mut events = Vec::new();
        let summary = shallow_inventory::enumerate(temp.path(), |e| events.push(e)).unwrap();
        let run = |values: Vec<InventoryEvent>, summary: &InventorySummary| {
            let mut c = SoftwareCandidateCollector::new().unwrap();
            for e in values {
                c.observe(e)
            }
            c.finish(summary)
        };
        let mut drop_root = events.clone();
        drop_root.retain(|e| !matches!(e,InventoryEvent::Entry(row) if row.relative_path=="."));
        assert!(run(drop_root, &summary).is_err());
        let mut gap = events.clone();
        gap.push(InventoryEvent::Coverage(InventoryCoverage {
            relative_path: "app".into(),
            status: CoverageStatus::Gap,
            reason: CoverageReason::ChangedDuringEnumeration,
        }));
        let mut partial = summary.clone();
        partial.gaps += 1;
        partial.scope_complete = false;
        let report = run(gap, &partial).unwrap();
        assert!(!report.inventory_scope_complete);
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(
            report.candidates[0].direct_coverage,
            DirectCoverage::GapOrIncomplete
        );
        assert!(report.candidates[0].observed_gap_in_subtree);
        let mut conflicted = events.clone();
        conflicted.push(InventoryEvent::Entry(InventoryEntry {
            relative_path: "app/run.exe".into(),
            depth: 2,
            kind: EntryKind::LinkOrReparse,
            size_bytes: None,
        }));
        let mut count = summary.clone();
        count.entry_records += 1;
        let r = run(conflicted, &count).unwrap();
        assert!(r.candidates.is_empty());
        assert_eq!(
            r.deferred[0].reason,
            Some(DeferredSoftwareReason::InconsistentEntryEvidence)
        );
        let mut planned = events.clone();
        planned.push(InventoryEvent::Coverage(InventoryCoverage {
            relative_path: "app".into(),
            status: CoverageStatus::PlannedBoundary,
            reason: CoverageReason::ConfiguredDepth,
        }));
        let mut p = summary.clone();
        p.planned_boundaries += 1;
        assert_eq!(
            run(planned, &p).unwrap().deferred[0].reason,
            Some(DeferredSoftwareReason::PlannedUnenteredBoundary)
        );
        let mut no_identity = summary.clone();
        no_identity.root_identity = serde_json::Value::Null;
        assert!(run(events, &no_identity).is_err());
    }
}

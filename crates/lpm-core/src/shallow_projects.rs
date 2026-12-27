//! Pure, positive project-root name evidence from the R4 inventory stream.
//! No catalogue, file access, classification or ownership assertions.
use pandian_recognize_m1_dev::shallow_project_names::{
    ProjectNamePolicy, MANIFEST_AND_ENTRY, MANIFEST_REVIEW, REPOSITORY_AND_ENTRY,
    WORKSPACE_SENTINEL,
};
use pandian_scanner::shallow_inventory::{
    CoverageStatus, EntryKind, InventoryEvent, InventorySummary, DEFAULT_DEPTH,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerKind {
    ManifestName,
    EngineeringFileName,
    WorkspaceFileName,
    EntryName,
    UnverifiedGitDirectory,
    PossibleGitWorktreeFile,
    PythonRequirementsName,
    PythonReadmeName,
    PythonEntryName,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NameEvidence {
    pub relative_path: String,
    pub kind: MarkerKind,
    pub size_bytes: Option<u64>,
    /// The exact relative filename matched by the builtin positive predicate.
    pub matched_name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceState {
    SingleObservedMarkerKind,
    MultipleObservedMarkerKinds,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectCoverage {
    Completed,
    GapOrIncomplete,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectCandidate {
    pub relative_root: String,
    pub evidence: Vec<NameEvidence>,
    pub evidence_state: EvidenceState,
    /// References to the builtin name predicates, NOT complete rule matches.
    pub builtin_name_references: Vec<&'static str>,
    pub independent_project_verified: bool,
    pub direct_coverage: DirectCoverage,
    pub observed_gap_in_subtree: bool,
    /// Lexical nearest candidate ancestor; no relationship/owner asserted.
    pub nested_candidate_ancestor: Option<String>,
    pub possible_embedded_layout_name: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeferredReason {
    NoProjectNameCombination,
    DependencyOrEnvironmentContext,
    PlannedUnenteredBoundary,
    RootNotObservedOrdinaryDirectory,
    InconsistentMarkerEvidence,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DeferredMarkers {
    pub relative_root: String,
    pub evidence: Vec<NameEvidence>,
    pub reason: DeferredReason,
    pub context_evidence_paths: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectCandidateReport {
    pub root_identity: Value,
    pub inventory_scope_complete: bool,
    pub candidates: Vec<ProjectCandidate>,
    pub deferred: Vec<DeferredMarkers>,
}

#[derive(Default)]
struct Markers {
    evidence: BTreeMap<String, BTreeMap<MarkerKind, NameEvidence>>,
    conflict: bool,
}

impl Markers {
    fn add(&mut self, marker: NameEvidence) {
        let same_path = self
            .evidence
            .entry(marker.relative_path.clone())
            .or_default();
        if same_path.keys().any(|kind| *kind != marker.kind)
            || same_path.get(&marker.kind).is_some_and(|e| e != &marker)
        {
            self.conflict = true;
        }
        same_path.insert(marker.kind, marker);
    }
}

/// One collector per one R4 root. Relevant marker groups and directory names
/// only are indexed, not arbitrary file observations. No observation/time cap.
pub struct ProjectCandidateCollector {
    policy: ProjectNamePolicy,
    groups: BTreeMap<String, Markers>,
    // Keep weak clues separate until all three same-directory name roles
    // are observed. Partial weak clues do not alter the original projection.
    python_markers: BTreeMap<String, Markers>,
    directories: BTreeSet<String>,
    completed: BTreeSet<String>,
    gap_paths: BTreeSet<String>,
    planned: BTreeSet<String>,
    environment_markers: BTreeMap<String, BTreeSet<String>>,
    observed_marker_types: BTreeMap<String, EntryKind>,
    conflicted_marker_paths: BTreeSet<String>,
    entries: usize,
    completed_count: usize,
    gap_count: usize,
    planned_count: usize,
    invalid_stream: bool,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(parent, _)| parent)
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn path_owner<'a>(path: &'a str, marker: &str) -> Option<&'a str> {
    if path == marker {
        Some(".")
    } else {
        path.strip_suffix(marker)?.strip_suffix('/')
    }
}

fn valid_relative(path: &str) -> bool {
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

/// The existing strict dependency/environment patterns without generic
/// build, dist or target exclusions. An explicit deeper observation under a
/// known context is retained as deferred marker evidence, not ownership.
fn dependency_context(path: &str) -> bool {
    let mut previous = "";
    for part in path.split('/') {
        if [
            ".git",
            "node_modules",
            ".pnpm",
            ".venv",
            "venv",
            "__pycache__",
        ]
        .iter()
        .any(|v| part.eq_ignore_ascii_case(v))
            || (part.eq_ignore_ascii_case("_npx")
                && ["npm", "npm-cache", ".npm"]
                    .iter()
                    .any(|v| previous.eq_ignore_ascii_case(v)))
        {
            return true;
        }
        previous = part;
    }
    false
}

// Additional environment/cache names apply to the new weak combination
// only. Existing positive manifest/repository projections are not demoted.
fn weak_python_context(path: &str) -> bool {
    path.split('/').any(|part| {
        ["site-packages", "conda-meta", ".cache", "cache"]
            .iter()
            .any(|name| part.eq_ignore_ascii_case(name))
    })
}

fn python_direct_entry(name: &str) -> bool {
    matches!(name, "main.py" | "app.py" | "server.py")
}

fn possible_embedded_layout(path: &str) -> bool {
    let mut resources = false;
    for part in path.split('/') {
        if resources && part.to_ascii_lowercase().ends_with(".asar.unpacked") {
            return true;
        }
        if part.eq_ignore_ascii_case("resources") {
            resources = true;
        }
    }
    false
}

fn contained_in(set: &BTreeSet<String>, path: &str) -> bool {
    let mut at = path;
    loop {
        if set.contains(at) {
            return true;
        }
        if at == "." {
            return false;
        }
        at = parent(at);
    }
}

fn subtree_has(set: &BTreeSet<String>, path: &str) -> bool {
    if set.contains(path) {
        return true;
    }
    if path == "." {
        return !set.is_empty();
    }
    let prefix = format!("{path}/");
    set.range(prefix.clone()..)
        .next()
        .is_some_and(|v| v.starts_with(&prefix))
}

impl ProjectCandidateCollector {
    pub fn new() -> Result<Self, &'static str> {
        Ok(Self {
            policy: ProjectNamePolicy::from_builtin()?,
            groups: BTreeMap::new(),
            python_markers: BTreeMap::new(),
            directories: BTreeSet::new(),
            completed: BTreeSet::new(),
            gap_paths: BTreeSet::new(),
            planned: BTreeSet::new(),
            environment_markers: BTreeMap::new(),
            observed_marker_types: BTreeMap::new(),
            conflicted_marker_paths: BTreeSet::new(),
            entries: 0,
            completed_count: 0,
            gap_count: 0,
            planned_count: 0,
            invalid_stream: false,
        })
    }

    fn marker(
        &mut self,
        owner: &str,
        path: &str,
        kind: MarkerKind,
        size_bytes: Option<u64>,
        matched: &str,
    ) {
        self.groups
            .entry(owner.into())
            .or_default()
            .add(NameEvidence {
                relative_path: path.into(),
                kind,
                size_bytes,
                matched_name: matched.into(),
            });
    }

    pub fn observe(&mut self, event: InventoryEvent) {
        match event {
            InventoryEvent::Entry(row) => {
                self.entries += 1;
                let expected_depth = if row.relative_path == "." {
                    0
                } else {
                    row.relative_path.split('/').count()
                };
                if !valid_relative(&row.relative_path)
                    || expected_depth != usize::from(row.depth)
                    || row.depth > DEFAULT_DEPTH + 1
                    || (row.relative_path == "." && row.kind != EntryKind::Directory)
                    || (row.kind != EntryKind::File && row.size_bytes.is_some())
                {
                    self.invalid_stream = true;
                    return;
                }
                let path = row.relative_path.as_str();
                let base = name(path);
                let owner = parent(path);
                let git_name = if cfg!(windows) {
                    base.eq_ignore_ascii_case(".git")
                } else {
                    base == ".git"
                };
                let python_kind = match base {
                    "requirements.txt" => Some(MarkerKind::PythonRequirementsName),
                    "README.md" => Some(MarkerKind::PythonReadmeName),
                    "web.py" => Some(MarkerKind::PythonEntryName),
                    _ => None,
                };
                let relevant = python_kind.is_some()
                    || git_name
                    || self.policy.is_manifest_name(base)
                    || self.policy.is_engineering_name(base)
                    || base == "go.work"
                    || self
                        .policy
                        .entry_paths()
                        .iter()
                        .any(|relative| path_owner(path, relative).is_some());
                if relevant
                    && self
                        .observed_marker_types
                        .insert(path.into(), row.kind)
                        .is_some_and(|previous| previous != row.kind)
                {
                    self.conflicted_marker_paths.insert(path.into());
                }
                if row.kind == EntryKind::Directory {
                    self.directories.insert(row.relative_path.clone());
                    if path != "." && git_name {
                        self.marker(
                            owner,
                            path,
                            MarkerKind::UnverifiedGitDirectory,
                            None,
                            ".git",
                        );
                    }
                } else if row.kind == EntryKind::File {
                    if let Some(kind) = python_kind {
                        self.python_markers
                            .entry(owner.into())
                            .or_default()
                            .add(NameEvidence {
                                relative_path: path.into(),
                                kind,
                                size_bytes: row.size_bytes,
                                matched_name: base.into(),
                            });
                    }
                    // Existing scanner environment name sentinels are evidence
                    // to defer, not proof of environment identity or ownership.
                    let environment_root = if base == "pyvenv.cfg" {
                        Some(owner)
                    } else {
                        path_owner(path, "conda-meta/history")
                    };
                    if let Some(environment_root) = environment_root {
                        self.environment_markers
                            .entry(environment_root.into())
                            .or_default()
                            .insert(path.into());
                    }
                    if git_name {
                        self.marker(
                            owner,
                            path,
                            MarkerKind::PossibleGitWorktreeFile,
                            row.size_bytes,
                            ".git",
                        );
                    } else if self.policy.is_manifest_name(base) {
                        self.marker(owner, path, MarkerKind::ManifestName, row.size_bytes, base);
                    } else if self.policy.is_engineering_name(base) {
                        self.marker(
                            owner,
                            path,
                            MarkerKind::EngineeringFileName,
                            row.size_bytes,
                            base,
                        );
                    } else if base == "go.work" {
                        // The existing scanner's go_workspace name sentinel.
                        // Do not synthesize its signal or assert workspace members.
                        self.marker(
                            owner,
                            path,
                            MarkerKind::WorkspaceFileName,
                            row.size_bytes,
                            base,
                        );
                    }
                    // Preserve the original exact direct names and the explicit
                    // src/main.rs relative path. Never recursively glob entries.
                    let matching: Vec<String> = self
                        .policy
                        .entry_paths()
                        .iter()
                        .filter(|relative| path_owner(path, relative).is_some())
                        .cloned()
                        .collect();
                    for relative in matching {
                        if let Some(owner) = path_owner(path, &relative) {
                            self.marker(
                                owner,
                                path,
                                MarkerKind::EntryName,
                                row.size_bytes,
                                &relative,
                            );
                        }
                    }
                } // link, special or unknown names are never positive markers.
            }
            InventoryEvent::Coverage(row) => {
                if !valid_relative(&row.relative_path) {
                    self.invalid_stream = true;
                    return;
                }
                match row.status {
                    CoverageStatus::Complete => {
                        self.completed_count += 1;
                        self.completed.insert(row.relative_path);
                    }
                    CoverageStatus::PlannedBoundary => {
                        self.planned_count += 1;
                        self.planned.insert(row.relative_path);
                    }
                    CoverageStatus::Gap => {
                        self.gap_count += 1;
                        self.gap_paths.insert(row.relative_path);
                    }
                }
            }
        }
    }

    pub fn finish(
        mut self,
        summary: &InventorySummary,
    ) -> Result<ProjectCandidateReport, &'static str> {
        if self.invalid_stream
            || !self.directories.contains(".")
            || summary.configured_depth != DEFAULT_DEPTH
            || self.entries != summary.entry_records
            || self.completed_count != summary.directories_completed
            || self.gap_count != summary.gaps
            || self.planned_count != summary.planned_boundaries
            || summary.scope_complete != (summary.gaps == 0)
        {
            return Err("incomplete or inconsistent shallow inventory stream");
        }
        let mut python_combinations = BTreeSet::new();
        for (root, weak) in self.python_markers {
            let weak_evidence: Vec<_> = weak
                .evidence
                .into_values()
                .flat_map(|by_kind| by_kind.into_values())
                .collect();
            let has = |kind| weak_evidence.iter().any(|m| m.kind == kind);
            let old_evidence = self
                .groups
                .get(&root)
                .into_iter()
                .flat_map(|markers| markers.evidence.values())
                .flat_map(|by_kind| by_kind.values());
            let old_entry = old_evidence.clone().any(|m| {
                m.kind == MarkerKind::EntryName
                    && python_direct_entry(&m.matched_name)
                    && parent(&m.relative_path) == root
            });
            let git = old_evidence.clone().any(|m| {
                matches!(
                    m.kind,
                    MarkerKind::UnverifiedGitDirectory | MarkerKind::PossibleGitWorktreeFile
                )
            });
            // Conflicting weak observations cannot promote or downgrade any
            // existing candidate. The unchanged old marker checks still run.
            if weak.conflict
                || weak_evidence
                    .iter()
                    .any(|m| self.conflicted_marker_paths.contains(&m.relative_path))
                || !has(MarkerKind::PythonRequirementsName)
                || !(old_entry || has(MarkerKind::PythonEntryName))
                || !(git || has(MarkerKind::PythonReadmeName))
            {
                continue;
            }
            let group = self.groups.entry(root.clone()).or_default();
            for marker in weak_evidence {
                group.add(marker);
            }
            python_combinations.insert(root);
        }
        let mut candidates = Vec::new();
        let mut deferred = Vec::new();
        for (root, markers) in self.groups {
            let evidence: Vec<_> = markers
                .evidence
                .into_values()
                .flat_map(|by_kind| by_kind.into_values())
                .collect();
            let mut context_evidence_paths = Vec::new();
            let mut at = root.as_str();
            loop {
                if let Some(paths) = self.environment_markers.get(at) {
                    context_evidence_paths.extend(paths.iter().cloned());
                    break;
                }
                if at == "." {
                    break;
                }
                at = parent(at);
            }
            let descriptor = evidence.iter().any(|m| {
                matches!(
                    m.kind,
                    MarkerKind::ManifestName
                        | MarkerKind::EngineeringFileName
                        | MarkerKind::WorkspaceFileName
                )
            });
            let manifest_or_engineering = evidence.iter().any(|m| {
                matches!(
                    m.kind,
                    MarkerKind::ManifestName | MarkerKind::EngineeringFileName
                )
            });
            let entry = evidence.iter().any(|m| m.kind == MarkerKind::EntryName);
            let git = evidence.iter().any(|m| {
                matches!(
                    m.kind,
                    MarkerKind::UnverifiedGitDirectory | MarkerKind::PossibleGitWorktreeFile
                )
            });
            let repo_entry = evidence.iter().any(|m| {
                m.kind == MarkerKind::EntryName
                    && self.policy.is_repository_entry_path(&m.matched_name)
            });
            let legacy_candidate = descriptor || (git && repo_entry);
            let python_combination = python_combinations.contains(&root);
            let why = if !self.directories.contains(&root) {
                Some(DeferredReason::RootNotObservedOrdinaryDirectory)
            } else if contained_in(&self.planned, &root) {
                Some(DeferredReason::PlannedUnenteredBoundary)
            } else if dependency_context(&root)
                || !context_evidence_paths.is_empty()
                || (python_combination && !legacy_candidate && weak_python_context(&root))
            {
                Some(DeferredReason::DependencyOrEnvironmentContext)
            } else if markers.conflict
                || evidence
                    .iter()
                    .any(|m| self.conflicted_marker_paths.contains(&m.relative_path))
            {
                Some(DeferredReason::InconsistentMarkerEvidence)
            } else if !(legacy_candidate || python_combination) {
                Some(DeferredReason::NoProjectNameCombination)
            } else {
                None
            };
            if let Some(reason) = why {
                deferred.push(DeferredMarkers {
                    relative_root: root,
                    evidence,
                    reason,
                    context_evidence_paths,
                });
                continue;
            }
            let mut references = Vec::new();
            if manifest_or_engineering && entry {
                references.push(MANIFEST_AND_ENTRY);
            }
            if evidence.iter().any(|m| {
                m.kind == MarkerKind::ManifestName
                    && self.policy.is_manifest_review_name(&m.matched_name)
            }) {
                references.push(MANIFEST_REVIEW);
            }
            if git && repo_entry {
                references.push(REPOSITORY_AND_ENTRY);
            }
            if evidence
                .iter()
                .any(|m| m.kind == MarkerKind::WorkspaceFileName)
            {
                references.push(WORKSPACE_SENTINEL);
            }
            let kinds = u8::from(descriptor) + u8::from(entry) + u8::from(git);
            candidates.push(ProjectCandidate {
                evidence,
                evidence_state: if python_combination || kinds > 1 {
                    EvidenceState::MultipleObservedMarkerKinds
                } else {
                    EvidenceState::SingleObservedMarkerKind
                },
                builtin_name_references: references,
                independent_project_verified: false,
                direct_coverage: if self.completed.contains(&root)
                    && !self.gap_paths.contains(&root)
                {
                    DirectCoverage::Completed
                } else {
                    DirectCoverage::GapOrIncomplete
                },
                observed_gap_in_subtree: subtree_has(&self.gap_paths, &root),
                nested_candidate_ancestor: None,
                possible_embedded_layout_name: possible_embedded_layout(&root),
                relative_root: root,
            });
        }
        let roots: BTreeSet<_> = candidates.iter().map(|c| c.relative_root.clone()).collect();
        for c in &mut candidates {
            let mut at = c.relative_root.as_str();
            while at != "." {
                at = parent(at);
                if roots.contains(at) {
                    c.nested_candidate_ancestor = Some(at.into());
                    break;
                }
            }
        }
        Ok(ProjectCandidateReport {
            root_identity: summary.root_identity.clone(),
            inventory_scope_complete: summary.scope_complete,
            candidates,
            deferred,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandian_scanner::shallow_inventory::{self, InventoryEntry};
    use std::{fs, path::Path};

    fn file(root: &Path, relative: &str, bytes: &[u8]) {
        let p = root.join(relative);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    fn marker_file(root: &Path, relative: &str) {
        // Deliberately arbitrary inert bytes: this proves name-only evidence,
        // not a parsed valid manifest or a verified runnable source.
        file(root, relative, b"synthetic observed name only");
    }

    fn collect(root: &Path) -> ProjectCandidateReport {
        let mut collector = ProjectCandidateCollector::new().unwrap();
        let summary = shallow_inventory::enumerate(root, |e| collector.observe(e)).unwrap();
        collector.finish(&summary).unwrap()
    }

    fn candidates(report: &ProjectCandidateReport) -> BTreeMap<&str, &ProjectCandidate> {
        report
            .candidates
            .iter()
            .map(|c| (c.relative_root.as_str(), c))
            .collect()
    }

    fn deferred(report: &ProjectCandidateReport) -> BTreeMap<&str, &DeferredMarkers> {
        report
            .deferred
            .iter()
            .map(|c| (c.relative_root.as_str(), c))
            .collect()
    }

    #[test]
    fn r5_actual_root_multiple_manifests_nested_and_depth_boundary() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        for path in [
            "Cargo.toml",
            "package.json",
            "src/main.rs",
            "nested/package.json",
            "nested/index.js",
            "a/b/c/package.json",
            "a/b/c/index.js",
            "a/b/c/src/main.rs",
            "a/b/c/hidden/project.sln",
            "other/README.md",
            "other/app.exe",
            "other/server.js",
        ] {
            marker_file(root, path);
        }
        let report = collect(root);
        let rows = candidates(&report);
        assert!(report.inventory_scope_complete);
        assert_eq!(
            rows.keys().copied().collect::<Vec<_>>(),
            [".", "a/b/c", "nested"]
        );
        let main = rows["."];
        assert_eq!(main.evidence.len(), 3);
        assert_eq!(
            main.evidence_state,
            EvidenceState::MultipleObservedMarkerKinds
        );
        assert!(main.builtin_name_references.contains(&MANIFEST_AND_ENTRY));
        assert_eq!(main.nested_candidate_ancestor, None);
        assert_eq!(
            rows["nested"].nested_candidate_ancestor.as_deref(),
            Some(".")
        );
        assert_eq!(rows["a/b/c"].evidence.len(), 2);
        assert!(rows["a/b/c"]
            .evidence
            .iter()
            .any(|m| m.relative_path == "a/b/c/index.js"));
        assert!(!rows["a/b/c"]
            .evidence
            .iter()
            .any(|m| m.relative_path == "a/b/c/src/main.rs"));
        assert!(!rows.contains_key("a/b/c/hidden"));
        assert!(!rows.contains_key("other"));
        assert_eq!(
            deferred(&report)["other"].reason,
            DeferredReason::NoProjectNameCombination
        );
        for candidate in rows.values() {
            assert!(!candidate.independent_project_verified);
        }
        assert_eq!(
            fs::read(root.join("Cargo.toml")).unwrap(),
            b"synthetic observed name only"
        );
    }

    #[test]
    fn r5_git_markers_are_not_repository_proof_or_worktree_ownership() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir_all(root.join("repo/.git")).unwrap();
        marker_file(root, "repo/main.py");
        file(root, "worktree/.git", b"gitdir: do-not-read-or-follow");
        marker_file(root, "worktree/src/main.rs");
        fs::create_dir_all(root.join("git-only/.git")).unwrap();
        marker_file(root, "plain/main.py");
        marker_file(root, "weak/package.json");
        marker_file(root, "repo/child/go.mod");
        marker_file(root, "workspace/go.work");
        marker_file(root, "engineering/Solution.SLN");
        marker_file(root, "other/README.md");
        marker_file(root, "other/real.exe");
        let report = collect(root);
        let rows = candidates(&report);
        assert_eq!(
            rows.keys().copied().collect::<Vec<_>>(),
            [
                "engineering",
                "repo",
                "repo/child",
                "weak",
                "workspace",
                "worktree"
            ]
        );
        assert!(rows["repo"]
            .evidence
            .iter()
            .any(|e| e.kind == MarkerKind::UnverifiedGitDirectory));
        assert!(rows["repo"]
            .builtin_name_references
            .contains(&REPOSITORY_AND_ENTRY));
        assert!(rows["worktree"]
            .evidence
            .iter()
            .any(|e| e.kind == MarkerKind::PossibleGitWorktreeFile));
        assert!(rows["worktree"]
            .evidence
            .iter()
            .any(|e| e.matched_name == "src/main.rs"));
        assert_eq!(
            rows["repo/child"].nested_candidate_ancestor.as_deref(),
            Some("repo")
        );
        assert_eq!(
            rows["weak"].evidence_state,
            EvidenceState::SingleObservedMarkerKind
        );
        assert!(rows["weak"]
            .builtin_name_references
            .contains(&MANIFEST_REVIEW));
        assert!(rows["workspace"]
            .builtin_name_references
            .contains(&WORKSPACE_SENTINEL));
        assert_eq!(
            rows["engineering"].evidence[0].kind,
            MarkerKind::EngineeringFileName
        );
        assert_eq!(
            deferred(&report)["git-only"].reason,
            DeferredReason::NoProjectNameCombination
        );
        assert_eq!(
            deferred(&report)["plain"].reason,
            DeferredReason::NoProjectNameCombination
        );
        assert!(!deferred(&report).contains_key("other"));
        let dto = serde_json::to_value(&report).unwrap();
        for row in dto["candidates"].as_array().unwrap() {
            assert_eq!(row["independent_project_verified"], false);
            for missing in [
                "owner",
                "git_repo",
                "confidence",
                "deployment",
                "asset_id",
                "entrypoint",
                "requires_confirmation",
            ] {
                assert!(row.get(missing).is_none());
            }
        }
    }

    #[test]
    fn r5_ordinary_project_names_not_globbed_into_dependency_or_environment() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        for path in [
            "node_modules/package/package.json",
            "node_modules/package/index.js",
            "build/package.json",
            "build/index.js",
            "dist/Cargo.toml",
            "dist/src/main.rs",
            "target/go.mod",
            "target/main.go",
            "venv/pkg/package.json",
            "custom_env/pyvenv.cfg",
            "custom_env/package.json",
            "custom_env/index.js",
            "custom_env/nested/go.mod",
            "conda_test/conda-meta/history",
            "conda_test/go.mod",
            "npm-cache/_npx/run/package.json",
            "resources/my.asar.unpacked/project/go.mod",
        ] {
            marker_file(root, path);
        }
        let report = collect(root);
        let rows = candidates(&report);
        let deferred = deferred(&report);
        assert_eq!(
            rows.keys().copied().collect::<Vec<_>>(),
            [
                "build",
                "dist",
                "resources/my.asar.unpacked/project",
                "target"
            ]
        );
        assert!(rows["resources/my.asar.unpacked/project"].possible_embedded_layout_name);
        assert!(!rows.keys().any(|p| p.starts_with("node_modules")));
        assert!(!deferred.keys().any(|p| p.starts_with("node_modules"))); // R4 did not read within.
        for path in [
            "venv/pkg",
            "custom_env",
            "custom_env/nested",
            "conda_test",
            "npm-cache/_npx/run",
        ] {
            assert_eq!(
                deferred[path].reason,
                DeferredReason::DependencyOrEnvironmentContext
            );
        }
        assert_eq!(
            deferred["custom_env/nested"].context_evidence_paths,
            ["custom_env/pyvenv.cfg"]
        );
        assert_eq!(
            deferred["conda_test"].context_evidence_paths,
            ["conda_test/conda-meta/history"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn r5_actual_marker_directory_link_and_name_only_file_do_not_fake_projects() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let outside = t.path().join("outside");
        fs::create_dir_all(root.join("fake/package.json")).unwrap();
        fs::create_dir_all(root.join("linked")).unwrap();
        fs::create_dir(&outside).unwrap();
        marker_file(&outside, "package.json");
        symlink(
            outside.join("package.json"),
            root.join("linked/package.json"),
        )
        .unwrap();
        marker_file(&root, "linked/main.py");
        marker_file(&root, "bad/package.json.backup");
        marker_file(&root, "bad/README.md");
        marker_file(&root, "bad/my.exe");
        marker_file(&root, "candidate/package.json");
        let report = collect(&root);
        let rows = candidates(&report);
        assert_eq!(rows.keys().copied().collect::<Vec<_>>(), ["candidate"]);
        assert_eq!(
            rows["candidate"].evidence_state,
            EvidenceState::SingleObservedMarkerKind
        );
        assert!(!rows["candidate"].independent_project_verified);
        let deferred = deferred(&report);
        assert_eq!(deferred["linked"].evidence.len(), 1);
        assert_eq!(deferred["linked"].evidence[0].kind, MarkerKind::EntryName);
        assert!(!deferred.contains_key("fake"));
        assert!(!deferred.contains_key("bad"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn r5_actual_partial_scope_keeps_known_positive_without_claiming_missing() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        marker_file(root, "known/package.json");
        marker_file(root, "known/index.js");
        marker_file(root, "known/blocked/Cargo.toml");
        marker_file(root, "other/Cargo.toml");
        let blocked = root.join("known/blocked");
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0)).unwrap();
        let denied =
            fs::read_dir(&blocked).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
        let report = collect(root);
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700)).unwrap();
        let rows = candidates(&report);
        assert!(rows.contains_key("known") && rows.contains_key("other"));
        assert!(!rows["known"].independent_project_verified);
        if denied {
            assert!(!report.inventory_scope_complete);
            assert!(rows["known"].observed_gap_in_subtree);
            assert!(!rows.contains_key("known/blocked"));
            assert_eq!(rows["known"].direct_coverage, DirectCoverage::Completed);
            eprintln!("actual permission gap exercised during R4 -> R5 stream");
        } else {
            eprintln!("permission gap not evaluable under current credentials");
        }
        assert_eq!(
            fs::read(blocked.join("Cargo.toml")).unwrap(),
            b"synthetic observed name only"
        );
    }

    #[test]
    fn r5_separate_roots_and_reject_incomplete_stream() {
        let t = tempfile::tempdir().unwrap();
        let first = t.path().join("first");
        let second = t.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        marker_file(&first, "package.json");
        marker_file(&second, "package.json");
        let a = collect(&first);
        let b = collect(&second);
        assert_ne!(a.root_identity, b.root_identity);
        assert_eq!(a.candidates.len(), 1);
        assert_eq!(b.candidates.len(), 1);
        assert_eq!(a.candidates[0].relative_root, ".");
        assert_eq!(b.candidates[0].relative_root, ".");
        let mut events = Vec::new();
        let summary = shallow_inventory::enumerate(&first, |event| events.push(event)).unwrap();
        let mut drop_one = ProjectCandidateCollector::new().unwrap();
        for event in events.iter().take(events.len() - 1) {
            drop_one.observe(event.clone());
        }
        assert!(drop_one.finish(&summary).is_err());
        let mut conflicting = ProjectCandidateCollector::new().unwrap();
        for event in events {
            conflicting.observe(event);
        }
        conflicting.observe(InventoryEvent::Entry(InventoryEntry {
            relative_path: "package.json".into(),
            depth: 1,
            kind: EntryKind::LinkOrReparse,
            size_bytes: None,
        }));
        let mut fake_summary = summary;
        fake_summary.entry_records += 1;
        let report = conflicting.finish(&fake_summary).unwrap();
        assert!(report.candidates.is_empty());
        assert_eq!(
            deferred(&report)["."].reason,
            DeferredReason::InconsistentMarkerEvidence
        );
    }

    #[test]
    fn r5_wide_real_inventory_filters_irrelevant_names_without_candidate_cap() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        for n in 0..650 {
            fs::File::create(root.join(format!("unrelated-{n:04}.txt"))).unwrap();
        }
        marker_file(root, "project/package.json");
        marker_file(root, "project/index.js");
        let report = collect(root);
        let rows = candidates(&report);
        assert_eq!(rows.keys().copied().collect::<Vec<_>>(), ["project"]);
        assert_eq!(rows["project"].evidence.len(), 2);
        assert!(report.deferred.is_empty());
    }

    #[test]
    fn r12_python_names_require_three_roles_in_the_same_direct_directory() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        for path in [
            "web/requirements.txt",
            "web/web.py",
            "web/README.md",
            "git/requirements.txt",
            "git/web.py",
            "git/.git",
            "normal/requirements.txt",
            "normal/main.py",
            "normal/README.md",
            "app/requirements.txt",
            "app/app.py",
            "app/README.md",
            "server/requirements.txt",
            "server/server.py",
            "server/README.md",
            "strong/pyproject.toml",
            "strong/requirements.txt",
            "strong/web.py",
            "strong/README.md",
            "missing-entry/requirements.txt",
            "missing-entry/README.md",
            "missing-entry/random.py",
            "missing-context/requirements.txt",
            "missing-context/web.py",
            "missing-req/web.py",
            "missing-req/README.md",
            "split/requirements.txt",
            "split/web.py",
            "split/sub/README.md",
            "cache/requirements.txt",
            "cache/web.py",
            "cache/README.md",
            "venv-root/pyvenv.cfg",
            "venv-root/project/requirements.txt",
            "venv-root/project/web.py",
            "venv-root/project/README.md",
            "a/b/c/requirements.txt",
            "a/b/c/web.py",
            "a/b/c/README.md",
            "a/b/c/deep/requirements.txt",
            "a/b/c/deep/web.py",
            "a/b/c/deep/README.md",
        ] {
            marker_file(root, path);
        }
        fs::create_dir_all(root.join("git-dir/.git")).unwrap();
        marker_file(root, "git-dir/requirements.txt");
        marker_file(root, "git-dir/web.py");
        let report = collect(root);
        let rows = candidates(&report);
        assert_eq!(
            rows.keys().copied().collect::<Vec<_>>(),
            ["a/b/c", "app", "git", "git-dir", "normal", "server", "strong", "web"]
        );
        for row in rows.values() {
            assert!(!row.independent_project_verified);
            assert_eq!(
                row.evidence_state,
                EvidenceState::MultipleObservedMarkerKinds
            );
            assert!(row
                .evidence
                .iter()
                .any(|m| m.kind == MarkerKind::PythonRequirementsName));
        }
        assert!(rows["web"].builtin_name_references.is_empty());
        assert!(rows["normal"]
            .evidence
            .iter()
            .any(|m| m.kind == MarkerKind::EntryName));
        assert!(rows["strong"]
            .builtin_name_references
            .contains(&MANIFEST_REVIEW));
        assert!(!rows["strong"]
            .builtin_name_references
            .contains(&MANIFEST_AND_ENTRY));
        assert_eq!(rows["git"].evidence.len(), 3);
        assert_eq!(rows["git-dir"].evidence.len(), 3);
        assert_eq!(
            deferred(&report)["cache"].reason,
            DeferredReason::DependencyOrEnvironmentContext
        );
        assert_eq!(
            deferred(&report)["venv-root/project"].reason,
            DeferredReason::DependencyOrEnvironmentContext
        );
        assert_eq!(rows["a/b/c"].direct_coverage, DirectCoverage::Completed);
    }

    #[cfg(unix)]
    #[test]
    fn r12_weak_python_names_ignore_linked_or_directory_markers_and_keep_old_strong_projection() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let outside = t.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        marker_file(&outside, "requirements.txt");
        marker_file(&root, "linked/web.py");
        marker_file(&root, "linked/README.md");
        symlink(
            outside.join("requirements.txt"),
            root.join("linked/requirements.txt"),
        )
        .unwrap();
        marker_file(&root, "dir-req/web.py");
        marker_file(&root, "dir-req/README.md");
        fs::create_dir(root.join("dir-req/requirements.txt")).unwrap();
        marker_file(&root, "strong/package.json");
        marker_file(&root, "strong/web.py");
        marker_file(&root, "strong/README.md");
        let mut events = Vec::new();
        let mut summary = shallow_inventory::enumerate(&root, |event| events.push(event)).unwrap();
        let mut collector = ProjectCandidateCollector::new().unwrap();
        for event in events {
            collector.observe(event);
        }
        collector.observe(InventoryEvent::Entry(InventoryEntry {
            relative_path: "strong/requirements.txt".into(),
            depth: 2,
            kind: EntryKind::File,
            size_bytes: Some(1),
        }));
        collector.observe(InventoryEvent::Entry(InventoryEntry {
            relative_path: "strong/requirements.txt".into(),
            depth: 2,
            kind: EntryKind::LinkOrReparse,
            size_bytes: None,
        }));
        summary.entry_records += 2;
        let report = collector.finish(&summary).unwrap();
        let rows = candidates(&report);
        assert_eq!(rows.keys().copied().collect::<Vec<_>>(), ["strong"]);
        assert_eq!(rows["strong"].evidence.len(), 1);
        assert_eq!(rows["strong"].evidence[0].kind, MarkerKind::ManifestName);
    }

    #[test]
    fn r12_full_python_combination_context_defers_executable_without_claiming_ownership() {
        use crate::shallow_software::SoftwareCandidateCollector;
        let t = tempfile::tempdir().unwrap();
        for path in [
            "python/requirements.txt",
            "python/web.py",
            "python/README.md",
            "python/bin/executable.exe",
            "plain/requirements.txt",
            "plain/executable.exe",
        ] {
            marker_file(t.path(), path);
        }
        let mut collector = SoftwareCandidateCollector::new().unwrap();
        let summary = shallow_inventory::enumerate(t.path(), |e| collector.observe(e)).unwrap();
        let (projects, software) = collector.finish_with_projects(&summary).unwrap();
        assert_eq!(projects.candidates.len(), 1);
        assert_eq!(software.candidates.len(), 1);
        assert_eq!(software.candidates[0].relative_root, "plain");
        assert_eq!(software.deferred.len(), 1);
        assert_eq!(software.deferred[0].relative_root, "python/bin");
        assert_eq!(
            software.deferred[0].context_evidence_paths,
            ["python/requirements.txt"]
        );
        assert!(!software.deferred[0].ownership_verified);
    }
}

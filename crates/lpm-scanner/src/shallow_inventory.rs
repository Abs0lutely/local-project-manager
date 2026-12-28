//! First-pass shallow filesystem facts, distinct from content analysis and
//! catalogue publication. Reuses the existing pinned directory access.
use super::{
    errkind, join, pathish,
    pinned::{self, Dir},
};
use serde_json::Value;
use std::{fs, io, path::Path, sync::atomic::{AtomicU64,Ordering}};

pub const DEFAULT_DEPTH: u8 = 3;

// One ordinary batch, shared by its worker and independently dispatched stop.
// A stop and start of an already-complete atomic commit are linearized by CAS.
// In-flight OS calls cannot be forcibly interrupted, but no next entry or
// subsequent proof is started once the request is observed.
#[derive(Debug)]
pub struct ScanCancellation { state: AtomicU64, stop_at:AtomicU64 }
impl Default for ScanCancellation{fn default()->Self{Self{state:AtomicU64::new(0),stop_at:AtomicU64::new(u64::MAX)}}}
const STOP:u64=1<<63;
const COMMIT:u64=1<<62;
const COUNT:u64=COMMIT-1;
impl ScanCancellation {
    /// Returns whether an atomic commit was already permitted at the time of
    /// the stop request. The caller still waits for the worker's real receipt.
    pub fn request_stop(&self) -> bool {
        let prior=self.state.fetch_or(STOP,Ordering::AcqRel);
        if prior&STOP==0{self.stop_at.store(prior&COUNT,Ordering::Release);}
        prior&COMMIT!=0
    }
    fn record_entry(&self){self.state.fetch_add(1,Ordering::AcqRel);}
    pub fn enumerated(&self)->u64{self.state.load(Ordering::Acquire)&COUNT}
    pub fn stop_entries(&self)->Option<u64>{let n=self.stop_at.load(Ordering::Acquire);(n!=u64::MAX).then_some(n)}
    pub fn is_requested(&self)->bool{self.state.load(Ordering::Acquire)&STOP!=0}
    pub fn checkpoint(&self)->io::Result<()>{
        if self.is_requested(){Err(io::Error::new(io::ErrorKind::Interrupted,"ordinary scan canceled"))}else{Ok(())}
    }
    pub fn begin_atomic_commit(&self)->io::Result<ScanCommit<'_>>{
        let old=self.state.load(Ordering::Acquire);
        // Enumeration happens only on this worker. The count stays stable
        // during final commit arbitration unless a stop changes the flag.
        if old&(STOP|COMMIT)!=0{return Err(io::Error::new(io::ErrorKind::Interrupted,"ordinary scan commit not permitted"))}
        self.state.compare_exchange(old,old|COMMIT,Ordering::AcqRel,Ordering::Acquire)
            .map(|_|ScanCommit(self))
            .map_err(|_|io::Error::new(io::ErrorKind::Interrupted,"ordinary scan commit not permitted"))
    }
}
pub struct ScanCommit<'a>(&'a ScanCancellation);
impl Drop for ScanCommit<'_>{
    fn drop(&mut self){self.0.state.fetch_and(!COMMIT,Ordering::AcqRel);}
}


#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    Directory,
    File,
    LinkOrReparse,
    Other,
    Unknown,
}

/// An observed name, not a classified project. Path depth counts components:
/// the root is ".", depth 0; direct files of a depth-3 directory have depth 4.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InventoryEntry {
    pub relative_path: String,
    pub depth: u8,
    pub kind: EntryKind,
    pub size_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoverageStatus {
    Complete,
    PlannedBoundary,
    Gap,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoverageReason {
    DirectoryEnumerated,
    ConfiguredDepth,
    DependencyBoundary,
    SystemBoundary,
    LinkOrReparse,
    SpecialEntry,
    CrossVolume,
    AncestorCycle,
    UnrepresentableName,
    ChangedDuringEnumeration,
    IdentityUnavailable,
    EntryChangedOrUnsafe,
    PermissionDenied,
    Missing,
    OfflineOrNonlocal,
    UnsupportedPlatform,
    Io,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InventoryCoverage {
    pub relative_path: String,
    pub status: CoverageStatus,
    pub reason: CoverageReason,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InventoryEvent {
    Entry(InventoryEntry),
    Coverage(InventoryCoverage),
}

/// Completion describes only this explicitly bounded scope, not the whole
/// volume, a globally atomic snapshot, or a completed recognition pass.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InventorySummary {
    pub configured_depth: u8,
    pub root_identity: Value,
    pub entries_enumerated: usize,
    pub entry_records: usize,
    pub directories_completed: usize,
    pub planned_boundaries: usize,
    pub gaps: usize,
    pub scope_complete: bool,
}

type DirectoryWitness<'a> = &'a mut dyn FnMut(&str, &Value);

struct Walk<'a, F> {
    witness: Option<DirectoryWitness<'a>>,
    stop: Option<&'a ScanCancellation>,
    emit: F,
    summary: InventorySummary,
    volume_instance: String,
    ancestors: Vec<Value>,
    root_is_volume_root: bool,
}

impl<F: FnMut(InventoryEvent)> Walk<'_, F> {
    fn entry(&mut self, path: &str, depth: u8, kind: EntryKind, size_bytes: Option<u64>) {
        self.summary.entry_records += 1;
        (self.emit)(InventoryEvent::Entry(InventoryEntry {
            relative_path: path.into(),
            depth,
            kind,
            size_bytes,
        }));
    }

    fn coverage(&mut self, path: &str, status: CoverageStatus, reason: CoverageReason) {
        match status {
            CoverageStatus::Complete => self.summary.directories_completed += 1,
            CoverageStatus::PlannedBoundary => self.summary.planned_boundaries += 1,
            CoverageStatus::Gap => {
                self.summary.gaps += 1;
                self.summary.scope_complete = false;
            }
        }
        (self.emit)(InventoryEvent::Coverage(InventoryCoverage {
            relative_path: path.into(),
            status,
            reason,
        }));
    }

    fn gap(&mut self, path: &str, reason: CoverageReason) {
        self.coverage(path, CoverageStatus::Gap, reason);
    }

    fn boundary(&mut self, path: &str, reason: CoverageReason) {
        self.coverage(path, CoverageStatus::PlannedBoundary, reason);
    }

    fn check(&self)->io::Result<()>{self.stop.map_or(Ok(()),ScanCancellation::checkpoint)}

    fn directory(&mut self, base: &Dir, relative: &str, depth: u8) -> io::Result<()> {
        self.check()?;
        let before = match base.stable_stamp() {
            Ok(stamp) => Some(stamp),
            Err(e) => {
                self.gap(relative, io_reason(&e));
                None
            }
        };
        self.check()?;
        let mut listing = match fs::read_dir(base.access()) {
            Ok(listing) => listing,
            Err(e) => {
                self.gap(relative, io_reason(&e));
                return Ok(());
            }
        };
        let mut direct_complete = before.is_some();
        loop {
            self.check()?;
            let Some(got)=listing.next() else {break};
            self.summary.entries_enumerated += 1;
            if let Some(stop)=self.stop{stop.record_entry();}
            self.check()?;
            let entry = match got {
                Ok(entry) => entry,
                Err(e) => {
                    direct_complete = false;
                    self.gap(relative, io_reason(&e));
                    continue;
                }
            };
            let native = entry.file_name();
            let Some(name) = native.to_str().filter(|name| pathish(name)) else {
                direct_complete = false;
                self.gap(relative, CoverageReason::UnrepresentableName);
                continue;
            };
            let path = join(relative, name);
            let child_depth = depth + 1;
            // DirEntry::metadata does not follow symbolic links. No regular
            // file handle is opened and no payload bytes are read.
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(e) => {
                    direct_complete = false;
                    self.entry(&path, child_depth, EntryKind::Unknown, None);
                    self.gap(&path, io_reason(&e));
                    continue;
                }
            };
            self.check()?;
            if pinned::is_link(&meta) {
                self.entry(&path, child_depth, EntryKind::LinkOrReparse, None);
                self.boundary(&path, CoverageReason::LinkOrReparse);
            } else if meta.is_file() {
                self.entry(&path, child_depth, EntryKind::File, Some(meta.len()));
            } else if meta.is_dir() {
                self.entry(&path, child_depth, EntryKind::Directory, None);
                if child_depth > DEFAULT_DEPTH {
                    self.boundary(&path, CoverageReason::ConfiguredDepth);
                    continue;
                }
                if let Some(reason) =
                    planned_pruning(&path, name, self.root_is_volume_root, cfg!(windows))
                {
                    self.boundary(&path, reason);
                    continue;
                }
                self.check()?;
                let child = match base.child(name) {
                    Ok(child) => child,
                    Err(e) => {
                        self.gap(&path, io_reason(&e));
                        continue;
                    }
                };
                let Some(identity) = child.identity() else {
                    self.gap(&path, CoverageReason::IdentityUnavailable);
                    continue;
                };
                #[cfg(target_os = "linux")]
                if pinned::linux_identity(&meta).as_ref() != Some(&identity) {
                    self.gap(&path, CoverageReason::ChangedDuringEnumeration);
                    continue;
                }
                let instance = child.volume_instance();
                if instance.is_none() {
                    self.gap(&path, CoverageReason::IdentityUnavailable);
                    continue;
                }
                if identity["volume_id"] != self.summary.root_identity["volume_id"]
                    || instance.as_deref() != Some(&self.volume_instance)
                {
                    self.boundary(&path, CoverageReason::CrossVolume);
                    continue;
                }
                if self.ancestors.contains(&identity) {
                    self.boundary(&path, CoverageReason::AncestorCycle);
                    continue;
                }
                self.ancestors.push(identity);
                let result=self.directory(&child, &path, child_depth);
                self.ancestors.pop();
                result?;
            } else {
                self.entry(&path, child_depth, EntryKind::Other, None);
                self.boundary(&path, CoverageReason::SpecialEntry);
            }
        }
        self.check()?;
        if let Some(before) = before {
            match base.stable_stamp() {
                Ok(after) if after == before => {}
                Ok(_) => {
                    self.gap(relative, CoverageReason::ChangedDuringEnumeration);
                    direct_complete = false;
                }
                Err(e) => {
                    self.gap(relative, io_reason(&e));
                    direct_complete = false;
                }
            }
        }
        self.check()?;
        if direct_complete {
            if let Some(witness) = &mut self.witness {
                if let Some(identity) = self.ancestors.last() { witness(relative, identity); }
            }
            self.coverage(
                relative,
                CoverageStatus::Complete,
                CoverageReason::DirectoryEnumerated,
            );
        }
        self.check()
    }
}

fn io_reason(e: &io::Error) -> CoverageReason {
    if e.kind() == io::ErrorKind::InvalidData {
        return CoverageReason::EntryChangedOrUnsafe;
    }
    match errkind(e) {
        "permission_denied" => CoverageReason::PermissionDenied,
        "missing" => CoverageReason::Missing,
        "offline_or_nonlocal" => CoverageReason::OfflineOrNonlocal,
        "unsafe_path" => CoverageReason::EntryChangedOrUnsafe,
        "unsupported_platform" => CoverageReason::UnsupportedPlatform,
        _ => CoverageReason::Io,
    }
}

/// Narrow, name-only planned traversal exclusions. A boundary is retained as
/// an observed directory, not deemed worthless or attached to another project.
/// Generic build/dist/target names are deliberately not pruned.
fn planned_pruning(
    relative: &str,
    name: &str,
    volume_root: bool,
    windows: bool,
) -> Option<CoverageReason> {
    let matches_name = |s: &str| {
        if windows {
            name.eq_ignore_ascii_case(s)
        } else {
            name == s
        }
    };
    if [".git", "node_modules", ".pnpm", ".venv", "__pycache__"]
        .iter()
        .any(|s| matches_name(s))
    {
        return Some(CoverageReason::DependencyBoundary);
    }
    if windows
        && volume_root
        && ((!relative.contains('/')
            && ["$Recycle.Bin", "System Volume Information"]
                .iter()
                .any(|s| matches_name(s)))
            || relative.eq_ignore_ascii_case("Windows/WinSxS"))
    {
        return Some(CoverageReason::SystemBoundary);
    }
    None
}

/// Synchronously stream facts for one explicitly selected root. Invalid or
/// unavailable roots return an I/O error before emitting any event; callers
/// can invoke each root independently. Filesystem order is intentionally not
/// sorted or chunk-capped. Only directory depth is bounded, not entry count or
/// elapsed time. This is the metadata primitive, not a UI scan job.
pub fn enumerate(root: &Path, emit: impl FnMut(InventoryEvent)) -> io::Result<InventorySummary> {
    enumerate_inner(root, None, emit, None, None)
}

/// Optional qualification-host guard; checked on the established root before
/// emitting even the root entry. Existing unguarded enumeration is unchanged.
pub fn enumerate_expected_root(
    root: &Path,
    expected_identity: &Value,
    expected_volume_instance: &str,
    emit: impl FnMut(InventoryEvent),
) -> io::Result<InventorySummary> {
    enumerate_inner(
        root,
        Some((expected_identity, expected_volume_instance)),
        emit,
        None,
        None,
    )
}

/// Internal-evidence variant of the same walk, yielding the identity of a
/// directly completed directory from its already pinned handle.
pub fn enumerate_expected_root_with_witness(
    root: &Path,
    expected_identity: &Value,
    expected_volume_instance: &str,
    emit: impl FnMut(InventoryEvent),
    witness: DirectoryWitness<'_>,
) -> io::Result<InventorySummary> {
    enumerate_inner(root, Some((expected_identity, expected_volume_instance)), emit, Some(witness), None)
}

/// Ordinary stop-aware walk. A canceled observation never returns a summary.
pub fn enumerate_expected_root_stoppable<'a>(
    root:&Path, expected_identity:&Value, expected_volume_instance:&str,
    emit:impl FnMut(InventoryEvent), witness:DirectoryWitness<'a>, stop:&'a ScanCancellation,
)->io::Result<InventorySummary>{
    enumerate_inner(root,Some((expected_identity,expected_volume_instance)),emit,Some(witness),Some(stop))
}

#[cfg(test)]
fn enumerate_stoppable(root:&Path,emit:impl FnMut(InventoryEvent),stop:&ScanCancellation)->io::Result<InventorySummary>{
    enumerate_inner(root,None,emit,None,Some(stop))
}

fn enumerate_inner<'a>(
    root: &Path,
    expected: Option<(&Value, &str)>,
    emit: impl FnMut(InventoryEvent),
    witness: Option<DirectoryWitness<'a>>,
    stop: Option<&'a ScanCancellation>,
) -> io::Result<InventorySummary> {
    if let Some(stop)=stop{stop.checkpoint()?;}
    let pinned_root = Dir::chain(root)?;
    let root_dir = pinned_root
        .last()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing pinned root"))?;
    #[cfg(target_os = "linux")]
    if !root_dir.simulation_local() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "root is not a supported local filesystem",
        ));
    }
    let root_identity = root_dir
        .identity()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "root identity unavailable"))?;
    let volume_instance = root_dir.volume_instance().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "root volume instance unavailable",
        )
    })?;
    if let Some((identity, instance)) = expected {
        if &root_identity != identity || !volume_instance.eq_ignore_ascii_case(instance) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "selected root identity changed before shallow enumeration",
            ));
        }
    }
    let mut walker = Walk {
        witness,
        stop,
        emit,
        summary: InventorySummary {
            configured_depth: DEFAULT_DEPTH,
            root_identity: root_identity.clone(),
            entries_enumerated: 0,
            entry_records: 0,
            directories_completed: 0,
            planned_boundaries: 0,
            gaps: 0,
            scope_complete: true,
        },
        volume_instance,
        ancestors: vec![root_identity],
        root_is_volume_root: root.parent().is_none(),
    };
    walker.check()?;
    walker.entry(".", 0, EntryKind::Directory, None);
    walker.directory(root_dir, ".", 0)?;
    walker.check()?;
    Ok(walker.summary)
}

#[cfg(test)]
mod stop_tests{
    use super::*;
    #[test]
    fn stop_before_and_during_real_wide_enumeration_never_publishes_half_directory(){
        let t=tempfile::tempdir().unwrap();
        for i in 0..768{fs::write(t.path().join(format!("item-{i:04}.txt")),b"synthetic").unwrap();}
        let pre=ScanCancellation::default();pre.request_stop();
        let mut events=0;
        assert_eq!(enumerate_stoppable(t.path(), |_|events+=1,&pre).unwrap_err().kind(),io::ErrorKind::Interrupted);
        assert_eq!(events,0);
        let stop=ScanCancellation::default();
        let mut seen=0;let mut after=0;let mut root_completed=false;
        let e=enumerate_stoppable(t.path(),|event|{
            if let InventoryEvent::Entry(entry)=event{
                if entry.relative_path!="."{
                    if stop.is_requested(){after+=1;}
                    seen+=1;
                    if seen==500{assert!(!stop.request_stop());}
                }
            }else if let InventoryEvent::Coverage(row)=event{
                if row.relative_path=="."&&row.status==CoverageStatus::Complete{root_completed=true;}
            }
        },&stop).unwrap_err();
        assert_eq!(e.kind(),io::ErrorKind::Interrupted);assert_eq!(seen,500);
        assert!(after<=64);assert!(!root_completed);
        assert_eq!(stop.stop_entries(),Some(500));assert!(stop.enumerated()-stop.stop_entries().unwrap()<=64);
        // All pinned iterators/handles have unwound; subsequent normal walk
        // sees all entries and can complete independently.
        let next=enumerate(t.path(),|_|{}).unwrap();
        assert_eq!(next.entries_enumerated,768);assert!(next.scope_complete);
        eprintln!("controlled real wide directory: stop at 500, additional emitted {after}, no half directory, restart {}",next.entries_enumerated);
    }
    #[test]
    fn stop_and_atomic_commit_permission_are_linearized(){
        let stop=ScanCancellation::default();
        let permit=stop.begin_atomic_commit().unwrap();
        assert!(stop.request_stop());assert!(stop.is_requested());
        drop(permit);assert!(stop.begin_atomic_commit().is_err());
        let other=ScanCancellation::default();assert!(!other.request_stop());assert!(other.begin_atomic_commit().is_err());
        let fresh=ScanCancellation::default();drop(fresh.begin_atomic_commit().unwrap());assert!(!fresh.request_stop());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, path::PathBuf};

    fn tree(root: &Path, folders: &[&str], files: &[(&str, &[u8])]) {
        for p in folders {
            fs::create_dir_all(root.join(p)).unwrap();
        }
        for (p, bytes) in files {
            let path = root.join(p);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    fn collect(root: &Path) -> (InventorySummary, Vec<InventoryEvent>) {
        let mut events = Vec::new();
        let result = enumerate(root, |e| events.push(e)).unwrap();
        (result, events)
    }

    fn entries(events: &[InventoryEvent]) -> BTreeMap<&str, &InventoryEntry> {
        events
            .iter()
            .filter_map(|e| match e {
                InventoryEvent::Entry(entry) => Some((entry.relative_path.as_str(), entry)),
                _ => None,
            })
            .collect()
    }

    fn has_coverage(
        events: &[InventoryEvent],
        path: &str,
        status: CoverageStatus,
        reason: CoverageReason,
    ) -> bool {
        events.iter().any(|e| matches!(e, InventoryEvent::Coverage(c) if c.relative_path==path && c.status==status && c.reason==reason))
    }

    #[test]
    fn r4_depth_frontier_preserves_boundary_files_and_same_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        tree(
            root,
            &["a/b/c/d/e", "empty", "另一个"],
            &[
                ("root.txt", b"root"),
                ("a/same.txt", b"a"),
                ("另一个/same.txt", b"z"),
                ("a/b/file.txt", b"b"),
                ("a/b/c/boundary.exe", b"not executable"),
                ("a/b/c/README.md", b"boundary text not read"),
                ("a/b/c/d/not-seen.txt", b"no"),
            ],
        );
        let (summary, ev) = collect(root);
        let rows = entries(&ev);
        assert!(summary.scope_complete);
        assert_eq!(summary.configured_depth, DEFAULT_DEPTH);
        assert_eq!(summary.gaps, 0);
        assert_eq!(rows["."].depth, 0);
        assert_eq!(rows["root.txt"].depth, 1);
        assert_eq!(rows["a/b/c/boundary.exe"].depth, 4);
        assert_eq!(rows["a/b/c/boundary.exe"].kind, EntryKind::File);
        assert_eq!(rows["a/b/c/boundary.exe"].size_bytes, Some(14));
        assert_eq!(rows["a/b/c/README.md"].depth, 4);
        assert_eq!(rows["a/b/c/d"].kind, EntryKind::Directory);
        assert_eq!(rows["a/b/c/d"].depth, 4);
        assert!(!rows.contains_key("a/b/c/d/not-seen.txt"));
        assert!(!rows.contains_key("a/b/c/d/e"));
        assert!(rows.contains_key("a/same.txt") && rows.contains_key("另一个/same.txt"));
        assert!(has_coverage(
            &ev,
            "a/b/c/d",
            CoverageStatus::PlannedBoundary,
            CoverageReason::ConfiguredDepth
        ));
        assert!(has_coverage(
            &ev,
            "empty",
            CoverageStatus::Complete,
            CoverageReason::DirectoryEnumerated
        ));
        assert_eq!(summary.entry_records, rows.len());
        assert_eq!(summary.entries_enumerated, rows.len() - 1);
        assert_eq!(summary.planned_boundaries, 1);
        assert_eq!(summary.directories_completed, 6);
        assert_eq!(
            fs::read(root.join("a/b/c/boundary.exe")).unwrap(),
            b"not executable"
        );
    }

    #[test]
    fn r4_precise_dependency_boundaries_not_generic_project_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dependency = [".git", "node_modules", ".pnpm", ".venv", "__pycache__"];
        for dir in dependency {
            tree(
                root,
                &[dir],
                &[(&format!("{dir}/must-not-read.txt"), b"test fixture content")],
            );
        }
        for name in [
            "build",
            "dist",
            "target",
            "node_modules_backup",
            "System Volume Information",
            "$Recycle.Bin",
        ] {
            tree(
                root,
                &[name],
                &[(&format!("{name}/README.md"), b"ordinary user project")],
            );
        }
        tree(
            root,
            &["Windows/WinSxS"],
            &[("Windows/WinSxS/data.txt", b"not at drive root")],
        );
        fs::write(root.join("node_modules.txt"), b"ordinary file").unwrap();
        let (summary, ev) = collect(root);
        let rows = entries(&ev);
        for dir in dependency {
            assert_eq!(rows[dir].kind, EntryKind::Directory);
            assert!(!rows.contains_key(format!("{dir}/must-not-read.txt").as_str()));
            assert!(has_coverage(
                &ev,
                dir,
                CoverageStatus::PlannedBoundary,
                CoverageReason::DependencyBoundary
            ));
        }
        for name in [
            "build",
            "dist",
            "target",
            "node_modules_backup",
            "System Volume Information",
            "$Recycle.Bin",
            "Windows/WinSxS",
        ] {
            let f = if name == "Windows/WinSxS" {
                "data.txt"
            } else {
                "README.md"
            };
            assert!(
                rows.contains_key(format!("{name}/{f}").as_str()),
                "{name} incorrectly pruned"
            );
        }
        assert!(rows.contains_key("node_modules.txt"));
        assert!(summary.scope_complete);
        assert_eq!(summary.planned_boundaries, 5);
        let (explicit, more) = collect(&root.join("node_modules"));
        assert!(explicit.scope_complete);
        assert!(entries(&more).contains_key("must-not-read.txt"));
        // Pure policy tests for actual-volume-root Windows position only;
        // no Windows volume is accessed by this synthetic test.
        for (path, name) in [
            ("$Recycle.Bin", "$Recycle.Bin"),
            ("System Volume Information", "System Volume Information"),
            ("Windows/WinSxS", "WinSxS"),
        ] {
            assert_eq!(
                planned_pruning(path, name, true, true),
                Some(CoverageReason::SystemBoundary)
            );
            assert_eq!(planned_pruning(path, name, false, true), None);
            assert_eq!(planned_pruning(path, name, true, false), None);
        }
        assert_eq!(
            planned_pruning("projects/$Recycle.Bin", "$Recycle.Bin", true, true),
            None
        );
        assert_eq!(
            planned_pruning("x/Windows/WinSxS", "WinSxS", true, true),
            None
        );
        assert_eq!(
            planned_pruning("NODE_MODULES", "NODE_MODULES", true, true),
            Some(CoverageReason::DependencyBoundary)
        );
        assert_eq!(
            planned_pruning("NODE_MODULES", "NODE_MODULES", true, false),
            None
        );
    }

    #[test]
    fn r4_wide_root_has_no_legacy_entry_cutoff_and_streams() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        const COUNT: usize = 20_025;
        for n in 0..COUNT {
            fs::File::create(root.join(format!("metadata-{n:05}.txt"))).unwrap();
        }
        let mut files = 0;
        let mut high = false;
        let summary = enumerate(root, |event| {
            if let InventoryEvent::Entry(row) = event {
                if row.kind == EntryKind::File {
                    files += 1;
                    high |= row.relative_path == "metadata-20024.txt";
                    assert_eq!(row.size_bytes, Some(0));
                }
            }
        })
        .unwrap();
        assert!(high && summary.scope_complete);
        assert_eq!(files, COUNT);
        assert_eq!(summary.entries_enumerated, COUNT);
        assert_eq!(summary.entry_records, COUNT + 1);
        assert_eq!(summary.directories_completed, 1);
        assert_eq!(summary.gaps, 0);
    }

    #[test]
    fn r4_empty_invalid_root_and_independent_multiple_roots() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("a");
        let second = temp.path().join("b");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let (empty, events) = collect(&first);
        assert!(empty.scope_complete);
        assert_eq!(empty.entries_enumerated, 0);
        assert_eq!(empty.entry_records, 1);
        assert_eq!(empty.directories_completed, 1);
        assert!(entries(&events).contains_key("."));
        for bad in [PathBuf::from("relative"), temp.path().join("missing")] {
            let mut emitted = 0;
            assert!(enumerate(&bad, |_| emitted += 1).is_err());
            assert_eq!(emitted, 0);
            if bad.is_absolute() {
                assert!(!bad.exists());
            }
        }
        tree(&first, &[], &[("one.txt", b"a")]);
        tree(&second, &[], &[("two.txt", b"bbb")]);
        let mut emitted = 0;
        assert!(enumerate(&first.join("one.txt"), |_| emitted += 1).is_err());
        assert_eq!(emitted, 0);
        let (a, ea) = collect(&first);
        let (b, eb) = collect(&second);
        assert!(a.scope_complete && b.scope_complete);
        assert_ne!(a.root_identity, b.root_identity);
        assert!(entries(&ea).contains_key("one.txt"));
        assert!(!entries(&ea).contains_key("two.txt"));
        assert!(entries(&eb).contains_key("two.txt"));
        assert!(!entries(&eb).contains_key("one.txt"));
        assert_eq!(fs::read(first.join("one.txt")).unwrap(), b"a");
        assert_eq!(fs::read(second.join("two.txt")).unwrap(), b"bbb");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn r4_links_external_cycle_fifo_and_non_utf8_do_not_traverse() {
        use std::os::unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::symlink,
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("root");
        let outside = temp.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        tree(&outside, &[], &[("outside-only.txt", b"never read")]);
        tree(&root, &[], &[("ordinary.txt", b"inside")]);
        symlink(&outside, root.join("outside-link")).unwrap();
        symlink(&root, root.join("cycle")).unwrap();
        symlink(outside.join("outside-only.txt"), root.join("file-link")).unwrap();
        let fifo = root.join("fifo");
        let c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let invalid = root.join(std::ffi::OsString::from_vec(vec![b'x', 0xff]));
        fs::write(&invalid, b"not representable").unwrap();
        let (summary, ev) = collect(&root);
        let rows = entries(&ev);
        for name in ["outside-link", "cycle", "file-link"] {
            assert_eq!(rows[name].kind, EntryKind::LinkOrReparse);
            assert!(has_coverage(
                &ev,
                name,
                CoverageStatus::PlannedBoundary,
                CoverageReason::LinkOrReparse
            ));
        }
        assert_eq!(rows["fifo"].kind, EntryKind::Other);
        assert!(has_coverage(
            &ev,
            "fifo",
            CoverageStatus::PlannedBoundary,
            CoverageReason::SpecialEntry
        ));
        assert!(rows.contains_key("ordinary.txt"));
        assert!(!rows
            .keys()
            .any(|p| p.contains("outside-only") || p.starts_with("cycle/")));
        assert!(has_coverage(
            &ev,
            ".",
            CoverageStatus::Gap,
            CoverageReason::UnrepresentableName
        ));
        assert!(!summary.scope_complete);
        assert_eq!(summary.planned_boundaries, 4);
        assert_eq!(
            fs::read(outside.join("outside-only.txt")).unwrap(),
            b"never read"
        );
        assert!(invalid.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn r4_actual_permission_gap_keeps_other_siblings() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        tree(
            root,
            &["locked"],
            &[
                ("locked/hidden.txt", b"not inspected"),
                ("ordinary/visible.txt", b"still read"),
            ],
        );
        let blocked = root.join("locked");
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
        let denied =
            fs::read_dir(&blocked).is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied);
        let (summary, ev) = collect(root);
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700)).unwrap();
        let rows = entries(&ev);
        assert!(rows.contains_key("ordinary/visible.txt"));
        assert!(rows.contains_key("locked"));
        if denied {
            assert!(!summary.scope_complete);
            assert!(has_coverage(
                &ev,
                "locked",
                CoverageStatus::Gap,
                CoverageReason::PermissionDenied
            ));
            assert!(!rows.contains_key("locked/hidden.txt"));
            eprintln!("real permission denial exercised");
        } else {
            eprintln!("actual permission denial not evaluable under current credentials");
        }
        assert_eq!(
            fs::read(blocked.join("hidden.txt")).unwrap(),
            b"not inspected"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn r4_file_metadata_only_keeps_old_access_time_and_unreadable_file() {
        use std::{
            os::unix::fs::{MetadataExt, PermissionsExt},
            time::{Duration, UNIX_EPOCH},
        };
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("candidate.exe");
        fs::write(&file, b"inert bytes, never execute or read").unwrap();
        let old_access = UNIX_EPOCH + Duration::from_secs(86_400);
        let handle = fs::File::open(&file).unwrap();
        handle
            .set_times(fs::FileTimes::new().set_accessed(old_access))
            .unwrap();
        drop(handle);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        let denied =
            fs::File::open(&file).is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied);
        let before = fs::symlink_metadata(&file).unwrap();
        let (summary, ev) = collect(temp.path());
        let after = fs::symlink_metadata(&file).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(summary.scope_complete);
        assert_eq!(entries(&ev)["candidate.exe"].kind, EntryKind::File);
        assert_eq!(entries(&ev)["candidate.exe"].size_bytes, Some(before.len()));
        assert_eq!(
            (before.atime(), before.atime_nsec()),
            (after.atime(), after.atime_nsec())
        );
        assert_eq!(
            (
                before.mtime(),
                before.mtime_nsec(),
                before.mode(),
                before.len()
            ),
            (after.mtime(), after.mtime_nsec(), after.mode(), after.len())
        );
        assert_eq!(
            fs::read(&file).unwrap(),
            b"inert bytes, never execute or read"
        );
        eprintln!("metadata-only fixture with old access time unchanged; direct read-open denied: {denied}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn r4_changed_directory_becomes_gap_without_stopping_other_entries() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        tree(
            root,
            &["vanishing"],
            &[("sibling/keep.txt", b"still there")],
        );
        let mut events = Vec::new();
        let summary = enumerate(root, |e| {
            if matches!(&e, InventoryEvent::Entry(row) if row.relative_path=="vanishing") {
                fs::remove_dir(root.join("vanishing")).unwrap();
            }
            events.push(e);
        })
        .unwrap();
        assert!(!summary.scope_complete);
        let rows = entries(&events);
        assert!(rows.contains_key("sibling/keep.txt"));
        assert!(has_coverage(
            &events,
            "vanishing",
            CoverageStatus::Gap,
            CoverageReason::Missing
        ));
        assert!(has_coverage(
            &events,
            ".",
            CoverageStatus::Gap,
            CoverageReason::ChangedDuringEnumeration
        ));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod guarded_root_tests {
    use super::*;
    #[test]
    fn guard_rejects_before_any_event_and_preserves_existing_observations() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("Cargo.toml"), b"not read").unwrap();
        let pin = Dir::chain(temp.path()).unwrap();
        let root = pin.last().unwrap();
        let identity = root.identity().unwrap();
        let instance = root.volume_instance().unwrap();
        let mut count = 0;
        assert!(
            enumerate_expected_root(temp.path(), &serde_json::json!({}), &instance, |_| count +=
                1)
            .is_err()
        );
        assert!(
            enumerate_expected_root(temp.path(), &identity, "wrong-instance", |_| count += 1)
                .is_err()
        );
        assert_eq!(count, 0);
        let mut baseline = Vec::new();
        let ordinary = enumerate(temp.path(), |e| baseline.push(e)).unwrap();
        let mut qualified = Vec::new();
        let guarded =
            enumerate_expected_root(temp.path(), &identity, &instance, |e| qualified.push(e))
                .unwrap();
        assert_eq!(ordinary, guarded);
        assert_eq!(baseline, qualified);
    }
}

//! Explicit catalogue-independent R4 → R5/R9 project and software-name preview.
use crate::{err, shallow_software::SoftwareCandidateCollector, CoreError,volume_project_preview::{ScanCancellation,check_scan,scan_canceled}};
use pandian_scanner::shallow_inventory::{
    enumerate, enumerate_expected_root, enumerate_expected_root_with_witness, CoverageReason, CoverageStatus, InventoryEvent,
};
use serde_json::{json, Value};
use std::{io, path::Path};

fn io_error(error: io::Error) -> CoreError {
    match error.kind() {
        io::ErrorKind::InvalidInput | io::ErrorKind::NotADirectory => {
            err("ERR_VALIDATION", "请选择普通本机绝对目录，不通过链接。")
        }
        io::ErrorKind::NotFound => err("ERR_NOT_FOUND", "指定根目录不存在。"),
        io::ErrorKind::PermissionDenied => err("ERR_IO_PERMISSION", "无法访问指定根目录。"),
        io::ErrorKind::NotConnected => err("ERR_IO", "指定根目录离线或不是受支持的本机目录。"),
        io::ErrorKind::Unsupported => err("ERR_IO", "当前平台或文件系统不支持此目录预览。"),
        _ => err("ERR_IO", "无法建立指定根目录的安全观察范围。"),
    }
}

fn reason_name(reason: CoverageReason) -> &'static str {
    match reason {
        CoverageReason::DirectoryEnumerated => "directory_enumerated",
        CoverageReason::ConfiguredDepth => "configured_depth",
        CoverageReason::DependencyBoundary => "dependency_boundary",
        CoverageReason::SystemBoundary => "system_boundary",
        CoverageReason::LinkOrReparse => "link_or_reparse",
        CoverageReason::SpecialEntry => "special_entry",
        CoverageReason::CrossVolume => "cross_volume",
        CoverageReason::AncestorCycle => "ancestor_cycle",
        CoverageReason::UnrepresentableName => "unrepresentable_name",
        CoverageReason::ChangedDuringEnumeration => "changed_during_enumeration",
        CoverageReason::IdentityUnavailable => "identity_unavailable",
        CoverageReason::EntryChangedOrUnsafe => "entry_changed_or_unsafe",
        CoverageReason::PermissionDenied => "permission_denied",
        CoverageReason::Missing => "missing",
        CoverageReason::OfflineOrNonlocal => "offline_or_nonlocal",
        CoverageReason::UnsupportedPlatform => "unsupported_platform",
        CoverageReason::Io => "io",
    }
}

/// Inspect one explicitly supplied ordinary local directory. No catalogue
/// argument, database operation, file payload read, execution or persistence.
pub fn preview_shallow_projects(root: &Path) -> Result<Value, CoreError> {
    observe_shallow_report(root).map(TrustedShallowReport::into_json)
}

// No public JSON-to-report constructor: consumers must generate the observation
// from the actual R4 stream, never accept a caller-supplied report.
pub(crate) struct TrustedShallowReport(Value, crate::provisional_library::portable_roles::ObservedDocuments);

impl TrustedShallowReport {
    // Linux acceptance fixtures have real scanner facts but no Windows
    // drive picker. After classification, relabel ONLY their display scope
    // for the normal Windows catalogue projection. Not compiled in production.
    #[cfg(all(test,target_os="linux"))]
    pub(crate) fn qa_advice_scope_label(&mut self, label:&str) {
        assert!(label.starts_with("G:\\QA-Component-Advice-"));
        self.0["root_path"]=json!(label);
    }
    pub(crate) fn into_json(self) -> Value { self.0 }
    pub(crate) fn as_json(&self) -> &Value { &self.0 }
    pub(crate) fn classify_python_projects(&mut self, root:&Path, instance:Option<&str>) {
        let result=crate::automatic_python_classification::classify(root,&self.0,instance);
        self.0["automatic_project_classification"]=result;
    }
    pub(crate) fn classify_rust_projects(&mut self,root:&Path,instance:&str) {
        let result=crate::automatic_rust_classification::classify(root,instance,&self.0);
        self.0["automatic_rust_classification"]=result;
    }
    pub(crate) fn classify_node_projects(&mut self,root:&Path,instance:&str) {
        let result=crate::automatic_node_classification::classify(root,instance,&self.0);
        self.0["automatic_node_classification"]=result;
    }
    pub(crate) fn classify_python_stoppable(&mut self,root:&Path,instance:Option<&str>,stop:Option<&ScanCancellation>)->Result<(),CoreError>{
        check_scan(stop)?;let value=crate::automatic_python_classification::classify_stoppable(root,&self.0,instance,stop);check_scan(stop)?;
        self.0["automatic_project_classification"]=value;Ok(())
    }
    pub(crate) fn classify_rust_stoppable(&mut self,root:&Path,instance:&str,stop:Option<&ScanCancellation>)->Result<(),CoreError>{
        check_scan(stop)?;let value=crate::automatic_rust_classification::classify_stoppable(root,instance,&self.0,stop);check_scan(stop)?;
        self.0["automatic_rust_classification"]=value;Ok(())
    }
    pub(crate) fn classify_node_stoppable(&mut self,root:&Path,instance:&str,stop:Option<&ScanCancellation>)->Result<(),CoreError>{
        check_scan(stop)?;let value=crate::automatic_node_classification::classify_stoppable(root,instance,&self.0,stop);check_scan(stop)?;
        self.0["automatic_node_classification"]=value;Ok(())
    }
    pub(crate) fn classify_portable_stoppable(&mut self,root:&Path,instance:&str,stop:Option<&ScanCancellation>)->Result<(),CoreError>{
        check_scan(stop)?;
        self.0["automatic_portable_classification"]=crate::provisional_library::portable_roles::classify(root,instance,&self.0,&self.1,stop);
        check_scan(stop)
    }


}

pub(crate) fn observe_shallow_report(root: &Path) -> Result<TrustedShallowReport, CoreError> {
    preview_inner(root, None)
}

pub(crate) fn observe_expected_root(
    root: &Path,
    identity: &Value,
    instance: &str,
) -> Result<TrustedShallowReport, CoreError> {
    preview_inner(root, Some((identity, instance)))
}

#[cfg(windows)]
fn is_windows_drive_root(root: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = root.components();
    // R4 accepts ordinary drive-letter paths and checks the local volume before
    // reporting. Extended spellings used internally are not caller paths.
    matches!(parts.next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        && parts.next() == Some(Component::RootDir)
        && parts.next().is_none()
}

#[cfg(not(windows))]
fn is_windows_drive_root(_: &Path) -> bool {
    false
}

#[cfg(all(test, windows))]
mod drive_root_path_tests;

type Witness<'a> = &'a mut dyn FnMut(&str, &Value);

#[cfg(any(windows, all(test, target_os = "linux")))]
pub(crate) fn observe_expected_root_with_installations(
    root: &Path, identity: &Value, instance: &str, witness: Witness<'_>,
) -> Result<TrustedShallowReport, CoreError> {
    preview_with_witness(root, Some((identity, instance)), Some(witness), false,None)
}

#[cfg(any(windows,test))]
impl TrustedShallowReport {
    pub(crate) fn attach_installed_classification(&mut self, result: Value) {
        self.0["automatic_installed_classification"] = result;
    }
}

#[cfg(any(windows,test))]
pub(crate) fn observe_expected_root_with_archives(
    root: &Path, identity: &Value, instance: &str, witness: Witness<'_>,
) -> Result<TrustedShallowReport, CoreError> {
    observe_expected_root_with_archives_stoppable(root,identity,instance,witness,None)
}

#[cfg(any(windows,test))]
pub(crate) fn observe_expected_root_with_archives_stoppable(root:&Path,identity:&Value,instance:&str,witness:Witness<'_>,stop:Option<&ScanCancellation>)->Result<TrustedShallowReport,CoreError>{
    preview_with_witness(root,Some((identity,instance)),Some(witness),true,stop)
}

fn preview_inner(root: &Path, expected: Option<(&Value, &str)>) -> Result<TrustedShallowReport, CoreError> {
    preview_with_witness(root, expected, None, false,None)
}

fn preview_with_witness(root: &Path, expected: Option<(&Value, &str)>, witness: Option<Witness<'_>>, archives: bool,stop:Option<&ScanCancellation>) -> Result<TrustedShallowReport, CoreError> {
    check_scan(stop)?;
    let root_path = root
        .to_str()
        .filter(|_| root.is_absolute())
        .ok_or_else(|| err("ERR_VALIDATION", "根目录须为可无损表示的本机绝对路径。"))?;
    let mut collector = SoftwareCandidateCollector::new()
        .map_err(|_| err("ERR_INTERNAL", "内置项目名称条件不可用。"))?;
    let mut boundaries = Vec::new();
    let mut archive_collector=archives.then(crate::shallow_archive_files::Collector::default);
    let mut vault_collector=archives.then(crate::shallow_obsidian::Collector::default);
    let mut conda=crate::conda_base::Collector::default();
    let mut bundle_collector=archives.then(crate::shallow_ai_bundle::Collector::default);
    let mut portable_docs = crate::provisional_library::portable_roles::ObservedDocuments::default();
    let observe = |event| {
        if archives {portable_docs.observe(&event);}
        if let InventoryEvent::Coverage(coverage) = &event {
            let status = match coverage.status {
                CoverageStatus::Complete => None,
                CoverageStatus::PlannedBoundary => Some("planned_boundary"),
                CoverageStatus::Gap => Some("gap"),
            };
            if let Some(status) = status {
                boundaries.push((
                    coverage.relative_path.clone(),
                    status,
                    reason_name(coverage.reason),
                ));
            }
        }
        if let Some(files)=&mut archive_collector { files.observe(&event); }
        if let Some(vaults)=&mut vault_collector { vaults.observe(&event); }
        if let Some(bundles)=&mut bundle_collector { bundles.observe(&event); conda.observe(&event); }
        collector.observe(event);
    };
    let mut directory_identities = std::collections::BTreeMap::<String, Value>::new();
    let summary = match (expected, witness) {
        (Some((identity, instance)), mut witness) if archives => {
            let mut collect = |relative: &str, observed: &Value| {
                if let Some(prior) = directory_identities.get_mut(relative) {
                    if prior != observed {
                        *prior = Value::Null;
                    }
                } else if directory_identities.len() < 32_768 {
                    directory_identities.insert(relative.to_owned(), observed.clone());
                }
                if let Some(witness) = &mut witness {
                    witness(relative, observed);
                }
            };
            if let Some(stop)=stop{pandian_scanner::shallow_inventory::enumerate_expected_root_stoppable(root,identity,instance,observe,&mut collect,stop)}else{enumerate_expected_root_with_witness(root, identity, instance, observe, &mut collect)}
        }
        (Some((identity, instance)), Some(witness)) =>
            pandian_scanner::shallow_inventory::enumerate_expected_root_with_witness(root, identity, instance, observe, witness),
        (Some((identity, instance)), None) => enumerate_expected_root(root, identity, instance, observe),
        (None, _) => enumerate(root, observe),
    }
    .map_err(|e|if e.kind()==io::ErrorKind::Interrupted&&crate::volume_project_preview::scan_requested(stop){scan_canceled()}else{io_error(e)})?;
    check_scan(stop)?;
    // Both reports are derived from this one R4 observation stream; the
    // software collector already holds the unchanged R5 project projection.
    let (projects, software_candidates) = collector
        .finish_with_projects(&summary)
        .map_err(|_| err("ERR_INTERNAL", "观察流不完整或不一致；未生成项目候选。"))?;
    check_scan(stop)?;
    boundaries.sort_unstable();
    let coverage: Vec<_> = boundaries
        .into_iter()
        .map(|(relative_path, status, reason)| {
            json!({"relative_path":relative_path, "status":status, "reason":reason})
        })
        .collect();
    check_scan(stop)?;
    let project_groups = crate::project_groups::group_project_candidates(&projects)
        .unwrap_or_else(|_| crate::project_groups::unavailable_groups(&projects));
    check_scan(stop)?;
    let software_groups = crate::project_groups::software_groups_for_preview(
        &software_candidates,
        is_windows_drive_root(root),
    );
    let projects = serde_json::to_value(projects)
        .map_err(|_| err("ERR_INTERNAL", "项目候选预览格式无效。"))?;
    let mut report=json!({
        "root_path":root_path,
        "inventory":{
            "configured_depth":summary.configured_depth,
            "root_identity":summary.root_identity,
            "entries_enumerated":summary.entries_enumerated,
            "entry_records":summary.entry_records,
            "directories_completed":summary.directories_completed,
            "planned_boundaries":summary.planned_boundaries,
            "gaps":summary.gaps,
            "scope_complete":summary.scope_complete
        },
        "coverage":coverage,
        "projects":projects,
        "project_groups":project_groups,
        "software_candidates":software_candidates,
        "software_groups":software_groups
    });
    check_scan(stop)?;
    if let Some(files)=archive_collector {
        let (identity,instance)=expected.ok_or_else(||err("ERR_INTERNAL","归档证据缺少可信根。"))?;
        // Only keep receipts for actual candidate group roots. This reuses
        // identities from the existing pinned walk and performs no new probes.
        let mut receipts = serde_json::Map::new();
        for family in ["project_groups", "software_groups"] {
            for group in report[family]["groups"].as_array().into_iter().flatten() {
                if let Some(path) = group["relative_root"].as_str() {
                    if let Some(identity) = directory_identities.get(path).filter(|v| v.is_object()) {
                        receipts.insert(path.to_owned(), identity.clone());
                    }
                }
            }
        }
        report["manual_category_directory_identities"] = json!({"volume_instance":instance,"directories":receipts});
        // A previously independent item may become a nested name candidate
        // when a parent launcher appears. Keep identities already observed
        // for these actual software candidate members, not a full tree.
        let mut pin_receipts=serde_json::Map::new();
        for group in report["software_groups"]["groups"].as_array().into_iter().flatten(){
            for member in group["members"].as_array().into_iter().flatten(){
                if let Some(path)=member["relative_root"].as_str().filter(|p|group["relative_root"]!=*p){
                    if let Some(identity)=directory_identities.get(path).filter(|v|v.is_object()){
                        pin_receipts.insert(path.to_owned(),identity.clone());
                    }
                }
            }
        }
        if !pin_receipts.is_empty(){report["independent_pin_member_identities"]=json!({"volume_instance":instance,"directories":pin_receipts});}
        let (archives, models) = files.finish_stoppable(root, identity, instance,stop);
        check_scan(stop)?;
        report["archive_files"] = archives;
        if let Some(models) = models {
            report["model_files"] = models;
        }
    }
    check_scan(stop)?;
    if let Some(vaults)=vault_collector {
        let (identity,instance)=expected.ok_or_else(||err("ERR_INTERNAL","资料证据缺少可信根。"))?;
        if let Some(resources)=vaults.finish_stoppable(root,identity,instance,stop) {
            report["resource_collections"]=resources;
        }
    }
    check_scan(stop)?;
    if let Some(bundles)=bundle_collector {
        let (identity,instance)=expected.ok_or_else(||err("ERR_INTERNAL","整合包证据缺少可信根。"))?;
        if let Some(collections)=bundles.finish_stoppable(root,identity,instance,stop) {report["bundle_collections"]=collections;}
        conda.apply(root,identity,instance,&mut report,stop);
    }
    check_scan(stop)?;
    Ok(TrustedShallowReport(report,portable_docs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn invalid_root_not_defaulted() {
        for root in ["", ".", "not-absolute"] {
            assert_eq!(
                preview_shallow_projects(Path::new(root)).unwrap_err().code,
                "ERR_VALIDATION"
            );
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn real_inventory_and_project_report_use_same_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("example folder");
        fs::create_dir_all(root.join("app/node_modules/foreign")).unwrap();
        fs::create_dir_all(root.join("a/b/c/d")).unwrap();
        fs::write(root.join("app/package.json"), b"not parsed").unwrap();
        fs::write(
            root.join("app/node_modules/foreign/package.json"),
            b"unread",
        )
        .unwrap();
        fs::write(root.join("a/b/c/d/Cargo.toml"), b"unread").unwrap();
        let report = preview_shallow_projects(&root).unwrap();
        assert_eq!(report["root_path"], root.to_str().unwrap());
        assert_eq!(report["inventory"]["scope_complete"], true);
        assert_eq!(report["inventory"]["configured_depth"], 3);
        assert_eq!(
            report["inventory"]["root_identity"],
            report["projects"]["root_identity"]
        );
        assert_eq!(report["projects"]["inventory_scope_complete"], true);
        let candidates = report["projects"]["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0]["relative_root"], "app");
        assert_eq!(candidates[0]["independent_project_verified"], false);
        assert_eq!(
            report["coverage"],
            json!([
                {"relative_path":"a/b/c/d","status":"planned_boundary","reason":"configured_depth"},
                {"relative_path":"app/node_modules","status":"planned_boundary","reason":"dependency_boundary"}
            ])
        );
        assert_eq!(report["inventory"]["planned_boundaries"], 2);
        assert_eq!(report["inventory"]["gaps"], 0);
        assert_eq!(report, preview_shallow_projects(&root).unwrap());
        assert_eq!(
            preview_shallow_projects(&root.join("absent"))
                .unwrap_err()
                .code,
            "ERR_NOT_FOUND"
        );
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn r11_combined_preview_retains_both_original_projections() {
        use crate::shallow_projects::ProjectCandidateCollector;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for path in [
            "Project/package.json",
            "Project/tool.exe",
            "Programs/App/Program.EXE",
            "Programs/App/Other.exe",
            "Programs/App/helper.exe",
            "Programs/App/run.cmd",
            "Scripts/start.ps1",
            "Deep/a/b/c/Hidden.exe",
        ] {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"unparsed inert name fixture").unwrap();
        }
        // Test-only oracle: both public standalone collectors and the new
        // shared finish receive the same single R4 stream.
        let mut r5 = ProjectCandidateCollector::new().unwrap();
        let mut r9 = SoftwareCandidateCollector::new().unwrap();
        let mut shared = SoftwareCandidateCollector::new().unwrap();
        let summary = enumerate(root, |event| {
            r5.observe(event.clone());
            r9.observe(event.clone());
            shared.observe(event);
        })
        .unwrap();
        let expected_projects = r5.finish(&summary).unwrap();
        let expected_software = r9.finish(&summary).unwrap();
        let (projects, software) = shared.finish_with_projects(&summary).unwrap();
        assert_eq!(projects, expected_projects);
        assert_eq!(software, expected_software);
        assert_eq!(software.candidates.len(), 1);
        assert_eq!(software.candidates[0].relative_root, "Programs/App");
        assert_eq!(software.candidates[0].non_auxiliary_exe_names, 2);
        assert_eq!(software.candidates[0].evidence.len(), 4);
        assert_eq!(software.deferred.len(), 2);
        let report = preview_shallow_projects(root).unwrap();
        assert_eq!(report["projects"], serde_json::to_value(projects).unwrap());
        assert_eq!(
            report["software_candidates"],
            serde_json::to_value(software).unwrap()
        );
        assert_eq!(
            report["inventory"]["root_identity"],
            report["software_candidates"]["root_identity"]
        );
        assert_eq!(report["inventory"]["entry_records"], summary.entry_records);
        assert_eq!(
            report["inventory"]["planned_boundaries"],
            summary.planned_boundaries
        );
    }
}

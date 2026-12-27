//! Explicit catalogue-independent R4 → R5 project-name preview.
use crate::{err, shallow_projects::ProjectCandidateCollector, CoreError};
use pandian_scanner::shallow_inventory::{
    enumerate, enumerate_expected_root, CoverageReason, CoverageStatus, InventoryEvent,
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
    preview_inner(root, None)
}

pub(crate) fn preview_expected_root(
    root: &Path,
    identity: &Value,
    instance: &str,
) -> Result<Value, CoreError> {
    preview_inner(root, Some((identity, instance)))
}

fn preview_inner(root: &Path, expected: Option<(&Value, &str)>) -> Result<Value, CoreError> {
    let root_path = root
        .to_str()
        .filter(|_| root.is_absolute())
        .ok_or_else(|| err("ERR_VALIDATION", "根目录须为可无损表示的本机绝对路径。"))?;
    let mut collector = ProjectCandidateCollector::new()
        .map_err(|_| err("ERR_INTERNAL", "内置项目名称条件不可用。"))?;
    let mut boundaries = Vec::new();
    let observe = |event| {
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
        collector.observe(event);
    };
    let summary = match expected {
        Some((identity, instance)) => enumerate_expected_root(root, identity, instance, observe),
        None => enumerate(root, observe),
    }
    .map_err(io_error)?;
    let projects = collector
        .finish(&summary)
        .map_err(|_| err("ERR_INTERNAL", "观察流不完整或不一致；未生成项目候选。"))?;
    boundaries.sort_unstable();
    let coverage: Vec<_> = boundaries
        .into_iter()
        .map(|(relative_path, status, reason)| {
            json!({"relative_path":relative_path, "status":status, "reason":reason})
        })
        .collect();
    let project_groups = crate::project_groups::group_project_candidates(&projects)
        .unwrap_or_else(|_| crate::project_groups::unavailable_groups(&projects));
    let projects = serde_json::to_value(projects)
        .map_err(|_| err("ERR_INTERNAL", "项目候选预览格式无效。"))?;
    Ok(json!({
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
        "project_groups":project_groups
    }))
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
}

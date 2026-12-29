//! Resolve a normal-library candidate using one snapshot of the bound ledger.
//! A name-only descendant is not a durable identity and cannot be browsed.
use super::{
    current_catalog, digest, list_snapshot, report_snapshot, resource_collections,
    QualificationCatalog, R,
};
use crate::{err, migration, CoreError};
use pandian_m1_scopes::{normalize, Identity};
use serde_json::{json, Value};

#[derive(Clone, Debug)]
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(super) struct Location {
    pub(super) root: String,
    pub(super) path: String,
    pub(super) root_id: Identity,
    pub(super) target_id: Identity,
    pub(super) file: bool,
}

fn unavailable() -> CoreError {
    err(
        "ERR_LOCATION_UNAVAILABLE",
        "没有可核对的本机位置。请更新盘点后再试。",
    )
}

#[cfg(windows)]
fn changed() -> CoreError {
    err(
        "ERR_STALE_REVISION",
        "位置已变动、离线或无法安全访问。请更新盘点后再试。",
    )
}

pub(super) fn stable_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub(super) fn unique<'a>(array: &'a Value, field: &str, value: &str) -> R<&'a Value> {
    let mut matches = array
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .filter(|row| row[field] == value);
    let result = matches.next().ok_or_else(unavailable)?;
    if matches.next().is_some() {
        return Err(unavailable());
    }
    Ok(result)
}

pub(super) fn absolute(root: &str, relative: &str, file: bool) -> R<(String, String)> {
    let root = normalize(root).map_err(|_| unavailable())?;
    if !resource_collections::relative(relative) || (file && relative == ".") {
        return Err(unavailable());
    }
    let path = if relative == "." {
        root.clone()
    } else {
        // Normalize again after joining to reject invalid Windows components,
        // including device names, trailing dots/spaces, and stream separators.
        let joined = format!("{}\\{}", root.trim_end_matches('\\'), relative);
        normalize(&joined).map_err(|_| unavailable())?
    };
    Ok((root, path))
}

/// Reports store either a bare local volume GUID (installed/group evidence)
/// or the canonical Win32 volume GUID root (file/collection observations).
/// The native path lease uses the bare GUID. Compare only validated GUIDs.
pub(super) fn saved_instance(value: &str) -> R<String> {
    let normalized = value.to_ascii_lowercase();
    let guid = if let Some(rest) = normalized.strip_prefix(r"\\?\volume{") {
        rest.strip_suffix("}\\").ok_or_else(unavailable)?
    } else {
        normalized.as_str()
    };
    if guid.len() != 36
        || !guid.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err(unavailable());
    }
    Ok(guid.to_owned())
}

fn identity(value: &Value, instance: &str) -> R<Identity> {
    let id = |name: &str| {
        value[name]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(unavailable)
    };
    Ok(Identity {
        volume_id: id("volume_id")?,
        file_id: id("file_id")?,
        volume_instance: Some(instance.to_ascii_lowercase()),
    })
}

pub(super) fn group_proof<'a>(
    report: &'a Value,
    family: &str,
    relative: &str,
    root_id: &'a Value,
) -> R<&'a Value> {
    let groups = if family == "project_names" {
        "project_groups"
    } else {
        "software_groups"
    };
    unique(&report[groups]["groups"], "relative_root", relative)?;
    if relative == "." {
        return Ok(root_id);
    }
    // Only the current report can bind the directory. The display may still
    // show historical automatic evidence from a report with another digest.
    let rules: &[(&str, &str, &str, &str)] = if family == "project_names" {
        &[
            (
                "automatic_project_classification",
                crate::automatic_python_classification::POLICY,
                "project",
                "verified_python_source_structure",
            ),
            (
                "automatic_rust_classification",
                crate::automatic_rust_classification::POLICY,
                "project",
                "verified_rust_cargo_source_root",
            ),
            (
                "automatic_node_classification",
                crate::automatic_node_classification::POLICY,
                "project",
                "verified_node_package_source_root",
            ),
        ]
    } else {
        &[(
            "automatic_installed_classification",
            super::INSTALLED_POLICY,
            "installed",
            super::INSTALLED_VERIFIED,
        )]
    };
    let mut target: Option<&Value> = None;
    for &(key, policy, category, reason) in rules {
        let block = &report[key];
        if block["policy"] != policy {
            continue;
        }
        let row = unique(&block["groups"], "relative_root", relative)?;
        let pyproject = key == "automatic_project_classification"
            && row["reason"] == "verified_python_project_metadata"
            && row["proof"]["manifest"]["structure"] == "pep621_project";
        if row["category"] != category || (row["reason"] != reason && !pyproject) {
            continue;
        }
        let candidate = &row["proof"]["directory_identity"];
        if !resource_collections::local_id(candidate, root_id)
            || target.is_some_and(|prior| prior["file_id"] != candidate["file_id"])
        {
            return Err(unavailable());
        }
        target = Some(candidate);
    }
    target.ok_or_else(unavailable)
}

pub(super) fn resolve(row: &Value, summary: &Value, report: &Value, id: &str) -> R<Location> {
    let saved_root = summary["root_path"].as_str().ok_or_else(unavailable)?;
    let root_identity = &row["root_identity"];
    if report["root_path"] != saved_root
        || report["inventory"]["root_identity"] != *root_identity
        || summary["root_identity"] != *root_identity
    {
        return Err(unavailable());
    }
    let family = row["source_family"].as_str().ok_or_else(unavailable)?;
    let (relative, target_identity, instance, file) = match family {
        "archive_files" | "model_files" => (
            row["relative_file_path"].as_str().ok_or_else(unavailable)?,
            &row["file_evidence"]["proof"]["file_identity"],
            report[family]["volume_instance"].as_str(),
            true,
        ),
        "resource_collections" | "bundle_collections" => {
            let evidence = if family == "resource_collections" {
                "resource_evidence"
            } else {
                "bundle_evidence"
            };
            (
                row["relative_group_path"]
                    .as_str()
                    .ok_or_else(unavailable)?,
                &row[evidence]["proof"]["directory_identity"],
                report[family]["volume_instance"].as_str(),
                false,
            )
        }
        "project_names" | "software_names" => {
            let relative = row["relative_group_path"]
                .as_str()
                .ok_or_else(unavailable)?;
            let calculated = digest(
                json!([
                    root_identity["volume_id"],
                    root_identity["file_id"],
                    family,
                    relative
                ])
                .to_string()
                .as_bytes(),
            );
            if calculated != id {
                return Err(unavailable());
            }
            (
                relative,
                group_proof(report, family, relative, root_identity).or_else(|e|{
                    let pinned=row["independent_pins"].as_array().is_some_and(|v|v.iter().any(|p|p["state"]=="active"));
                    if (row["exclusive_component"]["state"]=="active"||pinned)&&super::manual_category::physical_key(row,report).is_some(){
                        report["manual_category_directory_identities"]["directories"].get(relative).filter(|v|v.is_object())
                            .or_else(||(pinned&&row["independent_pin_nested_witness"]==true).then(||
                                super::exclusive_components::independent_pin::nested_receipt(report,relative,root_identity)).flatten()).ok_or(e)
                    }else{Err(e)}
                })?,
                report["automatic_installed_classification"]["root_volume_instance"]
                    .as_str()
                    .or_else(|| report["archive_files"]["volume_instance"].as_str()),
                false,
            )
        }
        _ => return Err(unavailable()),
    };
    let instance = saved_instance(instance.ok_or_else(unavailable)?)?;
    let (root, path) = absolute(saved_root, relative, file)?;
    let root_id = identity(root_identity, &instance)?;
    let target_id = identity(target_identity, &instance)?;
    if target_id.volume_id != root_id.volume_id || (path == root) != (root_id == target_id) {
        return Err(unavailable());
    }
    if let Some(target_instance) = target_identity["volume_instance"].as_str() {
        if saved_instance(target_instance)? != instance {
            return Err(unavailable());
        }
    }
    Ok(Location {
        root,
        path,
        root_id,
        target_id,
        file,
    })
}

impl QualificationCatalog {
    /// Only the already bound normal desktop bridge calls this method.
    pub fn open_candidate_location(&self, id: &str) -> R<()> {
        if !stable_id(id) {
            return Err(err("ERR_VALIDATION", "候选标识无效。"));
        }
        self.ensure_current()?;
        let mut connection = current_catalog(&self.data, false)?;
        let transaction = connection.transaction()?;
        let listing = list_snapshot(&transaction, true)?;
        let row = unique(&listing["items"], "provisional_id", id)?;
        if row["source_family"]=="manual_items"{
            let location=super::manual_items::resolve_location(row,id)?;
            transaction.commit()?;
            migration::verify_path(&self.data,&self.guard)?;
            return browse(location);
        }
        let key = row["last_report_digest"]
            .as_str()
            .filter(|key| stable_id(key))
            .ok_or_else(unavailable)?;
        let summary = unique(&listing["reports"], "report_digest", key)?;
        let report = report_snapshot(&transaction, key)?;
        let location = resolve(row, summary, &report, id)?;
        transaction.commit()?;
        migration::verify_path(&self.data, &self.guard)?;
        browse(location)
    }
}

#[cfg(windows)]
fn browse(location: Location) -> R<()> {
    let (lease, leaf) = pandian_m1_scopes::lease_for_browse(&location.path, location.file)
        .map_err(|_| changed())?;
    if !leaf.path.eq_ignore_ascii_case(&location.path)
        || leaf.identity != location.target_id
        || !lease.directories.iter().any(|row| {
            row.path.eq_ignore_ascii_case(&location.root) && row.identity == location.root_id
        })
    {
        return Err(changed());
    }
    lpm_os_win::explorer::browse(&leaf.path, location.file, || lease.recheck_volume().is_ok())
        .map_err(|e| match e {
            lpm_os_win::explorer::BrowseError::Changed => changed(),
            lpm_os_win::explorer::BrowseError::Failed => {
                err("ERR_LOCATION_UNAVAILABLE", "资源管理器未能打开该位置。")
            }
        })
}

#[cfg(not(windows))]
fn browse(_: Location) -> R<()> {
    Err(err(
        "ERR_LOCATION_UNAVAILABLE",
        "打开位置仅在 Windows 资源管理器中可用。",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOLUME: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn lexical_scope_accepts_only_ordinary_absolute_local_paths() {
        assert_eq!(
            absolute("d:/one", "深层/记录.zip", true).unwrap().1,
            r"D:\one\深层\记录.zip"
        );
        assert_eq!(absolute("D:\\", ".", false).unwrap().1, "D:\\");
        for root in [
            r"\\server\share",
            r"\\?\D:\dir",
            "D:directory",
            "/tmp/catalog",
        ] {
            assert!(absolute(root, "target", false).is_err(), "{root}");
        }
        for path in [
            "../secret",
            "dir/../secret",
            "/dir",
            r"E:\dir",
            "AUX.txt",
            "dir//sub",
            "dir/file:stream",
            "file. ",
            "directory/.",
            ".",
        ] {
            assert!(absolute("D:\\", path, true).is_err(), "{path}");
        }
    }

    #[test]
    fn saved_volume_instance_matches_native_guid_without_accepting_paths() {
        let rooted = format!(r"\\?\volume{{{VOLUME}}}\");
        assert_eq!(saved_instance(VOLUME).unwrap(), VOLUME);
        assert_eq!(saved_instance(&rooted).unwrap(), VOLUME);
        assert_eq!(saved_instance(&rooted.to_ascii_uppercase()).unwrap(), VOLUME);
        for invalid in [
            "",
            "not-a-guid",
            r"\\server\share",
            r"\\?\volume{11111111-2222-3333-4444-555555555555}\dir",
            r"\\?\volume{11111111-2222-3333-4444-555555555555}",
            "11111111-2222-3333-4444-55555555555z",
        ] {
            assert!(saved_instance(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn projected_file_uses_saved_identity_and_type_even_if_uncategorized() {
        let root = json!({"volume_id":"win-01234567","file_id":"0000000000000001"});
        let file = json!({"volume_id":"win-01234567","file_id":"0000000000000002"});
        let summary = json!({"root_identity":root,"root_path":"D:\\"});
        let report = json!({"root_path":"D:\\","inventory":{"root_identity":root},"archive_files":{"volume_instance":format!(r"\\?\volume{{{VOLUME}}}\")},"model_files":{"volume_instance":format!(r"\\?\volume{{{VOLUME}}}\")}});
        let mut row = json!({"root_identity":root,"category":"unclassified","source_family":"archive_files",
            "relative_file_path":"folder/example.msi","file_evidence":{"proof":{"file_identity":file}}});
        let result = resolve(&row, &summary, &report, "").unwrap();
        assert!(result.file);
        assert_eq!(result.root, "D:\\");
        assert_eq!(result.path, r"D:\folder\example.msi");
        assert_eq!(result.root_id.file_id, "0000000000000001");
        assert_eq!(result.target_id.file_id, "0000000000000002");
        assert_eq!(result.target_id.volume_instance.as_deref(), Some(VOLUME));
        row["source_family"] = json!("model_files");
        let mut model_report = report.clone();
        model_report["archive_files"] = Value::Null;
        assert_eq!(resolve(&row, &summary, &model_report, "").unwrap().target_id.volume_instance.as_deref(), Some(VOLUME));
        row["source_family"] = json!("archive_files");
        row["file_evidence"]["proof"]["file_identity"]["volume_id"] = json!("other");
        assert!(resolve(&row, &summary, &report, "").is_err());
        row["file_evidence"]["proof"]["file_identity"] = root;
        assert!(resolve(&row, &summary, &report, "").is_err());
    }

    #[test]
    fn directory_needs_current_report_identity_and_unambiguous_saved_id() {
        let root = json!({"volume_id":"win-01234567","file_id":"0000000000000001"});
        let summary = json!({"root_identity":root,"root_path":"D:\\"});
        let base = json!({"root_path":"D:\\","inventory":{"root_identity":root},"archive_files":{"volume_instance":VOLUME},
            "project_groups":{"groups":[{"relative_root":"App"}]}});
        let id = digest(
            json!([root["volume_id"], root["file_id"], "project_names", "App"])
                .to_string()
                .as_bytes(),
        );
        let row = json!({"root_identity":root,"relative_group_path":"App","source_family":"project_names","group_evidence":{
            "automatic_classification":{"proof":{"directory_identity":{"volume_id":"win-01234567","file_id":"historical"}}}
        }});
        assert!(resolve(&row, &summary, &base, &id).is_err());
        let mut report = base.clone();
        report["automatic_project_classification"] = json!({"policy":crate::automatic_python_classification::POLICY,
            "groups":[{"relative_root":"App","category":"project","reason":"verified_python_source_structure",
                "proof":{"directory_identity":{"volume_id":"win-01234567","file_id":"0000000000000003"}}}]});
        let location = resolve(&row, &summary, &report, &id).unwrap();
        assert!(!location.file);
        assert_eq!(location.target_id.file_id, "0000000000000003");
        assert!(resolve(&row, &summary, &report, &"0".repeat(64)).is_err());
        let duplicate = json!([{"provisional_id":id},{"provisional_id":id}]);
        assert!(unique(&duplicate, "provisional_id", &id).is_err());
        report["root_path"] = json!("E:\\");
        assert!(resolve(&row, &summary, &report, &id).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn native_browse_remains_unsupported_on_linux() {
        let id = Identity {
            volume_id: "synthetic".into(),
            file_id: "synthetic".into(),
            volume_instance: None,
        };
        let error = browse(Location {
            root: "D:\\".into(),
            path: "D:\\".into(),
            root_id: id.clone(),
            target_id: id,
            file: false,
        })
        .unwrap_err();
        assert_eq!(error.code, "ERR_LOCATION_UNAVAILABLE");
    }
}

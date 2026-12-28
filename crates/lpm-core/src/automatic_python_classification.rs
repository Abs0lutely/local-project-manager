//! One deliberately conservative automatic category from already observed
//! project roots, with a bounded actual Python source-structure witness.
//! No formal asset, identity/ownership, activity or entrypoint promotion.
use pandian_scanner::python_project_structure as probe;
use serde_json::{json, Value};
use std::path::Path;

pub(crate) const POLICY: &str = "python_project_structure_v1";
const MAX_PROBES: usize = 128;

fn is_same_or_ancestor(parent: &str, path: &str) -> bool {
    parent == "."
        || parent == path
        || path
            .strip_prefix(parent)
            .is_some_and(|s| s.starts_with('/'))
}
fn blocked_context(path: &str) -> bool {
    path.split('/').any(|part| {
        matches!(
            part.to_ascii_lowercase().as_str(),
            "node_modules"
                | "site-packages"
                | "dist-packages"
                | "vendor"
                | "venv"
                | ".venv"
                | "conda-meta"
                | "__pycache__"
                | ".cache"
                | "cache"
                | "plugins"
                | "resources"
                | "dist"
                | "build"
                | "target"
        )
    })
}
fn software_conflict(report: &Value, path: &str) -> bool {
    let disk_isolated =
        report["software_groups"]["boundary_policy"] == "windows_drive_root_isolated";
    ["candidates", "deferred"].iter().any(|kind| {
        report["software_candidates"][*kind]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| {
                let root = row["relative_root"].as_str().unwrap_or("");
                // R15 disk-root executable name is isolated, not an owner of other
                // directories. Same directory or an actual non-disk ancestor with
                // ordinary executable-name evidence makes the subtype ambiguous.
                !root.is_empty()
                    && !(root == "." && disk_isolated)
                    && is_same_or_ancestor(root, path)
                    && row["non_auxiliary_exe_names"]
                        .as_u64()
                        .is_some_and(|n| n > 0)
            })
    })
}
fn marker<'a>(candidate: &'a Value, root: &str, name: &str, kind: &str) -> Option<&'a Value> {
    let path = format!("{root}/{name}");
    candidate["evidence"]
        .as_array()?
        .iter()
        .find(|e| e["relative_path"] == path && e["kind"] == kind)
}
fn file_size(candidate: &Value, root: &str, name: &str, kind: &str) -> Option<u64> {
    marker(candidate, root, name, kind)?["size_bytes"]
        .as_u64()
        .filter(|s| *s > 0)
}
fn entry_size(candidate: &Value, root: &str, name: &str) -> Option<u64> {
    file_size(candidate, root, name, "entry_name")
        .or_else(|| file_size(candidate, root, name, "python_entry_name"))
}
struct Eligible {
    entry: &'static str,
    req: u64,
    source: u64,
    readme: u64,
}

/// Eligibility uses this actual group's own root candidate only, never a
/// member's markers, names of unrelated parents, or an unverified source family.
fn eligibility(report: &Value, path: &str) -> Result<Eligible, &'static str> {
    if path == "." || blocked_context(path) || software_conflict(report, path) {
        return Err("ambiguous_context");
    }
    let candidate = report["projects"]["candidates"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["relative_root"] == path))
        .ok_or("missing_root_observation")?;
    if candidate["direct_coverage"] != "completed"
        || candidate["observed_gap_in_subtree"] != false
        || candidate["possible_embedded_layout_name"] != false
        || candidate["nested_candidate_ancestor"] != Value::Null
    {
        return Err("incomplete_or_embedded");
    }
    marker(candidate, path, ".git", "unverified_git_directory")
        .ok_or("missing_direct_git_directory")?;
    let req = file_size(
        candidate,
        path,
        "requirements.txt",
        "python_requirements_name",
    )
    .ok_or("missing_direct_requirements")?;
    let readme = file_size(candidate, path, "README.md", "python_readme_name")
        .ok_or("missing_direct_readme")?;
    let (entry, source) = ["main.py", "app.py", "server.py", "web.py"]
        .into_iter()
        .find_map(|n| entry_size(candidate, path, n).map(|s| (n, s)))
        .ok_or("missing_direct_entry")?;
    if req > probe::REQUIREMENTS_LIMIT as u64 || source > probe::ENTRY_LIMIT as u64 {
        return Err("file_budget");
    }
    Ok(Eligible {
        entry,
        req,
        source,
        readme,
    })
}

/// Only called on the internally constructed normal-host trusted report. The
/// old name-only CLI and qualification preview never call this function.
/// The full original name facts stay intact.
pub(crate) fn classify(root: &Path, report: &Value, instance: Option<&str>) -> Value {
    classify_stoppable(root,report,instance,None)
}
pub(crate) fn classify_stoppable(root:&Path,report:&Value,instance:Option<&str>,stop:Option<&crate::volume_project_preview::ScanCancellation>)->Value {
    let mut rows = Vec::new();
    let mut attempts = 0;
    if report["project_groups"]["state"] == "grouped" {
        for g in report["project_groups"]["groups"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if crate::volume_project_preview::scan_requested(stop){break;}
            let Some(path) = g["relative_root"].as_str() else {
                continue;
            };
            let row = match eligibility(report, path) {
                Err(reason) => {
                    json!({"relative_root":path,"category":"unclassified","reason":reason})
                }
                Ok(_) if attempts >= MAX_PROBES => {
                    json!({"relative_root":path,"category":"unclassified","reason":"probe_budget"})
                }
                Ok(e) => {
                    attempts += 1;
                    match probe::verify_diagnosed(
                        root,
                        &report["inventory"]["root_identity"],
                        instance,
                        path,
                        e.req,
                        e.entry,
                        e.source,
                        e.readme,
                    ) {
                        Ok(proof) => {
                            json!({"relative_root":path,"category":"project","reason":"verified_python_source_structure","proof":proof})
                        }
                        Err(rejection) => {
                            json!({"relative_root":path,"category":"unclassified","reason":"structure_not_verified","probe_rejection":rejection.as_json()})
                        }
                    }
                }
            };
            rows.push(row);
        }
    }
    json!({"policy":POLICY,"attempted":attempts,"limit":MAX_PROBES,"groups":rows})
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod diagnostic_tests;

#[cfg(test)]
mod syntax_tree_tests;

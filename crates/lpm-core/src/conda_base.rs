//! A top-level Conda base is a tool, not a collection of independent runtimes.
//! Reuse the same physical directory record even if the old AI probe was pending.
use pandian_scanner::{
    conda_base::{verify, FILES},
    shallow_inventory::{EntryKind, InventoryEvent},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

pub(crate) const REASON: &str = "conda_base_tool_v1";

#[derive(Default)]
pub(crate) struct Collector(BTreeMap<String, Option<[u64; 5]>>);

impl Collector {
    pub(crate) fn observe(&mut self, event: &InventoryEvent) {
        let InventoryEvent::Entry(e) = event else {
            return;
        };
        if !matches!(e.depth, 2 | 3) {
            return;
        }
        let Some((base, path)) = e.relative_path.split_once('/') else {
            return;
        };
        if [
            ".venv",
            "venv",
            "envs",
            "pkgs",
            "cache",
            ".cache",
            "site-packages",
            "node_modules",
            "vendor",
            "resources",
            "plugins",
        ]
        .iter()
        .any(|s| base.eq_ignore_ascii_case(s))
        {
            return;
        }
        if [
            ".git",
            "pyvenv.cfg",
            "pyproject.toml",
            "requirements.txt",
            "package.json",
            "Cargo.toml",
        ]
        .iter()
        .any(|s| path.eq_ignore_ascii_case(s))
        {
            self.0.insert(base.to_owned(), None);
            return;
        }
        if e.kind != EntryKind::File {
            return;
        }
        let Some(i) = FILES.iter().position(|s| path.eq_ignore_ascii_case(s)) else {
            return;
        };
        let entry = self.0.entry(base.to_owned()).or_insert(Some([0; 5]));
        let Some(sizes) = entry else { return };
        if sizes[i] != 0 {
            *entry = None;
        } else {
            sizes[i] = e.size_bytes.unwrap_or_default();
        }
    }

    pub(crate) fn apply(
        self,
        root: &Path,
        id: &Value,
        instance: &str,
        report: &mut Value,
        stop: Option<&crate::volume_project_preview::ScanCancellation>,
    ) {
        for (base, sizes) in self.0 {
            if crate::volume_project_preview::scan_requested(stop) {
                return;
            }
            let Some(sizes) = sizes.filter(|s| !s.contains(&0)) else {
                continue;
            };
            if ["bundle_collections", "resource_collections"]
                .iter()
                .any(|key| {
                    report[*key]["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|i| {
                            let owner = &i["relative_root"];
                            (owner == "." || owner == &base)
                                && i["proof"]["reason"] != "ai_bundle_static_binding_unconfirmed"
                        })
                })
            {
                continue;
            }
            let prior = report["bundle_collections"]["items"]
                .as_array()
                .and_then(|rows| rows.iter().position(|r| r["relative_root"] == base));
            // A clean base need not contain a second, nested Python interpreter
            // just to qualify for the old AI launcher heuristic.
            let mut proof = if let Some(index) = prior {
                report["bundle_collections"]["items"][index]["proof"].clone()
            } else {
                let Some(p) = pandian_scanner::shallow_ai_bundle::observe(
                    root,
                    id,
                    instance,
                    &base,
                    &[],
                    &BTreeMap::new(),
                    &[],
                ) else {
                    continue;
                };
                p
            };
            let Some(files) = verify(root, id, instance, &base, &proof, &sizes) else {
                continue;
            };
            proof["status"] = json!("independent");
            proof["reason"] = json!(REASON);
            proof["conda_files"] = files;
            if let Some(index) = prior {
                report["bundle_collections"]["items"][index]["proof"] = proof;
            } else {
                if report.get("bundle_collections").is_none() {
                    report["bundle_collections"] = json!({"policy":crate::shallow_ai_bundle::POLICY,"root_identity":id,
                        "volume_instance":instance.to_ascii_lowercase(),"name_candidates":0,"withheld":0,"items":[]});
                }
                let block = &mut report["bundle_collections"];
                block["name_candidates"] =
                    json!(block["name_candidates"].as_u64().unwrap_or(0) + 1);
                block["items"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"relative_root":base,"proof":proof}));
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

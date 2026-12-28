//! Bounded archive and model file evidence from the one R4 stream.
use pandian_scanner::shallow_inventory::{EntryKind, InventoryEvent};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(crate) const POLICY: &str = "shallow_zip_container_v1";
pub(crate) const MODEL_POLICY: &str = "shallow_gguf_model_v1";
pub(crate) const MODEL_POLICY_V2: &str = "shallow_model_formats_v2";

pub(crate) fn slot(hint: &str) -> usize {
    match hint {
        "msi" => 1,
        "gguf" => 2,
        "safetensors" => 3,
        _ => 0,
    }
}

pub(crate) fn extension_hint(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next()?.to_ascii_lowercase();
    [
        (".zip", "zip"),
        (".msix", "msix_name"),
        (".appx", "appx_name"),
        (".msixbundle", "msix_bundle_name"),
        (".appxbundle", "appx_bundle_name"),
        (".msi", "msi"),
        (".gguf", "gguf"),
        (".safetensors", "safetensors"),
    ]
    .iter()
    .find_map(|(suffix, kind)| name.ends_with(suffix).then_some(*kind))
}

#[derive(Default)]
struct Counts {
    seen: usize,
    withheld: usize,
    unverified: usize,
    rejected: usize,
}

impl Counts {
    fn summary(&self) -> Value {
        json!({"name_candidates":self.seen,"withheld":self.withheld,
            "unverified":self.unverified,"rejected":self.rejected})
    }
}

#[derive(Default)]
pub(crate) struct Collector {
    files: Vec<(String, u64, &'static str)>,
    counts: [Counts; 4],
}

impl Collector {
    pub(crate) fn observe(&mut self, event: &InventoryEvent) {
        let InventoryEvent::Entry(row) = event else {
            return;
        };
        if row.kind != EntryKind::File {
            return;
        }
        let Some(hint) = extension_hint(&row.relative_path) else {
            return;
        };
        let count = &mut self.counts[slot(hint)];
        count.seen += 1;
        if let Some(size) = row.size_bytes {
            self.files.push((row.relative_path.clone(), size, hint));
        } else {
            count.withheld += 1;
        }
    }

    pub(crate) fn finish(
        self,
        root: &Path,
        identity: &Value,
        instance: &str,
    ) -> (Value, Option<Value>) {
        self.finish_stoppable(root,identity,instance,None)
    }
    pub(crate) fn finish_stoppable(
        mut self,
        root: &Path,
        identity: &Value,
        instance: &str,
        stop:Option<&crate::volume_project_preview::ScanCancellation>,
    ) -> (Value, Option<Value>) {
        self.files.sort_unstable();
        let mut groups = BTreeMap::<String, Value>::new();
        let mut conflicted = BTreeSet::new();
        for (relative, size, hint) in self.files {
            if crate::volume_project_preview::scan_requested(stop){break;}
            let index = slot(hint);
            let observe = match hint {
                "msi" => pandian_scanner::shallow_zip_format::observe_msi,
                "gguf" => pandian_scanner::shallow_zip_format::observe_gguf,
                "safetensors" => pandian_scanner::shallow_zip_format::observe_safetensors,
                _ => pandian_scanner::shallow_zip_format::observe,
            };
            let Some(proof) = observe(root, identity, instance, &relative, size) else {
                self.counts[index].unverified += 1;
                continue;
            };
            if proof["status"] == "rejected" {
                self.counts[index].rejected += 1;
                continue;
            }
            let Some(id) = proof["file_identity"]["file_id"].as_str() else {
                self.counts[index].unverified += 1;
                continue;
            };
            if conflicted.contains(id) {
                self.counts[index].unverified += 1;
                continue;
            }
            let alias = json!({"relative_path":relative,"name_hint":hint});
            if let Some(row) = groups.get_mut(id) {
                if row["proof"] != proof {
                    for previous in row["aliases"].as_array().expect("collector array") {
                        self.counts
                            [slot(previous["name_hint"].as_str().expect("collector hint"))]
                        .unverified += 1;
                    }
                    self.counts[index].unverified += 1;
                    groups.remove(id);
                    conflicted.insert(id.to_owned());
                } else {
                    row["aliases"]
                        .as_array_mut()
                        .expect("collector array")
                        .push(alias);
                }
            } else {
                groups.insert(
                    id.to_owned(),
                    json!({"relative_path":relative,"proof":proof,"aliases":[alias]}),
                );
            }
        }
        let (models, archives): (Vec<_>, Vec<_>) = groups
            .into_values()
            .partition(|row| matches!(row["aliases"][0]["name_hint"].as_str(),Some("gguf"|"safetensors")));
        let instance = instance.to_ascii_lowercase();
        let mut report = self.counts[0].summary();
        report["policy"] = json!(POLICY);
        report["root_identity"] = identity.clone();
        report["volume_instance"] = json!(instance);
        report["items"] = json!(archives);
        if self.counts[1].seen != 0 {
            report["msi"] = self.counts[1].summary();
        }
        let models = (self.counts[2].seen != 0 || self.counts[3].seen != 0).then(|| {
            let mut report = self.counts[2].summary();
            report["policy"] = json!(if self.counts[3].seen != 0 { MODEL_POLICY_V2 } else { MODEL_POLICY });
            if self.counts[3].seen != 0 {
                report["safetensors"] = self.counts[3].summary();
            }
            report["root_identity"] = identity.clone();
            report["volume_instance"] = json!(instance);
            report["items"] = json!(models);
            report
        });
        (report, models)
    }
}

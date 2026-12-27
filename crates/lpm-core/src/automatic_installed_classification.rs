//! Exact, early-pinned installation locations joined to the actual shallow walk.
use lpm_os_win::{InstallationObservation, InstallationSnapshot, ProductRegistration};
use pandian_m1_scopes::{normalize, Directory};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

use crate::provisional_library::{INSTALLED_POLICY as POLICY, INSTALLED_VERIFIED as VERIFIED};
const MAX_POSITIONS: usize = 64;

struct Target<'a, L> {
    requested: String,
    chain: Vec<Directory>,
    registrations: Vec<&'a InstallationObservation>,
    _lease: L,
}

pub(crate) struct PinnedInstallations<'a, L> {
    snapshot: &'a InstallationSnapshot,
    root_volume_instance: Option<String>,
    targets: BTreeMap<String, Vec<Target<'a, L>>>,
    counts: BTreeMap<&'static str, usize>,
    unverified_spellings: BTreeSet<String>,
    withheld: Option<&'static str>,
}

pub(crate) fn pin<'a, L>(
    snapshot: &'a InstallationSnapshot,
    root: &Directory,
    mut lease: impl FnMut(&str) -> Option<(Vec<Directory>, L)>,
) -> PinnedInstallations<'a, L> {
    let mut this = PinnedInstallations {
        snapshot,
        root_volume_instance: root.identity.volume_instance.clone(),
        targets: BTreeMap::new(),
        counts: BTreeMap::new(),
        unverified_spellings: BTreeSet::new(),
        withheld: None,
    };
    if !snapshot.complete {
        this.withheld = Some("registry_incomplete");
        return this;
    }
    let mut positions: BTreeMap<String, Vec<&InstallationObservation>> = BTreeMap::new();
    for entry in &snapshot.observations {
        let Ok(path) = normalize(&entry.location) else {
            *this.counts.entry("invalid_position").or_default() += 1;
            continue;
        };
        if !path.starts_with(&root.path) {
            continue;
        }
        let tail = &path[root.path.len()..];
        if path.contains('%') || tail.is_empty() || tail.split('\\').count() > 3 {
            *this.counts.entry("outside_position_policy").or_default() += 1;
            continue;
        }
        positions.entry(path).or_default().push(entry);
    }
    // A disqualified-only position cannot promote any group. Keep its known
    // spelling only when it may conflict with a position carrying positive evidence.
    let eligible_spellings: BTreeSet<_> = positions
        .iter()
        .filter(|(_, entries)| entries.iter().any(|entry| entry.product.is_some()))
        .map(|(path, _)| path.to_lowercase())
        .collect();
    positions.retain(|path, entries| {
        if eligible_spellings.contains(&path.to_lowercase()) {
            return true;
        }
        *this
            .counts
            .entry("registrations_at_ineligible_position")
            .or_default() += entries.len();
        false
    });
    if positions.len() > MAX_POSITIONS {
        this.counts.insert("positions_over_budget", positions.len());
        this.withheld = Some("position_budget");
        return this;
    }
    for (requested, registrations) in positions {
        let Some((chain, handle)) = lease(&requested) else {
            this.unverified_spellings.insert(requested.to_lowercase());
            *this.counts.entry("position_unavailable").or_default() += 1;
            continue;
        };
        let Some(directory) = chain.last() else {
            this.unverified_spellings.insert(requested.to_lowercase());
            *this.counts.entry("position_identity_mismatch").or_default() += 1;
            continue;
        };
        if chain.first() != Some(root)
            || directory.identity.volume_id != root.identity.volume_id
            || root.identity.volume_instance.is_none()
            || directory.identity.volume_instance != root.identity.volume_instance
            || directory.identity.file_id == root.identity.file_id
            || !directory.path.eq_ignore_ascii_case(&requested)
        {
            this.unverified_spellings.insert(requested.to_lowercase());
            *this.counts.entry("position_identity_mismatch").or_default() += 1;
            continue;
        }
        let Some(relative) = directory.path.strip_prefix(&root.path) else {
            continue;
        };
        this.targets
            .entry(relative.replace('\\', "/"))
            .or_default()
            .push(Target {
                requested,
                chain,
                registrations,
                _lease: handle,
            });
    }
    this
}

fn related(a: &str, b: &str) -> bool {
    a == "."
        || b == "."
        || a == b
        || a.strip_prefix(b).is_some_and(|tail| tail.starts_with('/'))
        || b.strip_prefix(a).is_some_and(|tail| tail.starts_with('/'))
}

fn compatible(a: &ProductRegistration, b: &ProductRegistration) -> bool {
    a.display_name == b.display_name && a.publisher == b.publisher && a.version == b.version
}

impl<L> PinnedInstallations<'_, L> {
    pub(crate) fn wants(&self, relative: &str) -> bool {
        self.targets.contains_key(relative)
    }

    pub(crate) fn classify(
        &self,
        report: &Value,
        witnessed: &BTreeMap<String, Value>,
        mut recheck: impl FnMut(&str) -> Option<Vec<Directory>>,
    ) -> Value {
        let rows = |key: &str| {
            report[key]["candidates"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
        };
        let software: BTreeMap<_, _> = rows("software_candidates")
            .iter()
            .filter_map(|v| Some((v["relative_root"].as_str()?, v)))
            .collect();
        let projects = rows("projects");
        let groups = report["software_groups"]["groups"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let mut counts = self.counts.clone();
        let mut seen = BTreeSet::new();
        let mut decisions = Vec::new();
        for group in groups {
            let Some(path) = group["relative_root"].as_str() else {
                continue;
            };
            seen.insert(path);
            let checked = (|| -> Result<Value, &'static str> {
                if let Some(reason) = self.withheld {
                    return Err(reason);
                }
                let targets = self.targets.get(path).ok_or("no_exact_position")?;
                if targets.iter().any(|target| {
                    self.unverified_spellings
                        .contains(&target.requested.to_lowercase())
                }) {
                    return Err("registration_position_uncertain");
                }
                let candidate = software.get(path).ok_or("missing_group_observation")?;
                if candidate["direct_coverage"] != "completed"
                    || candidate["observed_gap_in_subtree"] != false
                    || report["coverage"].as_array().is_none_or(|coverage| {
                        coverage.iter().any(|entry| {
                            entry["relative_path"]
                                .as_str()
                                .is_some_and(|p| related(path, p))
                                && (entry["status"] == "gap"
                                    || entry["reason"] != "configured_depth")
                        })
                    })
                {
                    return Err("scope_incomplete");
                }
                if projects.iter().any(|entry| {
                    entry["relative_root"]
                        .as_str()
                        .is_some_and(|p| related(path, p))
                }) {
                    return Err("project_context");
                }
                let directory = &targets[0]
                    .chain
                    .last()
                    .ok_or("position_identity_mismatch")?
                    .identity;
                let observed = json!({"volume_id":directory.volume_id,"file_id":directory.file_id});
                if witnessed.get(path) != Some(&observed)
                    || targets.iter().any(|target| {
                        target.chain.last().is_none_or(|d| &d.identity != directory)
                            || recheck(&target.requested).as_ref() != Some(&target.chain)
                    })
                {
                    return Err("position_identity_changed");
                }
                let mut registered = targets
                    .iter()
                    .flat_map(|target| target.registrations.iter());
                let first = registered
                    .next()
                    .and_then(|entry| entry.product.as_ref())
                    .ok_or("registration_conflict")?;
                let mut digests = BTreeSet::from([first.key_digest.as_str()]);
                for entry in registered {
                    let p = entry
                        .product
                        .as_ref()
                        .filter(|p| compatible(first, p))
                        .ok_or("registration_conflict")?;
                    digests.insert(p.key_digest.as_str());
                }
                Ok(
                    json!({"display_name":first.display_name,"publisher":first.publisher,"version":first.version,
                    "registration_digests":digests,"directory_identity":directory}),
                )
            })();
            let (category, reason, proof) = match checked {
                Ok(p) => ("installed", VERIFIED, p),
                Err(reason) => ("unclassified", reason, Value::Null),
            };
            *counts.entry(reason).or_default() += 1;
            decisions.push(
                json!({"relative_root":path,"category":category,"reason":reason,"proof":proof}),
            );
        }
        let unmatched = self
            .targets
            .iter()
            .filter(|(path, _)| !seen.contains(path.as_str()));
        counts.insert("positions_without_top_group", unmatched.clone().count());
        counts.insert(
            "registrations_without_top_group",
            unmatched
                .flat_map(|(_, targets)| targets)
                .map(|target| target.registrations.len())
                .sum(),
        );
        json!({"policy":POLICY,"root_volume_instance":self.root_volume_instance,"registry_complete":self.snapshot.complete,"registry_fields_complete":self.snapshot.field_errors == 0,"registry_counts":self.snapshot.counts,
            "scope_counts":counts,"groups":decisions})
    }
}

#[cfg(test)]
mod tests;

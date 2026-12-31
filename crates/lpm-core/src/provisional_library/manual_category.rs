//! Append-only, identity-bound decisions for the normal candidate library.
use super::{
    current_catalog, digest, list_snapshot, open_location, report_snapshot, QualificationCatalog,
};
use crate::{err, migration, R};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const CATEGORIES: [&str; 7] = [
    "independent",
    "project",
    "archive",
    "model",
    "resource",
    "bundle",
    "unclassified",
];

pub(super) fn unsupported_identity() -> crate::CoreError {
    err(
        "ERR_LOCATION_UNAVAILABLE",
        "本次保存的观察缺少对象身份。请更新盘点后再改类别。",
    )
}

pub(super) fn canonical_instance(instance: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    if instance
        .strip_prefix("mount-")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(instance.to_owned());
    }
    open_location::saved_instance(instance).ok()
}

pub(super) fn physical_key(row: &Value, report: &Value) -> Option<Value> {
    let root = &row["root_identity"];
    let volume = root["volume_id"].as_str().filter(|s| !s.is_empty())?;
    let root_file = root["file_id"].as_str().filter(|s| !s.is_empty())?;
    if report["inventory"]["root_identity"] != *root {
        return None;
    }
    let family = row["source_family"].as_str()?;
    let (target, instance) = match family {
        "archive_files" | "model_files" => (
            &row["file_evidence"]["proof"]["file_identity"],
            report[family]["volume_instance"].as_str()?,
        ),
        "bundle_collections" | "resource_collections" => {
            let field = if family == "bundle_collections" {
                "bundle_evidence"
            } else {
                "resource_evidence"
            };
            (
                &row[field]["proof"]["directory_identity"],
                report[family]["volume_instance"].as_str()?,
            )
        }
        "software_names" | "project_names" => {
            let relative = row["relative_group_path"].as_str()?;
            let id = digest(
                json!([volume, root_file, family, relative])
                    .to_string()
                    .as_bytes(),
            );
            if row["provisional_id"] != id {
                return None;
            }
            let walk = &report["manual_category_directory_identities"];
            let instance = walk["volume_instance"]
                .as_str()
                .or_else(|| {
                    report["automatic_installed_classification"]["root_volume_instance"].as_str()
                })
                .or_else(|| report["archive_files"]["volume_instance"].as_str())?;
            let proof = open_location::group_proof(report, family, relative, root).ok();
            let observation = walk["directories"]
                .get(relative)
                .filter(|value| value.is_object())
                .or_else(||(family=="software_names"&&row["independent_pin_nested_witness"]==true)
                    .then(||super::exclusive_components::independent_pin::nested_receipt(report,relative,root)).flatten());
            // Both kinds of evidence, when present, must refer to one object.
            if let (Some(found), Some(proof)) = (observation, proof) {
                if found["file_id"] != proof["file_id"] || found["volume_id"] != proof["volume_id"]
                {
                    return None;
                }
            }
            (observation.or(proof)?, instance)
        }
        _ => return None,
    };
    let instance = canonical_instance(instance)?;
    if target["volume_id"] != volume {
        return None;
    }
    if let Some(own_instance) = target["volume_instance"].as_str() {
        if canonical_instance(own_instance)? != instance {
            return None;
        }
    }
    let target_file = target["file_id"].as_str().filter(|s| !s.is_empty())?;
    Some(json!([volume, root_file, instance, target_file]))
}

fn object_key(row: &Value, report: &Value) -> Option<String> {
    let physical = physical_key(row, report)?;
    let family = row["source_family"].as_str()?;
    // Archive/model observations share the physical-file stable-ID domain.
    let domain = if family == "model_files" { "archive_files" } else { family };
    Some(digest(json!([physical, domain]).to_string().as_bytes()))
}

pub(super) fn current<'a>(row: &Value, summaries: &[Value], original: &'a Value) -> Option<String> {
    let summary = summaries
        .iter()
        .find(|report| report["report_digest"] == row["last_report_digest"])?;
    if summary["root_path"] != original["root_path"]
        || summary["root_identity"] != row["root_identity"]
    {
        return None;
    }
    object_key(row, original)
}

fn latest(tx: &Transaction<'_>, id: &str, key: &str) -> R<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT category FROM provisional_category_decisions
           WHERE candidate_id=?1 AND object_key=?2 AND NOT EXISTS (SELECT 1 FROM provisional_undo_events u WHERE u.target_revision=provisional_category_decisions.revision AND u.target_kind='category' AND u.candidate_id=provisional_category_decisions.candidate_id AND u.object_key=provisional_category_decisions.object_key) ORDER BY revision DESC LIMIT 1",
            params![id, key],
            |row| row.get(0),
        )
        .optional()?)
}

pub(super) fn project(tx: &Transaction<'_>, items: &mut [Value], summaries: &[Value]) -> R<()> {
    let mut originals = BTreeMap::new();
    for row in items {
        let key = row["last_report_digest"]
            .as_str()
            .ok_or_else(unsupported_identity)?;
        let id = row["provisional_id"]
            .as_str()
            .ok_or_else(unsupported_identity)?;
        if !originals.contains_key(key) {
            originals.insert(key.to_owned(), report_snapshot(tx, key)?);
        }
        let key = current(row, summaries, &originals[key]);
        let decision = if let Some(key) = key.as_deref() {
            latest(tx, id, key)?
        } else {
            None
        };
        if let Some(key)=key.as_deref() {
            let history:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM provisional_category_decisions WHERE candidate_id=?1 AND object_key=?2)",params![id,key],|r|r.get(0))?;
            row["manual_category_available"] = json!(true);
            if history { row["manual_decision_history"]=json!(true); }
        }
        if let Some(category) = decision {
            row["manual_category"] = json!(category);
        }
    }
    Ok(())
}

/// Preserve an edited name-group's stable display ID when an independently
/// verified automatic directory collection would otherwise hide it. Match
/// the saved physical identity, not merely its path or name; keep both
/// original observation and new collection evidence unchanged in storage.
pub(super) fn retain_absorbed_decisions(
    tx: &Transaction<'_>,
    items: &mut [Value],
    before: &[Value],
) -> R<()> {
    let mut originals = BTreeMap::new();
    for prior in before {
        let Some(id) = prior["provisional_id"].as_str() else { continue };
        if (prior.get("manual_category").is_none() && prior.get("manual_ignored").is_none() && prior.get("manual_decision_history").is_none())
            || !matches!(prior["source_family"].as_str(), Some("project_names" | "software_names"))
            || items.iter().any(|item| item["provisional_id"] == id)
        { continue }
        let Some(report) = prior["last_report_digest"].as_str() else { continue };
        if !originals.contains_key(report) {
            originals.insert(report.to_owned(), report_snapshot(tx, report)?);
        }
        let Some(physical) = physical_key(prior, &originals[report]) else { continue };
        // Existing project/bundle precedence already selected visible items.
        let mut matching = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if !matches!(item["source_family"].as_str(), Some("resource_collections" | "bundle_collections"))
                || item["root_identity"] != prior["root_identity"]
                || item["relative_group_path"] != prior["relative_group_path"]
            { continue }
            let Some(report) = item["last_report_digest"].as_str() else { continue };
            if !originals.contains_key(report) {
                originals.insert(report.to_owned(), report_snapshot(tx, report)?);
            }
            if physical_key(item, &originals[report]).as_ref() == Some(&physical) {
                matching.push(index);
            }
        }
        // An ambiguous or separately edited collection is not silently
        // assigned a decision made for a different row.
        if matching.len() != 1 { continue }
        let index = matching[0];
        if items[index].get("manual_category").is_some() || items[index].get("manual_ignored").is_some() || items[index].get("manual_decision_history").is_some() { continue }
        let collection = items[index].clone();
        items[index] = prior.clone();
        // A retained identity must not freeze the old automatic classification.
        // The exact-current same-object collection can supply the effective
        // automatic category; a separate manual category still has priority.
        items[index]["normal_effective_collection_category"] = collection["category"].clone();
        items[index]["manual_category_current_collection"] = collection;
    }
    Ok(())
}

/// Exactly the existing single-category decision, with its own revision, in a
/// caller-owned transaction. Batch processing never calls the single RPC N times.
pub(super) fn edit_in_tx(tx:&Transaction<'_>,listing:&Value,id:&str,category:&str,revision:i64)->R<Value>{
    let row = open_location::unique(&listing["items"], "provisional_id", id)?;
    if row["source_family"]=="manual_items" {
        let result=super::manual_items::edit(tx,id,"category",category,revision)?;
        return Ok(result);
    }
    let report = row["last_report_digest"]
        .as_str()
        .ok_or_else(unsupported_identity)?;
    let original = report_snapshot(tx, report)?;
    let summaries = listing["reports"]
        .as_array()
        .ok_or_else(unsupported_identity)?;
    let key = current(row, summaries, &original).ok_or_else(unsupported_identity)?;
    edit_bound_observation_in_tx(tx,id,category,revision,&key,report)
}

/// Used only after the ordinary snapshot/identity has been checked in this
/// transaction. Reusing the checked report key avoids rereading large scan
/// reports for each individual row of a selected batch.
pub(super) fn edit_bound_observation_in_tx(tx:&Transaction<'_>,id:&str,category:&str,revision:i64,key:&str,report:&str)->R<Value>{
    let previous = latest(tx, id, key)?;
    if previous.as_deref() == Some(category) {
        return Ok(json!({"manual_category":category,"global_revision":revision}));
    }
    let next = revision
        .checked_add(1)
        .ok_or_else(|| err("ERR_DB_INCOMPATIBLE", "台账修订号越界。"))?;
    tx.execute(
        "INSERT INTO provisional_category_decisions
            (revision,candidate_id,object_key,report_digest,category,previous_manual_category,decided_at)
         VALUES(?1,?2,?3,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![next,id,key,report,category,previous],
    )?;
    if tx.execute(
        "UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
          WHERE id=1 AND global_revision=?2",
        params![next,revision],
    )? != 1 {
        return Err(err("ERR_STALE_REVISION", "项目库已有更新。请刷新后再改类别。"));
    }
    Ok(json!({"manual_category":category,"global_revision":next}))
}

impl QualificationCatalog {
    pub fn valid_manual_category(category: &str) -> bool {
        CATEGORIES.contains(&category)
    }
    /// Save a decision only for an item in the current normal-library snapshot.
    pub fn change_candidate_category(
        &self,
        id: &str,
        category: &str,
        expected_revision: i64,
    ) -> R<Value> {
        if !open_location::stable_id(id)
            || !Self::valid_manual_category(category)
            || expected_revision < 1
        {
            return Err(err("ERR_VALIDATION", "人工改类别请求无效。"));
        }
        self.ensure_current()?;
        let mut connection = current_catalog(&self.data, true)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data, &self.guard)?;
        let revision: i64 = tx.query_row(
            "SELECT global_revision FROM catalog_meta WHERE id=1",
            [],
            |r| r.get(0),
        )?;
        if revision != expected_revision {
            return Err(err(
                "ERR_STALE_REVISION",
                "项目库已有更新。请刷新后再改类别。",
            ));
        }
        let listing = list_snapshot(&tx, true)?;
        let result=edit_in_tx(&tx,&listing,id,category,revision)?;
        migration::verify_path(&self.data,&self.guard)?;
        tx.commit()?;
        Ok(result)
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;
    use std::{fs, path::Path};
    #[cfg(target_os = "linux")]
    use std::os::fd::AsRawFd;

    fn save(catalog: &QualificationCatalog, root: &Path) {
        let id = pandian_scanner::observe_item_identity(root).unwrap();
        #[cfg(target_os = "linux")]
        let instance = {
            let file = fs::File::open(root).unwrap();
            let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd())).unwrap();
            let mount = info.lines().find_map(|line| line.strip_prefix("mnt_id:")).unwrap().trim();
            format!("mount-{mount}")
        };
        #[cfg(windows)]
        let instance = {
            let drive = root.components().next().unwrap().as_os_str().to_string_lossy();
            let output = std::process::Command::new("mountvol.exe")
                .arg(format!("{drive}\\")).arg("/L").output().unwrap();
            assert!(output.status.success());
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        };
        let report = crate::shallow_project_preview::observe_expected_root_with_archives(
            root,
            &id,
            &instance,
            &mut |_, _| {},
        )
        .unwrap();
        catalog.save(&report).unwrap();
    }

    fn row<'a>(view: &'a Value, field: &str, value: &str) -> &'a Value {
        open_location::unique(&view["items"], field, value).unwrap()
    }

    fn rev(view: &Value) -> i64 {
        view["global_revision"].as_i64().unwrap()
    }

    #[test]
    fn manual_category_persists_through_rescan_but_does_not_follow_same_path_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("scan");
        let db = temp.path().join("catalog");
        fs::create_dir(&db).unwrap();
        for directory in ["a/Same", "b/Same"] {
            fs::create_dir_all(root.join(directory)).unwrap();
            fs::write(
                root.join(directory).join("package.json"),
                b"name only observation",
            )
            .unwrap();
        }
        crate::initialize(&db).unwrap();
        let catalog = QualificationCatalog::open(&db).unwrap();
        save(&catalog, &root);
        let original = catalog.list_normal_roles().unwrap();
        let original_a = row(&original, "relative_group_path", "a/Same");
        let id = original_a["provisional_id"].as_str().unwrap();
        assert_eq!(original_a["manual_category_available"], true);
        assert_eq!(original_a["category"], "unclassified");
        assert!(catalog
            .change_candidate_category(id, "component", rev(&original))
            .is_err());
        assert!(catalog
            .change_candidate_category(&"0".repeat(64), "model", rev(&original))
            .is_err());
        assert_eq!(
            catalog
                .change_candidate_category(id, "model", rev(&original) - 1)
                .unwrap_err()
                .code,
            "ERR_STALE_REVISION"
        );
        let first = catalog
            .change_candidate_category(id, "model", rev(&original))
            .unwrap();
        let second = catalog
            .change_candidate_category(id, "project", rev(&first))
            .unwrap();
        assert_eq!(
            catalog
                .change_candidate_category(id, "project", rev(&second))
                .unwrap(),
            second
        );
        drop(catalog);
        let catalog = QualificationCatalog::open(&db).unwrap();
        let reopened = catalog.list_normal_roles().unwrap();
        let same = row(&reopened, "relative_group_path", "a/Same");
        assert_eq!(same["manual_category"], "project");
        assert_eq!(same["category"], "unclassified");
        assert_eq!(same["group_evidence"], original_a["group_evidence"]);
        assert!(row(&reopened, "relative_group_path", "b/Same")
            .get("manual_category")
            .is_none());
        fs::write(root.join("new-note.txt"), b"new scan marker").unwrap();
        save(&catalog, &root);
        let rescanned = catalog.list_normal_roles().unwrap();
        let same = row(&rescanned, "relative_group_path", "a/Same");
        assert_eq!(same["manual_category"], "project");
        assert_ne!(same["last_report_digest"], original_a["last_report_digest"]);
        fs::rename(root.join("a/Same"), temp.path().join("old-physical-object")).unwrap();
        fs::create_dir(root.join("a/Same")).unwrap();
        fs::write(
            root.join("a/Same/package.json"),
            b"replacement with same name",
        )
        .unwrap();
        save(&catalog, &root);
        let rescanned = catalog.list_normal_roles().unwrap();
        let replacement = row(&rescanned, "relative_group_path", "a/Same");
        assert_eq!(replacement["provisional_id"], id);
        assert!(replacement.get("manual_category").is_none());
        let c = current_catalog(&db, false).unwrap();
        let history = c.prepare("SELECT category,previous_manual_category FROM provisional_category_decisions ORDER BY revision")
            .unwrap().query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?))).unwrap()
            .collect::<rusqlite::Result<Vec<_>>>().unwrap();
        assert_eq!(
            history,
            vec![
                ("model".into(), None),
                ("project".into(), Some("model".into()))
            ]
        );
        assert_eq!(
            original["items"].as_array().unwrap().len(),
            rescanned["items"].as_array().unwrap().len()
        );
    }

    #[test]
    fn manual_category_follows_file_identity_across_rename_without_duplicate_records() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("scope");
        let db = temp.path().join("catalog");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&db).unwrap();
        let file = root.join("old.gguf");
        fs::write(
            &file,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf"
            )),
        )
        .unwrap();
        crate::initialize(&db).unwrap();
        let catalog = QualificationCatalog::open(&db).unwrap();
        save(&catalog, &root);
        let original = catalog.list_normal_roles().unwrap();
        let candidate = row(&original, "relative_file_path", "old.gguf");
        let id = candidate["provisional_id"].as_str().unwrap();
        assert_eq!(candidate["category"], "model");
        catalog
            .change_candidate_category(id, "resource", rev(&original))
            .unwrap();
        fs::rename(file, root.join("new.gguf")).unwrap();
        save(&catalog, &root);
        let current = catalog.list_normal_roles().unwrap();
        let renamed = row(&current, "relative_file_path", "new.gguf");
        assert_eq!(renamed["provisional_id"], id);
        assert_eq!(renamed["manual_category"], "resource");
        assert_eq!(renamed["category"], "model");
        assert_eq!(renamed["file_evidence"]["proof"]["format"], "gguf");
        assert_eq!(current["items"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn manual_category_survives_a_new_same_identity_obsidian_collection() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("scope");
        let db = temp.path().join("catalog");
        let vault = root.join("ManualVault");
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir(&db).unwrap();
        fs::write(vault.join("package.json"), b"name-only observation").unwrap();
        crate::initialize(&db).unwrap();
        let catalog = QualificationCatalog::open(&db).unwrap();
        save(&catalog, &root);
        let before = catalog.list_normal_roles().unwrap();
        let original = row(&before, "relative_group_path", "ManualVault");
        let id = original["provisional_id"].as_str().unwrap();
        assert_eq!(original["category"], "unclassified");
        catalog.change_candidate_category(id, "project", rev(&before)).unwrap();
        fs::create_dir(vault.join(".obsidian")).unwrap();
        fs::write(vault.join(".obsidian/app.json"), b"{}").unwrap();
        fs::write(vault.join("note.md"), b"CONTROLLED TEST NOTE").unwrap();
        save(&catalog, &root);
        let after = catalog.list_normal_roles().unwrap();
        let edited = row(&after, "provisional_id", id);
        assert_eq!(edited["manual_category"], "project");
        assert_eq!(edited["manual_category_current_collection"]["category"], "resource");
        assert_eq!(edited["group_evidence"], original["group_evidence"]);
        assert_eq!(after["items"].as_array().unwrap().iter().filter(|v| v["relative_group_path"] == "ManualVault").count(), 1);
        drop(catalog);
        let catalog = QualificationCatalog::open(&db).unwrap();
        let reopened = catalog.list_normal_roles().unwrap();
        assert_eq!(row(&reopened, "provisional_id", id)["manual_category"], "project");
    }

    #[test]
    fn manual_category_stays_on_file_when_observed_family_changes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("scope");
        let db = temp.path().join("catalog");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&db).unwrap();
        let zip = root.join("test.zip");
        // A valid empty ZIP container, no payload.
        fs::write(&zip, [0x50,0x4b,0x05,0x06,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]).unwrap();
        crate::initialize(&db).unwrap();
        let catalog = QualificationCatalog::open(&db).unwrap();
        save(&catalog, &root);
        let before = catalog.list_normal_roles().unwrap();
        let original = row(&before, "relative_file_path", "test.zip");
        let id = original["provisional_id"].as_str().unwrap();
        catalog.change_candidate_category(id, "resource", rev(&before)).unwrap();
        // Same physical file, new format/extension; no distinct file created.
        let next = root.join("test.gguf");
        fs::rename(&zip, &next).unwrap();
        fs::write(&next, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf"))).unwrap();
        save(&catalog, &root);
        let after = catalog.list_normal_roles().unwrap();
        let edited = row(&after, "provisional_id", id);
        assert_eq!(edited["relative_file_path"], "test.gguf");
        assert_eq!(edited["source_family"], "model_files");
        assert_eq!(edited["category"], "model");
        assert_eq!(edited["manual_category"], "resource");
        assert_eq!(after["items"].as_array().unwrap().len(), 1);
    }

}

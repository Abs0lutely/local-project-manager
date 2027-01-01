//! Durable, explicitly unclassified name observations. These are not formal
//! assets, deployments, entrypoints, review decisions, or verified ownership.
use crate::{
    connection, err, migration,
    shallow_project_preview::{observe_shallow_report, TrustedShallowReport},
    R,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub(crate) const INSTALLED_POLICY: &str = "windows_installed_directory_v1";
pub(crate) const INSTALLED_VERIFIED: &str = "verified_install_registration_and_directory";

pub(crate) fn known_installed_component(proof:&Value)->bool{component_roles::is_known_component(proof)}

fn verified_installation_proof(proof: &Value, root: &Value) -> bool {
    let directory = &proof["directory_identity"];
    let Some(digests) = proof["registration_digests"].as_array() else { return false };
    directory["volume_id"] == root["volume_id"]
        && required_text(directory, "file_id").is_ok()
        && directory["file_id"] != root["file_id"]
        && required_text(directory, "volume_instance").is_ok()
        && ["display_name", "publisher", "version"].iter().all(|field|
            required_text(proof, field).is_ok_and(|value| value.len() <= 256 && !value.chars().any(char::is_control)))
        && !digests.is_empty()
        && digests.iter().all(|id|
            id.as_str().is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))))
        && proof.get("independent_entry").is_none_or(|v| !known_installed_component(proof)&&crate::automatic_independent_entry::valid(v,proof,root))
        && proof.get("registration_sources").is_none_or(|v| {
            v.as_array().is_some_and(|sources| {
                sources.len() == digests.len() && sources.iter().zip(digests).all(|(source, digest)| {
                    source["key_digest"] == *digest
                        && matches!(source["kind"].as_str(), Some("msi_guid" | "traditional_uninstall_registration"))
                        && source.get("position_source").is_none_or(|position|
                            source["kind"]=="msi_guid"&&position=="named_msi_product_key_path_version")
                })
            })
        })
}

fn invalid_report() -> crate::CoreError {
    err("ERR_INTERNAL", "浅查观察报告结构不一致；未保存任何候选。")
}
fn invalid_request() -> crate::CoreError {
    err("ERR_VALIDATION", "暂定库请求字段无效。")
}
fn required_text<'a>(v: &'a Value, field: &str) -> R<&'a str> {
    v[field]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid_report)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn decode(text: &str) -> R<Value> {
    serde_json::from_str(text).map_err(|_| err("ERR_DB_INCOMPATIBLE", "已保存的暂定观察格式无效。"))
}

fn current_catalog(data: &Path, write: bool) -> R<Connection> {
    let c = connection(data, write)?;
    if migration::version(&c)? != migration::CURRENT {
        return Err(err("ERR_DB_INCOMPATIBLE", "暂定库需要先明确升级现有台账。"));
    }
    Ok(c)
}

#[derive(Debug)]
struct Group {
    family: &'static str,
    relative_root: String,
    evidence: Value,
}

/// Both group and member evidence derive only from the internal collector.
/// If grouping was withheld, keep the full original report but don't invent
/// a fallback group. Verify normal group coverage against its source rows.
fn observed_groups(report: &Value, root: &Value) -> R<Vec<Group>> {
    let mut result = Vec::new();
    for (family, raw_key, groups_key) in [
        ("project_names", "projects", "project_groups"),
        ("software_names", "software_candidates", "software_groups"),
    ] {
        let raw = &report[raw_key];
        let projected = &report[groups_key];
        if raw["root_identity"] != *root
            || projected["root_identity"] != *root
            || raw["inventory_scope_complete"] != report["inventory"]["scope_complete"]
            || !raw["deferred"].is_array()
        {
            return Err(invalid_report());
        }
        let entries = raw["candidates"].as_array().ok_or_else(invalid_report)?;
        let groups = projected["groups"].as_array().ok_or_else(invalid_report)?;
        if projected["observed_candidate_count"].as_u64() != Some(entries.len() as u64) {
            return Err(invalid_report());
        }
        match projected["state"].as_str() {
            Some("unavailable") if groups.is_empty() => continue,
            Some("grouped") => {}
            _ => return Err(invalid_report()),
        }
        if projected["group_count"].as_u64() != Some(groups.len() as u64)
            || projected["nested_candidate_count"].as_u64()
                != entries.len().checked_sub(groups.len()).map(|n| n as u64)
        {
            return Err(invalid_report());
        }
        let mut by_path = BTreeMap::new();
        for candidate in entries {
            let path = required_text(candidate, "relative_root")?;
            if by_path.insert(path, candidate).is_some() {
                return Err(invalid_report());
            }
        }
        let mut seen = BTreeSet::new();
        for group in groups {
            let path = required_text(group, "relative_root")?;
            let members = group["members"].as_array().ok_or_else(invalid_report)?;
            let mut observations = Vec::with_capacity(members.len());
            let mut has_root = false;
            for member in members {
                let member_path = required_text(member, "relative_root")?;
                let candidate = by_path.get(member_path).ok_or_else(invalid_report)?;
                if !seen.insert(member_path) {
                    return Err(invalid_report());
                }
                has_root |= member_path == path;
                observations.push(*candidate);
            }
            if !has_root {
                return Err(invalid_report());
            }
            result.push(Group {
                family,
                relative_root: path.to_owned(),
                evidence: json!({
                    "group":group,
                    "observed_members":observations,
                    "boundary_policy":projected.get("boundary_policy")
                }),
            });
        }
        if seen.len() != entries.len() {
            return Err(invalid_report());
        }
    }
    Ok(result)
}

/// Atomically persist the actual fresh R4-derived report, plus one provisional
/// row per group and source. No public deserializing constructor accepts a
/// report from CLI/renderer input. History is content-addressed; incomplete
/// and empty observations may update/add evidence, never erase unseen rows.
fn persist(data: &Path, observed: &TrustedShallowReport, guard: Option<&std::fs::File>) -> R<Value> {
    persist_stoppable(data,observed,guard,None)
}
fn persist_stoppable(data:&Path,observed:&TrustedShallowReport,guard:Option<&std::fs::File>,stop:Option<&crate::volume_project_preview::ScanCancellation>)->R<Value>{
    use crate::volume_project_preview::{check_scan,scan_canceled};
    check_scan(stop)?;
    let report = observed.as_json();
    let identity = &report["inventory"]["root_identity"];
    let volume = required_text(identity, "volume_id")?;
    let file = required_text(identity, "file_id")?;
    let root_path = required_text(&report, "root_path")?;
    if report["inventory"]["scope_complete"].as_bool().is_none() || !report["coverage"].is_array() {
        return Err(invalid_report());
    }
    let mut groups = observed_groups(&report, identity)?;
    check_scan(stop)?;
    let files=archive_files::validated(report,identity)?;
    check_scan(stop)?;
    let resources=resource_collections::validated(report,identity)?;
    check_scan(stop)?;
    let bundles=bundle_collections::prepare(report,identity)?;
    let text = report.to_string();
    let report_digest = digest(text.as_bytes());
    // Persist the real automatic decision as versioned evidence in the
    // existing v10 model. The legacy category remains unclassified until a
    // distinct manual confirmation model exists. Never turn a candidate into
    // a formal asset or rewrite an older original report.
    if let Some(classification)=report.get("automatic_project_classification") {
        if classification["policy"]!=crate::automatic_python_classification::POLICY{return Err(invalid_report());}
        let mut by_path=BTreeMap::new();
        for row in classification["groups"].as_array().ok_or_else(invalid_report)? {
            let path=required_text(row,"relative_root")?;
            if !matches!(row["category"].as_str(),Some("project"|"unclassified"))||
                row["reason"].as_str().is_none()||row["category"]=="project"&&!row["proof"].is_object()||
                by_path.insert(path,row).is_some(){return Err(invalid_report());}
        }
        for g in groups.iter_mut().filter(|g|g.family=="project_names") {
            let row=by_path.remove(g.relative_root.as_str()).ok_or_else(invalid_report)?;
            let mut bound=row.clone();
            bound["policy"]=classification["policy"].clone();
            bound["basis_report_digest"]=json!(report_digest);
            g.evidence["automatic_classification"]=bound;
        }
        if !by_path.is_empty(){return Err(invalid_report());}
    }
    rust_project_roles::bind(&mut groups,report,identity,&report_digest)?;
    portable_roles::bind(&mut groups,report,identity,&report_digest)?;
    node_project_roles::bind(&mut groups,report,identity,&report_digest)?;
    let mut installed_instance = None;
    if let Some(classification) = report.get("automatic_installed_classification") {
        let instance = required_text(classification, "root_volume_instance")?;
        installed_instance = Some(instance);
        if classification["policy"] != INSTALLED_POLICY
            || !classification["registry_complete"].is_boolean()
            || !classification["registry_fields_complete"].is_boolean()
            || !classification["registry_counts"].is_object()
            || !classification["scope_counts"].is_object()
        {
            return Err(invalid_report());
        }
        let mut by_path = BTreeMap::new();
        for row in classification["groups"].as_array().ok_or_else(invalid_report)? {
            let path = required_text(row, "relative_root")?;
            let reason = required_text(row, "reason")?;
            let valid = match row["category"].as_str() {
                Some("installed") => classification["registry_complete"] == true
                    && reason == INSTALLED_VERIFIED && verified_installation_proof(&row["proof"], identity)
                    && row["proof"]["directory_identity"]["volume_instance"] == instance,
                Some("unclassified") => reason != INSTALLED_VERIFIED && row["proof"].is_null(),
                _ => false,
            };
            if !valid || by_path.insert(path, row).is_some() { return Err(invalid_report()); }
        }
        for group in groups.iter_mut().filter(|g| g.family == "software_names") {
            let mut bound = by_path.remove(group.relative_root.as_str()).ok_or_else(invalid_report)?.clone();
            bound["policy"] = json!(INSTALLED_POLICY);
            bound["basis_report_digest"] = json!(report_digest);
            group.evidence["automatic_installed_classification"] = bound;
        }
        if !by_path.is_empty() { return Err(invalid_report()); }
    }
    check_scan(stop)?;
    if let Some(guard) = guard { migration::verify_path(data, guard)?; }
    let mut c = current_catalog(data, true)?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_scan(stop)?;
    if let Some(guard) = guard { migration::verify_path(data, guard)?; }
    if let Some(instance) = installed_instance {
        // v10's stable keys predate GUID evidence. Refuse a colliding physical
        // volume rather than overwrite or merge a previously witnessed scope.
        let collision: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM provisional_shallow_reports
               WHERE root_volume_id=?1 AND root_file_id=?2
               AND json_extract(report_json,'$.automatic_installed_classification.root_volume_instance')
                   <> ?3 COLLATE NOCASE)",
            params![volume,file,instance], |row|row.get(0),
        )?;
        if collision {
            return Err(err("ERR_STALE_REVISION", "盘符物理卷与已有暂定观察冲突；未合并或覆盖。"));
        }
    }
    let previous: i64 = tx.query_row(
        "SELECT global_revision FROM catalog_meta WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    let revision = previous
        .checked_add(1)
        .ok_or_else(|| err("ERR_DB_INCOMPATIBLE", "台账修订号越界。"))?;
    let seen: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| {
        r.get(0)
    })?;
    let stored = tx.execute(
        "INSERT INTO provisional_shallow_reports(report_digest,root_volume_id,root_file_id,root_path,report_json,first_seen,last_seen,last_seen_revision)
         VALUES(?1,?2,?3,?4,?5,?6,?6,?7)
         ON CONFLICT(report_digest) DO UPDATE SET last_seen=excluded.last_seen,last_seen_revision=excluded.last_seen_revision
         WHERE root_volume_id=excluded.root_volume_id AND root_file_id=excluded.root_file_id
           AND root_path=excluded.root_path AND report_json=excluded.report_json",
        params![report_digest, volume, file, root_path, text, seen, revision],
    )?;
    if stored != 1 {
        return Err(invalid_report());
    }
    let mut inserted = 0;
    let mut revisited = 0;
    for g in &mut groups {
        check_scan(stop)?;
        // Exact path within one physical observation root and one source
        // family, not a claim that a product persists there. Project and
        // executable-name evidence never become one silently merged entity.
        let provisional_id = digest(
            json!([volume, file, g.family, g.relative_root])
                .to_string()
                .as_bytes(),
        );
        let added = tx.execute(
            "INSERT INTO provisional_shallow_candidates(provisional_id,root_volume_id,root_file_id,source_family,relative_group_path,group_evidence_json,last_report_digest,first_seen,last_seen,last_seen_revision)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8,?9)
             ON CONFLICT(root_volume_id,root_file_id,source_family,relative_group_path) DO NOTHING",
            params![provisional_id, volume, file, g.family, g.relative_root, g.evidence.to_string(), report_digest, seen, revision],
        )?;
        if added == 1 {
            inserted += 1;
        } else {
            // A legacy name-only re-observation does not revalidate source
            // structure. Retain its previous automatic classification with
            // the original proof-report digest, not falsely as new evidence.
            // A new normal classified report explicitly replaces only the
            // automatic observation, never the category/first_seen or formal data.
            let proof_key = if g.family == "project_names" {
                "automatic_classification"
            } else {
                "automatic_installed_classification"
            };
            if g.evidence.get(proof_key).is_none() {
                let text:String=tx.query_row(
                    "SELECT group_evidence_json FROM provisional_shallow_candidates WHERE provisional_id=?1",
                    params![provisional_id],|r|r.get(0))?;
                let old=decode(&text)?;
                if let Some(proof)=old.get(proof_key) {
                    g.evidence[proof_key]=proof.clone();
                }
            }
            if g.family=="project_names"&&g.evidence.get("automatic_rust_classification").is_none(){
                let text:String=tx.query_row("SELECT group_evidence_json FROM provisional_shallow_candidates WHERE provisional_id=?1",params![provisional_id],|r|r.get(0))?;
                if let Some(prior)=decode(&text)?.get("automatic_rust_classification"){g.evidence["automatic_rust_classification"]=prior.clone();}
            }
            if g.family=="project_names"&&g.evidence.get("automatic_node_classification").is_none(){
                let text:String=tx.query_row("SELECT group_evidence_json FROM provisional_shallow_candidates WHERE provisional_id=?1",params![provisional_id],|r|r.get(0))?;
                if let Some(prior)=decode(&text)?.get("automatic_node_classification"){g.evidence["automatic_node_classification"]=prior.clone();}
            }
            if g.family=="software_names"&&g.evidence.get("automatic_portable_classification").is_none()&&g.evidence["portable_observation"]!="not_confirmed"{
                let text:String=tx.query_row("SELECT group_evidence_json FROM provisional_shallow_candidates WHERE provisional_id=?1",params![provisional_id],|r|r.get(0))?;
                let old=decode(&text)?;
                let current=&report["manual_category_directory_identities"]["directories"][&g.relative_root];
                if let Some(prior)=old.get("automatic_portable_classification"){
                    if current.is_null()||current==&prior["proof"]["directory_identity"]{g.evidence["automatic_portable_classification"]=prior.clone();}
                }else if let Some(prior)=old.get("portable_last_not_confirmed"){
                    if current.is_null()||current==&prior["directory_identity"]{g.evidence["portable_last_not_confirmed"]=prior.clone();}
                }
            }
            let n = tx.execute(
                "UPDATE provisional_shallow_candidates SET group_evidence_json=?1,last_report_digest=?2,last_seen=?3,last_seen_revision=?4
                 WHERE root_volume_id=?5 AND root_file_id=?6 AND source_family=?7 AND relative_group_path=?8 AND provisional_id=?9",
                params![g.evidence.to_string(),report_digest,seen,revision,volume,file,g.family,g.relative_root,provisional_id],
            )?;
            if n != 1 {
                return Err(invalid_report());
            }
            revisited += 1;
        }
    }
    check_scan(stop)?;
    let (file_inserted,file_revisited)=archive_files::persist(&tx,identity,&files,&report_digest,&seen,revision)?;
    check_scan(stop)?;
    let (dir_inserted,dir_revisited)=resource_collections::persist(&tx,identity,&resources,&report_digest,&seen,revision)?;
    check_scan(stop)?;
    let (bundle_inserted,bundle_revisited)=bundle_collections::persist(&tx,identity,&bundles,&report_digest,&seen,revision)?;
    check_scan(stop)?;
    inserted+=file_inserted+dir_inserted+bundle_inserted; revisited+=file_revisited+dir_revisited+bundle_revisited;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=?2 WHERE id=1 AND global_revision=?3",
                  params![revision,seen,previous])? != 1 {
        return Err(err("ERR_STALE_REVISION", "暂定观察保存时台账修订号已改变。"));
    }
    if let Some(guard) = guard { migration::verify_path(data, guard)?; }
    // The CAS immediately before the single SQLite commit is the stop/commit
    // boundary. A preceding stop rolls back this entire transaction; a
    // subsequent stop preserves only this truly complete atomic receipt.
    let _commit=stop.map(|stop|stop.begin_atomic_commit().map_err(|_|scan_canceled())).transpose()?;
    tx.commit()?;
    Ok(json!({
        "report_digest":report_digest,
        "root_identity":identity,
        "root_path":root_path,
        "scope_complete":report["inventory"]["scope_complete"],
        "candidates_observed":groups.len()+file_inserted+file_revisited+dir_inserted+dir_revisited+bundle_inserted+bundle_revisited,
        "inserted":inserted,
        "revisited":revisited,
        "category":"unclassified",
        "global_revision":revision,
        "formal_assets_registered":0
    }))
}

fn import_shallow(data: &Path, p: &Value) -> R<Value> {
    crate::scan_jobs::object(p, &["root"])?;
    let root = p["root"]
        .as_str()
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .ok_or_else(invalid_request)?;
    // Refuse absent/old catalogue before scanning. No implicit creation or
    // upgrade. The writable open is checked again after the read-only scan.
    drop(current_catalog(data, false)?);
    persist(data, &observe_shallow_report(root)?, None)
}

mod component_roles;
mod launch;
mod launch_cwd;
pub use launch_cwd::LaunchCwdSelection;
mod manual_entry;
mod archive_files;
mod resource_collections;
mod bundle_collections;
mod rust_project_roles;
pub(crate) mod portable_roles;
mod node_project_roles;
mod open_location;
mod manual_category;
mod batch_category;
mod batch_visibility;
mod manual_visibility;
mod exclusive_components;
pub(crate) use exclusive_components::ordinary_component_draft_item;
mod manual_items;
mod manual_undo;
mod refresh_observation;

fn list(data: &Path, p: &Value) -> R<Value> {
    list_with_roles(data, p, false)
}

fn list_with_roles(data: &Path, p: &Value, normal_roles: bool) -> R<Value> {
    crate::scan_jobs::object(p, &[])?;
    let mut c = current_catalog(data, false)?;
    // One SQLite read transaction, so candidate pointers and report summaries
    // cannot be observed at different revisions.
    let tx = c.transaction()?;
    let listing = list_snapshot(&tx, normal_roles)?;
    tx.commit()?;
    Ok(listing)
}

fn list_snapshot(tx: &rusqlite::Transaction<'_>, normal_roles: bool) -> R<Value> {
    let mut items = {
        let mut q = tx.prepare(
            "SELECT provisional_id,root_volume_id,root_file_id,source_family,relative_group_path,category,group_evidence_json,last_report_digest,first_seen,last_seen,last_seen_revision
             FROM provisional_shallow_candidates ORDER BY root_volume_id,root_file_id,source_family,relative_group_path"
        )?;
        let mut rows = q.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let evidence: String = r.get(6)?;
            out.push(json!({
                "provisional_id":r.get::<_,String>(0)?,
                "root_identity":{"volume_id":r.get::<_,String>(1)?,"file_id":r.get::<_,String>(2)?},
                "source_family":r.get::<_,String>(3)?,
                "relative_group_path":r.get::<_,String>(4)?,
                "category":r.get::<_,String>(5)?,
                "group_evidence":decode(&evidence)?,
                "last_report_digest":r.get::<_,String>(7)?,
                "first_seen":r.get::<_,String>(8)?,"last_seen":r.get::<_,String>(9)?,
                "last_seen_revision":r.get::<_,i64>(10)?
            }));
        }
        out
    };
    let pins=if normal_roles{exclusive_components::independent_pin::active(tx)?}else{Vec::new()};
    let mut nested_pin_reports=BTreeSet::new();
    let mut refresh_basis=refresh_observation::Basis::default();
    let mut roles = BTreeMap::new();
    let mut file_basis = archive_files::Basis::new();
    let mut resource_basis = resource_collections::Basis::new();
    let mut bundle_basis = resource_collections::Basis::new();
    let mut rust_basis = rust_project_roles::Basis::new();
    let mut portable_basis=portable_roles::Basis::new();
    let mut node_basis = node_project_roles::Basis::new();
    let reports = {
        let mut q = tx.prepare(
            "SELECT report_digest,root_volume_id,root_file_id,root_path,report_json,first_seen,last_seen,last_seen_revision
             FROM provisional_shallow_reports ORDER BY last_seen_revision DESC,report_digest"
        )?;
        let mut rows = q.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let evidence: String = r.get(4)?;
            let original = decode(&evidence)?;
            if normal_roles {
                let identity=json!({"volume_id":r.get::<_,String>(1)?,"file_id":r.get::<_,String>(2)?});
                let key:String=r.get(0)?;
                if !pins.is_empty()&&original["independent_pin_member_identities"]["directories"].as_object().is_some_and(|m|!m.is_empty()){nested_pin_reports.insert(key.clone());}
                refresh_basis.collect(&key,&identity,&r.get::<_,String>(3)?,&original,&r.get::<_,String>(6)?,r.get::<_,i64>(7)?);
                component_roles::collect(&mut roles, &key, &evidence, &original,&identity);
                archive_files::collect_basis(&mut file_basis,&key,&evidence,&original,&identity)?;
                resource_collections::collect_basis(&mut resource_basis,&key,&evidence,&original,&identity)?;
                bundle_collections::collect_basis(&mut bundle_basis,&key,&evidence,&original,&identity)?;
                rust_project_roles::collect(&mut rust_basis,&key,&evidence,&original,&identity)?;
                portable_roles::collect(&mut portable_basis,&key,&evidence,&original,&identity)?;
                node_project_roles::collect(&mut node_basis,&key,&evidence,&original,&identity)?;
            }
            out.push(json!({
                "report_digest":r.get::<_,String>(0)?,
                "root_identity":{"volume_id":r.get::<_,String>(1)?,"file_id":r.get::<_,String>(2)?},
                "root_path":r.get::<_,String>(3)?,
                "inventory":original["inventory"],
                "project_groups":original["project_groups"]["group_count"],
                "software_groups":original["software_groups"]["group_count"],
                "project_deferred":original["projects"]["deferred"].as_array().map(Vec::len),
                "software_deferred":original["software_candidates"]["deferred"].as_array().map(Vec::len),
                "first_seen":r.get::<_,String>(5)?,"last_seen":r.get::<_,String>(6)?,
                "last_seen_revision":r.get::<_,i64>(7)?
            }));
        }
        out
    };
    let revision: i64 = tx.query_row(
        "SELECT global_revision FROM catalog_meta WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    let mut model_groups=Vec::new();
    if normal_roles {
        component_roles::project(&mut items, &roles);
        rust_project_roles::project(&mut items,&rust_basis);
        portable_roles::project(&mut items,&portable_basis);
        node_project_roles::project(&mut items,&node_basis);
        items.extend(archive_files::list(tx,&file_basis)?);
        exclusive_components::independent_pin::reify_nested(tx,&mut items,&reports,&pins,&nested_pin_reports)?;
        manual_category::project(tx, &mut items, &reports)?;
        manual_visibility::project(tx, &mut items, &reports)?;
        let edited: Vec<Value> = items.iter().filter(|row| row.get("manual_category").is_some() || row.get("manual_ignored").is_some() || row.get("manual_decision_history").is_some()).cloned().collect();
        let protected=exclusive_components::independent_pin::protected_raw(tx,&items,&reports,&pins)?;
        resource_collections::project(&mut items,resource_collections::list(tx,&resource_basis)?);
        bundle_collections::project(&mut items,bundle_collections::list(tx,&bundle_basis)?);
        manual_category::project(tx, &mut items, &reports)?;
        manual_visibility::project(tx, &mut items, &reports)?;
        manual_category::retain_absorbed_decisions(tx, &mut items, &edited)?;
        exclusive_components::independent_pin::retain_protected(tx,&mut items,&reports,&protected)?;
        manual_items::project(tx,&mut items,&reports)?;
        refresh_basis.project(&mut items);
        manual_entry::project(tx,&mut items,&json!(reports))?;
        exclusive_components::independent_pin::fold_prior_names(tx,&mut items,&reports,&pins)?;
        let groups=model_variant_groups::project(&items);
        let mapping=cross_scope::project(tx,&mut items,&reports)?;
        model_groups=model_variant_groups::remap(groups,&items,&mapping);
        exclusive_components::project(tx,&mut items,&reports)?;
    }
    let mut result=json!({"items":items,"reports":reports,"global_revision":revision});
    if !model_groups.is_empty(){result["model_variant_groups"]=json!(model_groups);}
    Ok(result)
}

fn read_report(data: &Path, p: &Value) -> R<Value> {
    crate::scan_jobs::object(p, &["report_digest"])?;
    let key = p["report_digest"]
        .as_str()
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        })
        .ok_or_else(invalid_request)?;
    let c = current_catalog(data, false)?;
    Ok(json!({"report_digest":key,"report":report_snapshot(&c,key)?}))
}

fn report_snapshot(connection: &Connection, key: &str) -> R<Value> {
    let original: String = connection
        .query_row(
            "SELECT report_json FROM provisional_shallow_reports WHERE report_digest=?1",
            [key],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| err("ERR_NOT_FOUND", "没有找到该暂定观察报告。"))?;
    if digest(original.as_bytes()) != key {
        return Err(err("ERR_DB_INCOMPATIBLE", "已保存观察报告的摘要不一致。"));
    }
    decode(&original)
}

/// Native-only opt-in catalogue binding. The host chooses this path at
/// launch, not from a renderer message; no default path, create or upgrade.
pub struct QualificationCatalog {
    data: PathBuf,
    guard: std::fs::File,
}

impl QualificationCatalog {
    pub fn open(data: &Path) -> R<Self> {
        drop(current_catalog(data, false)?);
        let guard = migration::live_guard(&data.join(crate::DB))?;
        migration::verify_path(data, &guard)?;
        drop(current_catalog(data, false)?);
        Ok(Self { data: data.to_owned(), guard })
    }

    pub(crate) fn ensure_current(&self) -> R<()> {
        migration::verify_path(&self.data, &self.guard)?;
        drop(current_catalog(&self.data, false)?);
        Ok(())
    }

    pub(crate) fn save(&self, observed: &TrustedShallowReport) -> R<Value> {
        self.ensure_current()?;
        persist(&self.data, observed, Some(&self.guard))
    }

    pub(crate) fn save_stoppable(&self,observed:&TrustedShallowReport,stop:&crate::volume_project_preview::ScanCancellation)->R<Value>{
        crate::volume_project_preview::check_scan(Some(stop))?;
        self.ensure_current()?;
        persist_stoppable(&self.data,observed,Some(&self.guard),Some(stop))
    }

    /// Previously observed drive roots only. This is a read-only label for the
    /// ordinary scan outcome, never a new search target or proof of current
    /// physical availability. The saved root identity must be present.
    pub fn normal_historical_drive_roots(&self) -> R<Value> {
        self.ensure_current()?;
        let c=current_catalog(&self.data,false)?;
        let result=historical_drive_roots(&c)?;
        migration::verify_path(&self.data,&self.guard)?;
        Ok(result)
    }

    /// Read-only normal product role projection; the qualification/CLI list is unchanged.
    pub fn list_normal_roles(&self) -> R<Value> {
        self.ensure_current()?;
        let value = list_with_roles(&self.data, &json!({}), true)?;
        migration::verify_path(&self.data, &self.guard)?;
        Ok(value)
    }

    pub fn list(&self) -> R<Value> {
        self.ensure_current()?;
        let value = list(&self.data, &json!({}))?;
        migration::verify_path(&self.data, &self.guard)?;
        Ok(value)
    }
}

fn historical_drive_roots(c:&Connection)->R<Value>{
    let mut q=c.prepare("SELECT DISTINCT root_path,root_volume_id,root_file_id FROM provisional_shallow_reports WHERE length(root_path)=3 ORDER BY root_path,root_volume_id,root_file_id")?;
    let mut rows=q.query([])?;
    let mut known=BTreeSet::new();
    while let Some(row)=rows.next()? {
        let path:String=row.get(0)?;
        let volume:String=row.get(1)?;
        let file:String=row.get(2)?;
        let bytes=path.as_bytes();
        if bytes.len()==3 && bytes[0].is_ascii_uppercase() && bytes[1]==b':' && bytes[2]==b'\\'
           && volume.strip_prefix("win-").is_some_and(|id|id.len()==8 && id.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()))
           && !file.is_empty() && file.bytes().all(|b|b.is_ascii_hexdigit()){
            known.insert((path,volume));
        }
    }
    Ok(Value::Array(known.into_iter().map(|(path,volume)|json!({"path":path,"volume_id":volume})).collect()))
}

#[cfg(test)]
#[test]
fn normal_history_roots_are_exact_physical_observations_not_subdirectories(){
    let c=Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE provisional_shallow_reports(root_path TEXT,root_volume_id TEXT,root_file_id TEXT);").unwrap();
    for (path,volume,file) in [
        ("C:\\","win-12345678","0005000000000005"),("C:\\","win-12345678","0005000000000005"),
        ("C:\\","win-87654321","0005000000000005"),("H:\\","win-abcdef01","0005000000000005"),
        ("G:\\folder","win-12345678","0005000000000005"),("Z:\\","win-12345678",""),
        ("Y:\\","wrong","0005000000000005"),("X:/","win-12345678","0005000000000005"),
    ]{c.execute("INSERT INTO provisional_shallow_reports VALUES (?1,?2,?3)",params![path,volume,file]).unwrap();}
    assert_eq!(historical_drive_roots(&c).unwrap(),json!([
        {"path":"C:\\","volume_id":"win-12345678"},{"path":"C:\\","volume_id":"win-87654321"},{"path":"H:\\","volume_id":"win-abcdef01"}
    ]));
    assert_eq!(c.query_row("SELECT count(*) FROM provisional_shallow_reports",[],|r|r.get::<_,u64>(0)).unwrap(),8);
}

pub(crate) fn route(data: &Path, method: &str, p: &Value) -> R<Value> {
    match method {
        "discovery.import_shallow" => import_shallow(data, p),
        "discovery.provisional_list" => list(data, p),
        "discovery.provisional_report" => read_report(data, p),
        _ => Err(invalid_request()),
    }
}

#[cfg(all(test,any(windows,target_os="linux")))]
#[test]
fn stop_preserves_complete_prior_receipt_and_never_commits_canceled_report(){
    use crate::volume_project_preview::ScanCancellation;
    let t=tempfile::tempdir().unwrap();let root=t.path().join("tree");let data=t.path().join("db");
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::write(root.join("app/package.json"),b"{}").unwrap();
    std::fs::create_dir_all(&data).unwrap();
    crate::initialize(&data).unwrap();
    let db=data.join(crate::DB);let catalog=QualificationCatalog::open(&data).unwrap();
    let initial=catalog.list().unwrap()["global_revision"].as_i64().unwrap();
    let report=observe_shallow_report(&root).unwrap();
    let fresh=ScanCancellation::default();
    let saved=catalog.save_stoppable(&report,&fresh).unwrap();
    assert_eq!(saved["global_revision"],initial+1);
    let prior=catalog.list().unwrap();
    assert!(!prior["items"].as_array().unwrap().is_empty());
    let before=std::fs::read(&db).unwrap();
    std::fs::create_dir_all(root.join("new")).unwrap();
    std::fs::write(root.join("new/package.json"),b"{}").unwrap();
    let other=observe_shallow_report(&root).unwrap();
    assert!(!fresh.request_stop());
    assert_eq!(catalog.save_stoppable(&other,&fresh).unwrap_err().code,"ERR_SCAN_CANCELED");
    assert_eq!(std::fs::read(&db).unwrap(),before);
    let list=catalog.list().unwrap();
    assert_eq!(list["global_revision"],initial+1);
    assert_eq!(list,prior);
    eprintln!("initial revision {initial}; complete prior receipt revision {}; canceled following report left exact DB bytes unchanged",initial+1);
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod qualification_tests;

#[cfg(all(test,target_os="linux"))]
mod installed_tests;

#[cfg(all(test, target_os = "linux"))]
mod traditional_installation_tests;

mod model_variant_groups;

mod cross_scope;

//! A read-only hint from the selected scan's recorded identity to an active formal asset.
//! Not a physical recheck, review receipt, relationship or promise that review.apply will succeed.
//! A null hint means "not proven", never "new". Selection and write paths do not call this code.
use super::*;
use rusqlite::params;
use std::path::{Component, Path};

pub(super) fn attach(c: &Connection, s: &Session, r: Option<&Root>, page: &mut [Value]) -> Result<()> {
    for row in page.iter_mut() {
        row["catalog_identity_hint"] = Value::Null;
    }
    let Some(root) = r.filter(|r| r.enabled && !r.anonymous && r.last.as_deref() == Some(&s.id)) else {
        return Ok(());
    };
    if page.is_empty() || s.status != "completed" || s.reason != "completed"
        || s.advanced != Some(true) || s.filesystem_coverage_complete != Some(true) {
        return Ok(());
    }
    // The last accepted baseline may survive a newer incomplete attempt. Do not advertise it as current.
    let scope: Option<(String, Option<String>)> = c.query_row(
        "SELECT r.path,r.volume_id FROM scan_roots r WHERE r.id=?1 AND ?2=(
            SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage v
            WHERE v.root_id=r.id AND v.scan_id=s.id) ORDER BY s.rowid DESC LIMIT 1)
         AND NOT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",
        params![root.id,s.id], |q| Ok((q.get(0)?, q.get(1)?))).optional().map_err(db)?;
    let Some((base,Some(volume))) = scope else {return Ok(())};
    let base = Path::new(&base);
    if !base.is_absolute() || base.components().any(|x| matches!(x, Component::ParentDir | Component::CurDir)) {return Ok(())}
    let mut witnesses = Vec::new();
    let mut lookup = c.prepare("SELECT proposed_asset_json FROM discovery_candidates
        WHERE id=? AND scan_id=? AND target_asset_id IS NULL").map_err(db)?;
    for (i,row) in page.iter().enumerate() {
        if !matches!(row["review_state"].as_str(),Some("unreviewed"|"deferred"))
            || !matches!(row["change_type"].as_str(),Some("new"|"updated"))
            || row["reviewable"] != true || row["availability"] != "observed"
            || row["membership"] != "independent_candidate" || row["requires_review"] == true
            || row["rule_conflict"] == true || row["distribution_record_member"] == true
            || row["manually_classified_for_scan"] == true || !row["manual_decision"].is_null() {continue}
        let raw: Option<String> = lookup.query_row(params![row["id"].as_str(),s.id], |q| q.get(0)).optional().map_err(db)?;
        let Some(raw) = raw else {continue};
        let p = object(&raw,256*1024)?;
        let (Some(rel), Some(fid), Some(kind)) = (inherit(&p,"path"),p["identity"]["file_id"].as_str(),p["kind"].as_str()) else {continue};
        if p["scope_projection"] != "recognition_v1" || p["root_id"] != root.id
            || p["identity"]["volume_id"] != volume || p["identity"].as_object().is_none_or(|v| v.len()!=2)
            || !pandian_native_catalog_bridge::observation_witness::physical(&volume,fid)
            || p["manual_non_independent"] == true || !p["manual_decision"].is_null() || !p["owner"].is_null()
            || !matches!(kind,"app"|"portable"|"package"|"project"|"cli_tool"|"learning_collection"|"resource_pack") {continue}
        let path = if rel=="." {base.to_owned()} else {base.join(rel)};
        let Some(path) = path.to_str() else {continue};
        witnesses.push(json!([i,path.replace('\\',"/"),fid,kind]));
    }
    if witnesses.is_empty() {return Ok(())}
    // review.apply requires a unique deployment under path OR (volume,file), then equality on BOTH
    // and compatible kind. canonical_path is UNIQUE. Count every matching physical deployment,
    // including archived variants, once per page, never once per candidate or per entire session.
    let mut q = c.prepare("WITH w(pos,path,fid,kind) AS MATERIALIZED (
          SELECT value->>0,value->>1,value->>2,value->>3 FROM json_each(?1)),
        physical(fid,n) AS MATERIALIZED (
          SELECT root_dir_file_id,count(*) FROM deployments
          WHERE volume_id=?2 AND root_dir_file_id IN (SELECT fid FROM w) GROUP BY root_dir_file_id),
        -- A different active deployment or launch entry is a competing lexical claim only.
        -- Count it as a veto, never as evidence able to create a positive match.
        labels(path,aid) AS MATERIALIZED (
          SELECT replace(d.root_path,char(92),'/'),a.id FROM deployments d JOIN assets a ON a.id=d.asset_id
          WHERE d.is_archived=0 AND a.archive_status='active'
          AND replace(d.root_path,char(92),'/') IN (SELECT path FROM w)
          UNION
          SELECT replace(e.program_path,char(92),'/'),a.id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id
          JOIN assets a ON a.id=d.asset_id WHERE d.is_archived=0 AND a.archive_status='active'
          AND e.kind IN ('executable','script') AND replace(e.program_path,char(92),'/') IN (SELECT path FROM w))
        SELECT w.pos,a.id FROM w JOIN deployments d ON d.canonical_path=w.path
        JOIN physical x ON x.fid=w.fid AND x.n=1 JOIN assets a ON a.id=d.asset_id
        WHERE d.volume_id=?2 AND d.root_dir_file_id=w.fid AND a.kind=w.kind
        AND a.archive_status='active' AND d.is_archived=0
        AND NOT EXISTS(SELECT 1 FROM labels l WHERE l.path=w.path AND l.aid<>a.id)
        AND NOT EXISTS(SELECT 1 FROM user_overrides u WHERE
          (u.scope_type='asset' AND u.scope_value=a.id) OR
          (u.scope_type='canonical_path' AND u.scope_value=w.path) OR
          (u.scope_type='file_id' AND (u.scope_value=(?2||':'||w.fid)
             OR CASE WHEN json_valid(u.payload_json) THEN json_extract(u.payload_json,'$.path')=w.path ELSE 1 END)))
        AND NOT EXISTS(SELECT 1 FROM asset_relations r WHERE r.target_asset_id=a.id
          AND r.relation_type IN ('bundled_component','parent_child'))").map_err(db)?;
    let mut hits = q.query(params![serde_json::to_string(&witnesses).map_err(|_|err("ERR_READ_INCOMPATIBLE"))?,volume]).map_err(db)?;
    while let Some(hit) = hits.next().map_err(db)? {
        let i: usize=hit.get(0).map_err(db)?;
        let aid: String=hit.get(1).map_err(db)?;
        if token(&aid) {page[i]["catalog_identity_hint"]=json!({"asset_id":aid,"basis":"recorded_path_volume_file_id_and_kind"});}
    }
    Ok(())
}

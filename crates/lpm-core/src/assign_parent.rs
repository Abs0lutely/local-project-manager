//! Explicit grouping of registered assets. No interpretation of directory structure.
use super::*;

pub(super) const FORM: &str = "manual_parent_child_v1";
fn stale() -> CoreError {
    err("ERR_STALE_REVISION", "台账已变化，请重新查看合集和子项。")
}
fn conflict() -> CoreError {
    err(
        "ERR_DEPENDENCY_CONFLICT",
        "请选择其他活动合集。不能重复归属、覆盖独立决定或形成循环。",
    )
}
fn id(v: &Value) -> R<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .ok_or_else(conflict)
}
fn revision(c: &Connection) -> R<i64> {
    Ok(c.query_row(
        "SELECT global_revision FROM catalog_meta WHERE id=1",
        [],
        |r| r.get(0),
    )?)
}
fn digest(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}

// Only top-level collections can become destinations. Exclude descendants even
// through a bundled component. UNION also terminates on malformed cycles.
const PARENTS:&str="WITH RECURSIVE owned(parent,child) AS (
 SELECT source_asset_id,target_asset_id FROM asset_relations
 WHERE relation_type IN ('parent_child','bundled_component') AND target_asset_id IS NOT NULL
), below(id) AS (SELECT ?1 UNION SELECT child FROM owned JOIN below ON parent=below.id)
SELECT a.id,a.display_name,a.revision,
 (SELECT canonical_path FROM deployments WHERE asset_id=a.id AND is_archived=0 ORDER BY is_preferred DESC,id LIMIT 1)
 FROM assets a WHERE a.kind IN ('package','learning_collection') AND a.archive_status='active'
 AND NOT EXISTS(SELECT 1 FROM owned WHERE child=a.id)
 AND NOT EXISTS(SELECT 1 FROM below WHERE id=a.id)
 AND (?2 IS NULL OR a.id=?2) ORDER BY a.display_name,a.id LIMIT 51 OFFSET ?3";

fn parents(c: &Connection, child: &str, parent: Option<&str>, offset: i64) -> R<Vec<Value>> {
    let mut q = c.prepare(PARENTS)?;
    let rows=q.query_map(params![child,parent,offset],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,"path":r.get::<_,Option<String>>(3)?})))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
fn eligible_child(c: &Connection, child: &str) -> R<Value> {
    let row=c.query_row("SELECT display_name,revision,(SELECT canonical_path FROM deployments WHERE asset_id=?1 AND is_archived=0 ORDER BY is_preferred DESC,id LIMIT 1)
 FROM assets WHERE id=?1 AND archive_status='active' AND NOT EXISTS(
 SELECT 1 FROM asset_relations WHERE target_asset_id=?1 AND relation_type IN ('parent_child','bundled_component'))",
 [child],|r|Ok(json!({"id":child,"name":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,"path":r.get::<_,Option<String>>(2)?}))).optional()?.ok_or_else(conflict)?;
    let locked:bool=c.query_row("WITH locations(vol,f,path) AS (
 SELECT volume_id,root_dir_file_id,canonical_path FROM deployments WHERE asset_id=?1
 UNION ALL SELECT d.volume_id,e.target_file_id,e.program_path FROM deployments d JOIN entrypoints e ON e.deployment_id=d.id WHERE d.asset_id=?1)
 SELECT EXISTS(SELECT 1 FROM user_overrides u WHERE (override_kind IN ('pin_independent','assign_parent','never_merge')
 OR (override_kind='force_kind' AND json_extract(payload_json,'$.independent')=1))
 AND ((scope_type='asset' AND scope_value=?1) OR EXISTS(SELECT 1 FROM locations WHERE
 (scope_type='file_id' AND scope_value=vol||':'||f) OR
 replace(CASE WHEN scope_type='canonical_path' THEN scope_value ELSE json_extract(payload_json,'$.path') END,char(92),'/')=replace(path,char(92),'/') COLLATE NOCASE)))
 OR EXISTS(SELECT 1 FROM provisional_independent_pin_events p JOIN locations ON
 json_extract(p.evidence_json,'$.object.identity[0]')=vol AND json_extract(p.evidence_json,'$.object.identity[2]')=f
 WHERE p.action='pin' AND NOT EXISTS(SELECT 1 FROM provisional_independent_pin_events newer WHERE newer.object_key=p.object_key AND newer.revision>p.revision))",
 [child],|r|r.get(0))?;
    if locked {
        return Err(err(
            "ERR_DEPENDENCY_CONFLICT",
            "此条目已有人工作出的独立或归属决定，未更改。",
        ));
    }
    Ok(row)
}
pub fn choices(data: &Path, p: &Value) -> R<Value> {
    let c = connection(data, false)?;
    let t = c.unchecked_transaction()?;
    let child = id(&p["child_asset_id"])?;
    let page = p["page"].as_i64().unwrap_or(0);
    if !(0..=100000).contains(&page) {
        return Err(conflict());
    }
    let item = eligible_child(&t, child)?;
    let mut items = parents(&t, child, None, page * 50)?;
    let more = items.len() > 50;
    items.truncate(50);
    Ok(json!({"revision":revision(&t)?,"child":item,"items":items,"has_more":more}))
}
fn plan(c: &Connection, data: &Path, p: &Value, apply: bool) -> R<Value> {
    let rev = revision(c)?;
    if p["expected_revision"].as_i64() != Some(rev) {
        return Err(stale());
    }
    if p["action"] != "assign_parent"
        || p.as_object()
            .is_none_or(|o| o.len() != if apply { 6 } else { 4 })
    {
        return Err(conflict());
    }
    let child = id(&p["child_asset_id"])?;
    let parent = id(&p["parent_asset_id"])?;
    let item = eligible_child(c, child)?;
    let owner = parents(c, child, Some(parent), 0)?
        .pop()
        .ok_or_else(conflict)?;
    let catalog = pandian_scanner::observe_regular_identity(&data.join("catalog.sqlite3"))
        .ok_or_else(stale)?;
    let x = json!({"format":FORM,"catalog":catalog,"revision":rev,"parent":owner,"child":item});
    Ok(x)
}

fn required() -> CoreError {
    err(
        "ERR_CONFIRM_REQUIRED",
        "请重新预览并确认归入合集。令牌须与本次选择一致，且未过期、未使用。",
    )
}
fn hash_text(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn request_hash(data: &Path, p: &Value) -> R<String> {
    let catalog = pandian_scanner::observe_regular_identity(&data.join("catalog.sqlite3"))
        .ok_or_else(stale)?;
    Ok(digest(&json!([
        FORM,
        catalog,
        p["parent_asset_id"],
        p["child_asset_id"]
    ])))
}
pub fn preview(data: &Path, p: &Value, actor: ActorKind) -> R<Value> {
    let mut c = connection(data, true)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let x = plan(&t, data, p, false)?;
    let token = format!("{}{}", migration::fresh_id()?, migration::fresh_id()?);
    let hash = digest(&x);
    t.execute("INSERT INTO assign_parent_tokens(token_hash,actor_kind,actor_pid,request_hash,payload_hash,preview_revision,created_at,expires_at)
        VALUES(?,?,?,?,?,?,datetime('now'),datetime('now','+900 seconds'))",
        params![hash_text(&token),actor.as_str(),std::process::id(),request_hash(data,p)?,hash,x["revision"].as_i64()])?;
    t.commit()?;
    Ok(
        json!({"action":"assign_parent","expected_revision":x["revision"],"digest":hash,"confirm_token":token,"expires_in_seconds":900,"parent":x["parent"],"child":x["child"],"disk_mutation":false,"personal_rule_created":false}),
    )
}

// Check before creating a backup, then again under BEGIN IMMEDIATE. A failed
// write rolls consumption back together with the edge, batch and journal.
fn confirmed(c: &Connection, data: &Path, p: &Value, consume: bool) -> R<Value> {
    let token = p["confirm_token"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(required)?;
    let key = hash_text(token);
    let (rev,hash):(i64,String)=c.query_row("SELECT preview_revision,payload_hash FROM assign_parent_tokens
        WHERE token_hash=? AND request_hash=? AND consumed_at IS NULL AND created_at<=datetime('now')
        AND expires_at=datetime(created_at,'+900 seconds') AND expires_at>datetime('now')",
        params![key,request_hash(data,p)?],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(required)?;
    if p["expected_revision"].as_i64() != Some(rev) {
        return Err(stale());
    }
    let x = plan(c, data, p, true)?;
    if digest(&x) != hash {
        return Err(stale());
    }
    if consume && c.execute("UPDATE assign_parent_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND consumed_at IS NULL AND expires_at>datetime('now')",[key])?!=1{return Err(required())}
    Ok(x)
}
pub fn apply(data: &Path, p: &Value) -> R<Value> {
    if p["confirm"] != true {
        return Err(err("ERR_CONFIRM_REQUIRED", "请先确认归入合集。"));
    }
    {
        let c = connection(data, false)?;
        let t = c.unchecked_transaction()?;
        confirmed(&t, data, p, false)?;
    }
    let restore = catalog_snapshot(data, true)?;
    let mut c = connection(data, true)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let x = confirmed(&t, data, p, true)?;
    let old = revision(&t)?;
    let next = old.checked_add(1).ok_or_else(stale)?;
    let safe:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,old],|r|r.get(0))?;
    if !safe {
        return Err(stale());
    }
    let batch = migration::fresh_id()?;
    let edge = migration::fresh_id()?;
    let parent = id(&x["parent"]["id"])?;
    let child = id(&x["child"]["id"])?;
    let evidence=json!({"format":FORM,"user_confirmed":true,"runtime_verified":false,"batch_id":batch,"revision":old}).to_string();
    t.execute("INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'parent_child','explicit',?,'user',datetime('now'))",params![edge,parent,child,evidence])?;
    let undo = json!({"operation":FORM,"relation_id":edge,"parent_asset_id":parent,"child_asset_id":child,"evidence":evidence});
    t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,old,next,undo.to_string()])?;
    t.execute(
        "UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",
        [next],
    )?;
    let result = json!({"action":"assign_parent","batch_id":batch,"relation_id":edge,"parent_asset_id":parent,"child_asset_id":child,"global_revision":next,"restore_point_id":restore,"disk_mutation":false,"personal_rule_created":false});
    t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'assets.adjust_relation',?,1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,restore,result.to_string()])?;
    t.commit()?;
    Ok(result)
}
pub fn undo(data: &Path, p: &Value) -> R<Value> {
    let batch = id(&p["batch_id"])?;
    let mut c = connection(data, true)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rev = revision(&t)?;
    let next = rev.checked_add(1).ok_or_else(stale)?;
    if p["expected_revision"].as_i64() != Some(rev) || p["confirm"] != true {
        return Err(stale());
    }
    let raw:String=t.query_row("SELECT undo_payload_json FROM review_batches WHERE id=? AND after_global_revision=? AND is_undone=0",params![batch,rev],|r|r.get(0)).optional()?.ok_or_else(stale)?;
    let v: Value = serde_json::from_str(&raw).map_err(|_| stale())?;
    if v["operation"]!=FORM || t.execute("DELETE FROM asset_relations WHERE id=? AND source_asset_id=? AND target_asset_id=? AND relation_type='parent_child' AND link_mechanism='explicit' AND created_by='user' AND evidence_json=? AND json_extract(evidence_json,'$.batch_id')=?",params![id(&v["relation_id"])?,id(&v["parent_asset_id"])?,id(&v["child_asset_id"])?,v["evidence"].as_str(),batch])?!=1{return Err(stale())}
    t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?", [batch])?;
    t.execute(
        "UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",
        [next],
    )?;
    let result = json!({"undone_batch":batch,"global_revision":next,"disk_mutation":false});
    t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,result.to_string()])?;
    t.commit()?;
    Ok(result)
}

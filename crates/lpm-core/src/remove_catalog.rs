//! REQ-LIB-05: explicitly remove one independent registered asset, not its files.
//! Ordinary observations, personal rules and unrelated records are not changed.
use super::*;
use rusqlite::types::{Value as SqlValue, ValueRef};

pub(super) const FORM: &str = "remove_from_catalog_v1";
const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

fn bad() -> CoreError { err("ERR_VALIDATION", "本次仅支持选择一个已登记的独立主项。") }
fn stale() -> CoreError { err("ERR_STALE_REVISION", "台账已变化，未覆盖已有记录，请刷新后重新查看。") }
fn required() -> CoreError { err("ERR_CONFIRM_REQUIRED", "请使用本次预览的有效确认令牌（15分钟内、仅一次）。") }
fn blocked(msg: &str) -> CoreError { err("ERR_DEPENDENCY_CONFLICT", msg) }
fn id(v: &Value) -> R<&str> {
    v.as_str().filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)).ok_or_else(bad)
}
fn selected(p: &Value) -> R<&str> {
    match p["asset_ids"].as_array().map(Vec::as_slice) { Some([one]) => id(one), _ => Err(bad()) }
}
fn fields(p: &Value, allowed: &[&str]) -> R<()> {
    if p.as_object().is_none_or(|o| o.keys().any(|k| !allowed.contains(&k.as_str()))) { return Err(bad()) }
    Ok(())
}
fn revision(c: &Connection) -> R<i64> { Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1", [], |r| r.get(0))?) }
fn hash(s: &str) -> String { format!("{:x}", Sha256::digest(s.as_bytes())) }
fn digest(v: &Value) -> String { hash(&v.to_string()) }
fn catalog_key(data: &Path) -> R<String> {
    let identity = pandian_scanner::observe_regular_identity(&data.join(DB)).ok_or_else(stale)?;
    Ok(digest(&json!([FORM, identity])))
}
fn list<'a>(v: &'a Value, name: &str) -> R<&'a [Value]> {
    v[name].as_array().map(Vec::as_slice).ok_or_else(stale)
}

// The only rows the FK delete can affect on a supported independent asset.
// Parent-first order is also the restore order. Names/queries are fixed code,
// never supplied by the renderer or by a token.
const OWNED: &[(&str, &str)] = &[
    ("assets", "SELECT * FROM assets WHERE id=?1 ORDER BY id"),
    ("deployments", "SELECT * FROM deployments WHERE asset_id=?1 ORDER BY id"),
    ("entrypoints", "SELECT e.* FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?1 ORDER BY e.id"),
    ("entry_runtime_intent", "SELECT i.* FROM entry_runtime_intent i JOIN entrypoints e ON e.id=i.entrypoint_id JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?1 ORDER BY i.entrypoint_id"),
    ("deployment_files", "SELECT f.* FROM deployment_files f JOIN deployments d ON d.id=f.deployment_id WHERE d.asset_id=?1 ORDER BY f.id"),
    ("deployment_size_observations", "SELECT s.* FROM deployment_size_observations s JOIN deployments d ON d.id=s.deployment_id WHERE d.asset_id=?1 ORDER BY s.deployment_id"),
    ("deployment_size_members", "SELECT s.* FROM deployment_size_members s JOIN deployments d ON d.id=s.deployment_id WHERE d.asset_id=?1 ORDER BY s.deployment_id,s.volume_id,s.file_index"),
];
const DOCS: &str = "SELECT * FROM kb_documents WHERE asset_id=?1 OR deployment_id IN(SELECT id FROM deployments WHERE asset_id=?1) OR entrypoint_id IN(SELECT e.id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?1) ORDER BY id";
const CANDIDATES: &str = "SELECT * FROM discovery_candidates WHERE target_asset_id=?1 ORDER BY id";

fn rows(c: &Connection, query: &str, arg: &str, remaining: &mut usize) -> R<Vec<Value>> {
    let mut q = c.prepare(query)?;
    let names: Vec<String> = q.column_names().iter().map(|x| x.to_string()).collect();
    let mut it = q.query([arg])?;
    let mut out = vec![];
    while let Some(r) = it.next()? {
        let mut o = serde_json::Map::new();
        for (i, name) in names.iter().enumerate() {
            let value = match r.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(x) => json!(x),
                ValueRef::Real(x) if x.is_finite() => json!(x),
                ValueRef::Text(x) => json!(std::str::from_utf8(x).map_err(|_| stale())?),
                _ => return Err(blocked("此条目包含不能完整恢复的记录，未移出台账。")),
            };
            o.insert(name.clone(), value);
        }
        let v = Value::Object(o);
        *remaining = remaining.checked_sub(v.to_string().len() + 1)
            .ok_or_else(|| blocked("此条目的历史资料超过单项恢复容量，未移出台账。"))?;
        out.push(v);
    }
    Ok(out)
}

fn capture(c: &Connection, asset: &str) -> R<Value> {
    let mut remaining = MAX_SNAPSHOT_BYTES;
    let mut v = json!({});
    for (table, query) in OWNED {
        v[*table] = json!(rows(c, query, asset, &mut remaining)?);
    }
    v["discovery_candidates"] = json!(rows(c, CANDIDATES, asset, &mut remaining)?);
    v["kb_documents"] = json!(rows(c, DOCS, asset, &mut remaining)?);
    Ok(v)
}

fn member(v: &Value, table: &str, value: &Value) -> R<bool> {
    Ok(value.is_null() || list(v, table)?.iter().any(|r| r["id"] == *value))
}
fn guard(c: &Connection, a: &str, v: &Value) -> R<()> {
    let [asset] = list(v, "assets")? else { return Err(err("ERR_NOT_FOUND", "没有找到已登记主项。")) };
    if asset["archive_status"] != "active" { return Err(blocked("这是归档记录，暂不在单项移出台账的范围内。")) }
    if list(v, "deployments")?.iter().any(|d| d["is_archived"] != 0) { return Err(blocked("包含归档部署，需先单独处理。")) }
    let checks = [
        ("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1)", "此条目有合集、组件或依赖关系，请先处理这些关联。"),
        ("SELECT EXISTS(SELECT 1 FROM quarantine_records WHERE asset_id=?1)", "此条目有关联的隔离记录，暂不能移出。"),
        ("SELECT EXISTS(SELECT 1 FROM git_repos WHERE deployment_id IN(SELECT id FROM deployments WHERE asset_id=?1))", "此条目有Git台账关联，暂不能移出。"),
        ("SELECT EXISTS(SELECT 1 FROM update_channels WHERE deployment_id IN(SELECT id FROM deployments WHERE asset_id=?1))", "此条目有关联更新渠道，暂不能移出。"),
        ("SELECT EXISTS(SELECT 1 FROM archive_package_details WHERE linked_deployment_id IN(SELECT id FROM deployments WHERE asset_id=?1))", "此条目有关联原始归档包，暂不能移出。"),
        ("SELECT EXISTS(SELECT 1 FROM launch_group_steps WHERE entrypoint_id IN(SELECT e.id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?1))", "此条目已关联组合启动，请先处理关联。"),
        ("SELECT EXISTS(SELECT 1 FROM runtime_instances WHERE entrypoint_id IN(SELECT e.id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?1))", "此条目有运行历史或运行中的实例，暂不移出。"),
        ("SELECT EXISTS(SELECT 1 FROM launch_logs WHERE deployment_id IN(SELECT id FROM deployments WHERE asset_id=?1) OR entrypoint_id IN(SELECT e.id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?1))", "此条目有保留的运行日志，暂不移出。"),
        ("SELECT EXISTS(SELECT 1 FROM user_overrides WHERE scope_type='asset' AND scope_value=?1)", "此条目有明确关联的个人规则，暂不移出。"),
        ("SELECT EXISTS(SELECT 1 FROM tasks WHERE status IN('queued','running','paused','canceling') AND ?1 IS NOT NULL)", "存在还未完成的任务，请结束后再移出台账。"),
    ];
    for (query, why) in checks {
        if c.query_row(query, [a], |r| r.get::<_, bool>(0))? { return Err(blocked(why)) }
    }
    if list(v, "entrypoints")?.iter().any(|e| !e["env_id"].is_null())
        || list(v, "entry_runtime_intent")?.iter().any(|i| !i["expected_env_id"].is_null()) {
        return Err(blocked("此条目有明确运行环境关联，暂不移出。"));
    }
    for doc in list(v, "kb_documents")? {
        if !member(v, "assets", &doc["asset_id"])?
            || !member(v, "deployments", &doc["deployment_id"])?
            || !member(v, "entrypoints", &doc["entrypoint_id"])? {
            return Err(blocked("知识资料同时关联其他主项或位置，请先处理归属。"));
        }
    }
    if list(v, "discovery_candidates")?.iter().any(|r| r["review_state"] != "accepted") {
        return Err(blocked("此条目有尚未解决的候选关联，请先核对。"));
    }
    // References that do not have an FK must not be left with dangling live
    // target IDs. Historical journals, inactive batches and backups stay as-is.
    let mut ids = vec![];
    for table in ["assets", "deployments", "entrypoints"] {
        for row in list(v, table)? { ids.push(id(&row["id"])?); }
    }
    let ids = json!(ids).to_string();
    for (table, column) in [
        ("kb_workflows", "steps_json"), ("saved_views", "filter_json"), ("saved_views", "layout_json"),
        ("scheduled_tasks", "target_json"), ("mcp_clients", "allowed_assets_json"),
        ("user_overrides", "payload_json"),
    ] {
        let sql = format!("SELECT EXISTS(SELECT 1 FROM {table} AS t, json_tree(CASE WHEN json_valid(t.{column}) THEN t.{column} ELSE 'null' END) AS j WHERE j.value IN(SELECT value FROM json_each(?1)) OR j.key IN(SELECT value FROM json_each(?1)) OR (NOT json_valid(t.{column}) AND EXISTS(SELECT 1 FROM json_each(?1) AS target WHERE instr(t.{column},target.value)>0)))");
        if c.query_row(&sql, [&ids], |r| r.get::<_, bool>(0))? {
            return Err(blocked("此条目被工作流、视图、定时任务、权限或个人规则引用，请先处理关联。"));
        }
    }
    Ok(())
}

fn plan(c: &Connection, data: &Path, a: &str) -> R<Value> {
    let v = capture(c, a)?;
    guard(c, a, &v)?;
    Ok(json!({"operation":FORM,"catalog_key":catalog_key(data)?,"asset_id":a,"revision":revision(c)?,"before":v}))
}
fn impact(v: &Value) -> R<Value> {
    let before = &v["before"];
    let [asset] = list(before, "assets")? else { return Err(stale()) };
    Ok(json!({
        "asset_id":asset["id"],"display_name":asset["display_name"],"expected_revision":v["revision"],
        "locations":list(before,"deployments")?.iter().map(|d|json!({"id":d["id"],"label":d["label"],"path":d["root_path"]})).collect::<Vec<_>>(),
        "entry_count":list(before,"entrypoints")?.len(),
        "candidate_count":list(before,"discovery_candidates")?.len(),
        "knowledge_count":list(before,"kb_documents")?.len(),
        "disk_mutation":false,"personal_rule_created":false,"may_rediscover":true,
        "data_recoverable":true
    }))
}
pub fn preview(data: &Path, p: &Value, actor: ActorKind) -> R<Value> {
    fields(p, &["asset_ids", "expected_revision"])?;
    let a = selected(p)?;
    let mut c = connection(data, true)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if p.get("expected_revision").is_some() && p["expected_revision"].as_i64() != Some(revision(&t)?) { return Err(stale()) }
    let v = plan(&t, data, a)?;
    let token = format!("{}{}", migration::fresh_id()?, migration::fresh_id()?);
    let hash = digest(&v);
    t.execute("INSERT INTO remove_catalog_tokens(token_hash,actor_kind,actor_pid,catalog_key,asset_id,payload_hash,preview_revision,created_at,expires_at) VALUES(?,?,?,?,?,?,?,datetime('now'),datetime('now','+900 seconds'))",
        params![self::hash(&token),actor.as_str(),std::process::id(),v["catalog_key"].as_str(),a,hash,v["revision"].as_i64()])?;
    let mut response = impact(&v)?;
    response["confirm_token"] = json!(token);
    response["digest"] = json!(hash);
    response["expires_in_seconds"] = json!(900);
    t.commit()?;
    Ok(response)
}

fn confirmed(c: &Connection, data: &Path, p: &Value, consume: bool) -> R<Value> {
    let token = p["confirm_token"].as_str().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(required)?;
    let key = hash(token);
    let (a, r, payload): (String, i64, String) = c.query_row(
        "SELECT asset_id,preview_revision,payload_hash FROM remove_catalog_tokens WHERE token_hash=? AND catalog_key=? AND consumed_at IS NULL AND created_at<=datetime('now') AND expires_at=datetime(created_at,'+900 seconds') AND expires_at>datetime('now')",
        params![key,catalog_key(data)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or_else(required)?;
    if p.get("asset_ids").is_some() && selected(p).ok() != Some(a.as_str()) { return Err(required()) }
    if consume && c.execute("UPDATE remove_catalog_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND consumed_at IS NULL AND expires_at>datetime('now')", [&key])? != 1 { return Err(required()) }
    if r != revision(c)? || (p.get("expected_revision").is_some() && p["expected_revision"].as_i64()!=Some(r)) { return Err(stale()) }
    let v = plan(c, data, &a).map_err(|e| if matches!(e.code,"ERR_NOT_FOUND"|"ERR_DEPENDENCY_CONFLICT"){stale()}else{e})?;
    if digest(&v) != payload { return Err(stale()) }
    Ok(v)
}

fn selected_rows(c: &Connection, table: &str, old: &[Value]) -> R<Vec<Value>> {
    let ids = json!(old.iter().map(|r| id(&r["id"])).collect::<R<Vec<_>>>()?).to_string();
    let mut remaining = MAX_SNAPSHOT_BYTES;
    rows(c, &format!("SELECT * FROM {table} WHERE id IN(SELECT value FROM json_each(?1)) ORDER BY id"), &ids, &mut remaining)
}
fn detached_candidate(r: &Value) -> Value {
    let mut v = r.clone();
    v["review_state"] = json!("unreviewed");
    v["target_asset_id"] = Value::Null;
    v
}
fn detached_doc(r: &Value) -> Value {
    let mut v = r.clone();
    for name in ["asset_id","deployment_id","entrypoint_id"] { v[name] = Value::Null; }
    v
}
fn check_detached(c: &Connection, before: &Value) -> R<()> {
    let cand = list(before, "discovery_candidates")?;
    let docs = list(before, "kb_documents")?;
    if selected_rows(c, "discovery_candidates", cand)? != cand.iter().map(detached_candidate).collect::<Vec<_>>()
        || selected_rows(c, "kb_documents", docs)? != docs.iter().map(detached_doc).collect::<Vec<_>>() { return Err(stale()) }
    Ok(())
}
fn bump(c: &Connection, old: i64) -> R<i64> {
    let next = old.checked_add(1).ok_or_else(stale)?;
    if c.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1 AND global_revision=?", params![next,old])? != 1 { return Err(stale()) }
    Ok(next)
}
pub fn apply(data: &Path, p: &Value, actor: ActorKind) -> R<Value> {
    if p["confirm"] != true { return Err(required()) }
    fields(p, &["asset_ids","expected_revision","confirm_token","confirm"])?;
    {
        let c = connection(data, false)?;
        let t = c.unchecked_transaction()?;
        confirmed(&t, data, p, false)?;
    }
    let restore = catalog_snapshot(data, true)?;
    let mut c = connection(data, true)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let v = confirmed(&t, data, p, true)?;
    let a = id(&v["asset_id"])?;
    let old = revision(&t)?;
    let safe: bool = t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,old],|r|r.get(0))?;
    if !safe { return Err(stale()) }
    let before = &v["before"];
    // Return old accepted candidates to review, not permanent ignore, so
    // deletion cannot leave "accepted" history pointing at a missing asset.
    if t.execute("UPDATE discovery_candidates SET target_asset_id=NULL,review_state='unreviewed' WHERE target_asset_id=? AND review_state='accepted'",[a])? != list(before,"discovery_candidates")?.len() { return Err(stale()) }
    if t.execute("DELETE FROM assets WHERE id=?",[a])?!=1 { return Err(stale()) }
    check_detached(&t,before)?;
    let next = bump(&t,old)?;
    let batch = migration::fresh_id()?;
    let undo = json!({"operation":FORM,"asset_id":a,"name":before["assets"][0]["display_name"],"before":before});
    t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,old,next,undo.to_string()])?;
    let result = json!({"asset_id":a,"display_name":undo["name"],"batch_id":batch,"global_revision":next,"restore_point_id":restore,"disk_mutation":false,"personal_rule_created":false,"may_rediscover":true});
    t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'assets.remove_from_catalog',?,1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,restore,json!({"result":result,"confirmed_actor":actor.as_str(),"confirmed_pid":std::process::id()}).to_string()])?;
    t.commit()?;
    Ok(result)
}

fn sql_value(v: &Value) -> R<SqlValue> {
    match v {
        Value::Null => Ok(SqlValue::Null),
        Value::String(x) => Ok(SqlValue::Text(x.clone())),
        Value::Number(n) => if let Some(x)=n.as_i64(){Ok(SqlValue::Integer(x))}else{n.as_f64().filter(|x|x.is_finite()).map(SqlValue::Real).ok_or_else(stale)},
        _ => Err(stale()),
    }
}
fn insert_rows(c: &Connection, table: &str, values: &[Value]) -> R<()> {
    // Column list is obtained from the schema of a fixed known table and
    // matched against full archived rows; no loaded key is used as SQL.
    let select = c.prepare(&format!("SELECT * FROM {table} LIMIT 0"))?;
    let columns: Vec<String> = select.column_names().iter().map(|n|format!("\"{}\"",n.replace('"',"\"\""))).collect();
    let names: Vec<String> = select.column_names().iter().map(|n|n.to_string()).collect();
    drop(select);
    let marks = std::iter::repeat_n("?", names.len()).collect::<Vec<_>>().join(",");
    let mut insert = c.prepare(&format!("INSERT INTO {table} ({}) VALUES({marks})", columns.join(",")))?;
    for v in values {
        let o = v.as_object().filter(|o| o.len()==names.len()).ok_or_else(stale)?;
        let args = names.iter().map(|n|sql_value(o.get(n).ok_or_else(stale)?)).collect::<R<Vec<_>>>()?;
        if insert.execute(rusqlite::params_from_iter(args)).map_err(|e|if e.sqlite_error_code()==Some(rusqlite::ErrorCode::ConstraintViolation){stale()}else{e.into()})? != 1 { return Err(stale()) }
    }
    Ok(())
}
pub fn recent(data: &Path, p: &Value) -> R<Value> {
    fields(p, &[])?;
    let c = connection(data, false)?;
    let r = revision(&c)?;
    let v = c.query_row("SELECT id,json_extract(undo_payload_json,'$.asset_id'),json_extract(undo_payload_json,'$.name') FROM review_batches WHERE after_global_revision=?1 AND is_undone=0 AND json_extract(undo_payload_json,'$.operation')=?2 AND (SELECT count(*) FROM review_batches b WHERE b.is_undone=0 AND b.after_global_revision>=?1)=1 ORDER BY id LIMIT 1",params![r,FORM],|row|Ok(json!({"batch_id":row.get::<_,String>(0)?,"asset_id":row.get::<_,String>(1)?,"display_name":row.get::<_,String>(2)?,"global_revision":r}))).optional()?;
    Ok(json!({"recent":v}))
}
pub fn undo(data: &Path, p: &Value) -> R<Value> {
    let batch = id(&p["batch_id"])?;
    let mut c = connection(data,true)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let r = revision(&t)?;
    if p["confirm"]!=true || p["expected_revision"].as_i64()!=Some(r) { return Err(stale()) }
    let raw: String = t.query_row("SELECT undo_payload_json FROM review_batches WHERE id=?1 AND after_global_revision=?2 AND is_undone=0 AND (SELECT count(*) FROM review_batches b WHERE b.is_undone=0 AND b.after_global_revision>=?2)=1",params![batch,r],|r|r.get(0)).optional()?.ok_or_else(stale)?;
    let v: Value = serde_json::from_str(&raw).map_err(|_|stale())?;
    let a = id(&v["asset_id"])?;
    let before = &v["before"];
    if v["operation"]!=FORM || list(before,"assets")?.len()!=1 || before["assets"][0]["id"]!=a || t.query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE id=?)",[a],|r|r.get::<_,bool>(0))? { return Err(stale()) }
    check_detached(&t,before)?;
    // Restore the exact owned rows (including identities, entry intent,
    // timestamp and size receipts). The global revision fences the undo.
    for (table,_) in OWNED { insert_rows(&t,table,list(before,table)?)?; }
    for row in list(before,"discovery_candidates")? {
        if t.execute("UPDATE discovery_candidates SET target_asset_id=?,review_state=? WHERE id=? AND target_asset_id IS NULL AND review_state='unreviewed'",params![a,row["review_state"].as_str(),id(&row["id"]) ?])?!=1 { return Err(stale()) }
    }
    for row in list(before,"kb_documents")? {
        if t.execute("UPDATE kb_documents SET asset_id=?,deployment_id=?,entrypoint_id=? WHERE id=? AND asset_id IS NULL AND deployment_id IS NULL AND entrypoint_id IS NULL",params![row["asset_id"].as_str(),row["deployment_id"].as_str(),row["entrypoint_id"].as_str(),id(&row["id"]) ?])?!=1 { return Err(stale()) }
    }
    if capture(&t,a)? != *before { return Err(stale()) }
    if t.execute("UPDATE review_batches SET is_undone=1 WHERE id=? AND is_undone=0",[batch])?!=1 {return Err(stale())}
    let next=bump(&t,r)?;
    let result=json!({"undone_batch":batch,"restored_asset_id":a,"global_revision":next,"disk_mutation":false});
    t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,result.to_string()])?;
    t.commit()?;
    Ok(result)
}

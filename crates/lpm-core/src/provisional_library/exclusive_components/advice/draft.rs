//! Ordinary-library historical disabled association draft. A separate
//! declarative variant: it is not a formal deployment/session draft and none
//! of the existing personal-advice activation/simulation handlers accept it.
use super::*;
use rusqlite::{OptionalExtension,TransactionBehavior};
const FORMAT:&str="ordinary_component_draft_v1";
const PREFIX:&str="personal.ordinary.component.";
const JOURNAL:&str="rules.ordinary_component_draft_save";
// Bound persisted and readback bytes identically, including multibyte paths.
const MAX_MANIFEST_BYTES:usize=65_536;

fn exact(v:&Value,keys:&[&str])->bool{v.as_object().is_some_and(|o|o.len()==keys.len()&&keys.iter().all(|k|o.contains_key(*k)))}
fn text(v:&Value)->bool{v.as_str().is_some_and(|s|!s.is_empty()&&s.len()<=32760&&!s.chars().any(char::is_control))}
fn stable(v:&Value)->bool{v.as_str().is_some_and(open_location::stable_id)}
fn non_action(v:&Value)->bool{v["activation_supported"]==false&&v["automatic_relation_write"]==false&&v["changes_category"]==false}
fn sha(v:&Value)->String{digest(v.to_string().as_bytes())}
fn manifest_bytes_fit(v:&Value)->bool{v.to_string().len()<=MAX_MANIFEST_BYTES}
fn unavailable_draft()->crate::CoreError{err("ERR_STALE_REVISION","有效配套纠错建议已变化或不足，请刷新后重新预览。")}
fn duplicate()->crate::CoreError{err("ERR_VALIDATION","同一物理范围与条件的普通配套禁用草案已保存。请到识别规则查看。")}

fn manifest(s:&Value)->R<Value>{
    let scope=&s["scope"];let pattern=&s["pattern"];let examples=s["examples"].as_array().filter(|v|v.len()==2).ok_or_else(unavailable_draft)?;
    if s["status"]!="review_only_not_a_rule"||s["scope_limit"]!="same_latest_complete_saved_root_only"||
        s["sample_count"]!=2||s["saved_vault_note_path_unavailable"]!=true||
        !matches!(s["verification"].as_str(),Some("saved_structure_and_bounded_live_endpoint_checks"|"saved_structure_only"))||
        !exact(scope,&["report_digest","root_identity","volume_instance","root_path"])||!stable(&scope["report_digest"])||
        !exact(&scope["root_identity"],&["volume_id","file_id"])||!text(&scope["root_identity"]["volume_id"])||!text(&scope["root_identity"]["file_id"])||
        !text(&scope["volume_instance"])||!text(&scope["root_path"])||
        !exact(pattern,&["parent","child","relative_component_path"])||
        !matches!(pattern["parent"]["kind"].as_str(),Some("node"|"rust"))||!text(&pattern["parent"]["manifest"])||
        !text(&pattern["parent"]["entry"])||!text(&pattern["parent"]["entry_basis"])||
        !pattern["relative_component_path"].as_str().is_some_and(resource_collections::relative)||
        !exact(&pattern["child"],&["kind","marker","config","saved_note_identity"])||
        pattern["child"]["kind"]!="obsidian_vault"||pattern["child"]["saved_note_identity"]!=true||
        !text(&pattern["child"]["marker"])||!text(&pattern["child"]["config"])||
        examples.iter().any(|e|!exact(e,&["relation_revision","parent_id","child_id","parent_path","child_path"])||
            e["relation_revision"].as_i64().is_none_or(|r|r<=0)||!stable(&e["parent_id"])||!stable(&e["child_id"])||
            e["parent_id"]==e["child_id"]||!text(&e["parent_path"])||!text(&e["child_path"]))||
        examples[0]["parent_id"]==examples[1]["parent_id"]||examples[0]["child_id"]==examples[1]["child_id"]||
        examples[0]["relation_revision"].as_i64()>=examples[1]["relation_revision"].as_i64(){return Err(unavailable_draft())}
    // Same physical scope and exact condition -> a single saved local draft.
    // Reports and examples are historical evidence, not duplicate keys.
    let key=sha(&json!([FORMAT,scope["root_identity"],scope["volume_instance"],scope["root_path"],pattern]));
    Ok(json!({"format":FORMAT,"pack_id":format!("{PREFIX}{key}"),"version":"1.0.0",
        "intent":"suggest_component_review_only","activation_supported":false,"automatic_relation_write":false,"changes_category":false,
        "source":{"scope":scope,"examples":examples,"verification":s["verification"],"saved_vault_note_path_unavailable":true},
        "condition":pattern}))
}

fn plan(t:&Transaction<'_>,expected:i64)->R<Value>{
    if expected<=0{return Err(invalid())}
    let current:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
    if current!=expected{return Err(stale())}
    let scanning:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get(0))?;
    if scanning{return Err(err("ERR_BUSY","请等待本轮盘点结束。"))}
    let advice=derive(t,current)?;
    if advice["state"]!="available"{return Err(unavailable_draft())}
    let m=manifest(&advice["suggestion"])?;
    if !manifest_bytes_fit(&m){return Err(err("ERR_VALIDATION","普通配套草案内容过长，无法完整保存。"))}
    let pack=m["pack_id"].as_str().ok_or_else(corrupt)?;
    let exists:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM recognition_rule_packs WHERE pack_id=? AND version='1.0.0')",[pack],|r|r.get(0))?;
    if exists{return Err(duplicate())}
    let(n,bytes):(i64,i64)=t.query_row("SELECT count(*),COALESCE(sum(length(CAST(manifest_yaml AS BLOB))),0) FROM recognition_rule_packs",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
    if n>=64||bytes.saturating_add(m.to_string().len() as i64)>8*1024*1024{return Err(err("ERR_VALIDATION","本地规则草案存储已达上限。"))}
    let mut receipt=json!({"action":"save_disabled_ordinary_component_draft","expected_revision":expected,"source_type":"personal",
        "manifest":m,"manifest_sha256":sha(&m),"pure_read":true,"is_enabled":false,"activation_supported":false,
        "automatic_relation_write":false,"changes_category":false,"disk_mutation":false});
    receipt["digest"]=json!(sha(&receipt));Ok(receipt)
}

impl QualificationCatalog{
    pub fn component_rule_draft_preview(&self,expected:i64)->R<Value>{
        self.ensure_current()?;let mut db=current_catalog(&self.data,false)?;let t=db.transaction()?;
        let p=plan(&t,expected)?;t.commit()?;migration::verify_path(&self.data,&self.guard)?;
        if db.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get::<_,i64>(0))?!=expected{return Err(stale())}
        Ok(p)
    }
    pub fn component_rule_draft_save(&self,expected:i64,preview_digest:&str,confirm:bool)->R<Value>{
        if !confirm{return Err(err("ERR_CONFIRM_REQUIRED","请先核对范围和条件，明确确认仅保存为禁用草案。"))}
        if !open_location::stable_id(preview_digest){return Err(invalid())}
        self.ensure_current()?;let mut db=current_catalog(&self.data,true)?;let t=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        // Do not trust a renderer manifest or a previous read outside this transaction.
        let p=plan(&t,expected)?;
        if p["digest"]!=preview_digest{return Err(unavailable_draft())}
        let m=&p["manifest"];let next=revision(&t,expected)?;let id=migration::fresh_id()?;
        t.execute("INSERT INTO recognition_rule_packs(id,pack_id,version,name,author,source_type,is_enabled,manifest_yaml,installed_at) VALUES(?,?,'1.0.0','普通配套禁用草案','本地用户','personal',0,?,datetime('now'))",
            params![id,m["pack_id"].as_str().ok_or_else(corrupt)?,m.to_string()])?;
        let j=json!({"format":FORMAT,"rule_pack_id":id,"manifest_sha256":p["manifest_sha256"],"expected_revision":expected,"new_revision":next,
            "preview_digest":preview_digest,"enabled":false,"disk_mutation":false});
        t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,?,1,'completed',?,datetime('now'),datetime('now'))",
            params![migration::fresh_id()?,JOURNAL,j.to_string()])?;
        if t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1 AND global_revision=?",params![next,expected])?!=1{return Err(stale())}
        migration::verify_path(&self.data,&self.guard)?;t.commit()?;
        Ok(json!({"id":id,"catalog_revision":next,"saved":true,"variant":FORMAT,"manifest_sha256":p["manifest_sha256"],
            "is_enabled":false,"state":"ordinary_disabled_draft","activation_supported":false,"automatic_relation_write":false,
            "changes_category":false,"disk_mutation":false,"source_type":"personal"}))
    }
}

// Historical readback must not consult today's advice: revocation or a newer
// report invalidates a pending preview but never silently deletes or enables
// an already explicitly saved disabled draft.
pub(crate)fn list_item(c:&rusqlite::Connection,id:&str,rev:i64)->R<Option<Value>>{
    let row:Option<(String,String,String,bool,Option<String>)>=c.query_row("SELECT pack_id,version,source_type,is_enabled,CASE WHEN length(CAST(manifest_yaml AS BLOB))<=? THEN manifest_yaml END FROM recognition_rule_packs WHERE id=?",params![MAX_MANIFEST_BYTES as i64,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
    let Some((pack,version,source,enabled,raw))=row else{return Ok(None)};
    let m=raw.as_deref().and_then(|s|serde_json::from_str::<Value>(s).ok()).unwrap_or(Value::Null);
    if !pack.starts_with(PREFIX)&&m["format"]!=FORMAT{return Ok(None)}
    let invalid=||Some(json!({"id":id,"variant":FORMAT,"state":"unavailable","manifest":Value::Null,"activation_supported":false,"is_enabled":Value::Null}));
    if source!="personal"||version!="1.0.0"||enabled||!non_action(&m){return Ok(invalid())}
    let src=&m["source"];
    let s=json!({"scope":src["scope"],"examples":src["examples"],"pattern":m["condition"],"sample_count":2,"scope_limit":"same_latest_complete_saved_root_only",
        "status":"review_only_not_a_rule","verification":src["verification"],"saved_vault_note_path_unavailable":src["saved_vault_note_path_unavailable"]});
    if manifest(&s).ok().as_ref()!=Some(&m)||m["pack_id"]!=pack||raw.as_deref()!=Some(m.to_string().as_str()){return Ok(invalid())}
    let mut q=c.prepare("SELECT status,CASE WHEN length(CAST(detail_json AS BLOB))<=16384 THEN detail_json END FROM operation_journal WHERE operation_type=? AND json_extract(detail_json,'$.rule_pack_id')=? LIMIT 2")?;
    let records=q.query_map(params![JOURNAL,id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let [(status,Some(raw_j))]=records.as_slice() else{return Ok(invalid())};
    let j=serde_json::from_str::<Value>(raw_j).unwrap_or(Value::Null);
    if status!="completed"||!exact(&j,&["format","rule_pack_id","manifest_sha256","expected_revision","new_revision","preview_digest","enabled","disk_mutation"])||
        j["format"]!=FORMAT||j["rule_pack_id"]!=id||j["manifest_sha256"]!=sha(&m)||j["enabled"]!=false||j["disk_mutation"]!=false||
        !stable(&j["preview_digest"])||j["expected_revision"].as_i64().and_then(|v|v.checked_add(1))!=j["new_revision"].as_i64()||
        j["new_revision"].as_i64().is_none_or(|v|v<2||v>rev){return Ok(invalid())}
    Ok(Some(json!({"id":id,"variant":FORMAT,"state":"ordinary_disabled_draft","manifest":m,"manifest_sha256":sha(&m),
        "saved_revision":j["new_revision"],"activation_supported":false,"is_enabled":false,
        "historical_source_only":true,"automatic_relation_write":false,"changes_category":false})))
}

#[cfg(all(test,any(target_os="linux",windows)))]
mod tests;

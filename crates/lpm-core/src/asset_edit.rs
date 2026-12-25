//! REQ-API-02: edit ledger metadata, never modify an asset's files.
use crate::{err, CoreError};
use rusqlite::{params, Connection, Error, ErrorCode, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

fn map_write_error(error: Error) -> CoreError {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked | ErrorCode::ReadOnly
        | ErrorCode::PermissionDenied | ErrorCode::DiskFull | ErrorCode::SystemIoFailure
        | ErrorCode::CannotOpen) => err("ERR_IO_PERMISSION", "本机台账暂不可写；请检查占用、权限或磁盘空间后重试"),
        _ => error.into(),
    }
}

fn text(value: &Value, maximum: usize, multiline: bool, nonempty: bool) -> Result<&str, CoreError> {
    let s = value.as_str().ok_or_else(|| err("ERR_VALIDATION", "字段必须是文本"))?;
    if s.len() > maximum || (nonempty && s.trim().is_empty())
        || s.chars().any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t'))) {
        return Err(err("ERR_VALIDATION", "字段为空、过长或含不允许的控制字符"));
    }
    Ok(s)
}

/// Tags are personal, orthogonal labels (not installation provenance or physical edges).
fn tags(v:&Value)->Result<Vec<String>,CoreError>{
 pandian_m1_library_query::normalize_asset_tags(v).map_err(|_|err("ERR_VALIDATION","标签最多32项，单个标签最多48字符（144字节），不可含控制字符或为空"))
}
pub(crate) fn get(c:&Connection,id:&str)->Result<Value,CoreError>{
 let row=c.query_row("SELECT id,display_name,kind,primary_purpose,revision,purpose_source,is_favorite,quick_note,tags_json,is_pinned FROM assets WHERE id=?1",[id],|r|{
  let stored:String=r.get(8)?;let tags:Vec<String>=serde_json::from_str(&stored).map_err(|e|rusqlite::Error::FromSqlConversionFailure(8,rusqlite::types::Type::Text,Box::new(e)))?;
  Ok(json!({"id":r.get::<_,String>(0)?,"display_name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"primary_purpose":r.get::<_,String>(3)?,"revision":r.get::<_,i64>(4)?,"purpose_source":r.get::<_,String>(5)?,"is_favorite":r.get::<_,bool>(6)?,"quick_note":r.get::<_,String>(7)?,"tags":tags,"is_pinned":r.get::<_,bool>(9)?}))
 }).optional()?;
 row.ok_or_else(||err("ERR_NOT_FOUND","未找到资产"))
}

pub fn update(conn: &mut Connection, request: &Value) -> Result<Value, CoreError> {
    let obj = request.as_object().ok_or_else(|| err("ERR_VALIDATION", "请求必须为对象"))?;
    if obj.len() != 3 || obj.keys().any(|key| !matches!(key.as_str(), "asset_id" | "patch" | "expected_revision")) {
        return Err(err("ERR_VALIDATION", "只接受 asset_id、patch 和 expected_revision"));
    }
    let id = text(&request["asset_id"], 256, false, true)?;
    let revision = request["expected_revision"].as_i64().filter(|r| *r > 0)
        .ok_or_else(|| err("ERR_VALIDATION", "expected_revision 必须是正整数"))?;
    let patch = request["patch"].as_object().filter(|p| !p.is_empty())
        .ok_or_else(|| err("ERR_VALIDATION", "patch 必须是非空对象"))?;
    let (mut name, mut purpose, mut favorite, mut note, mut pinned) = (None, None, None, None, None);
    let mut tags_json:Option<String>=None;
    for (key, value) in patch {
        match key.as_str() {
            "display_name" => name = Some(text(value, 1024, false, true)?),
            "primary_purpose" => purpose = Some(text(value, 16_384, false, false)?),
            "is_favorite" => favorite = Some(value.as_bool().ok_or_else(|| err("ERR_VALIDATION", "收藏必须是布尔值"))?),
            "is_pinned" => pinned = Some(value.as_bool().ok_or_else(|| err("ERR_VALIDATION", "置顶必须是布尔值"))?),
            "tags" => tags_json=Some(Value::from(tags(value)?).to_string()),
            "quick_note" => note = Some(text(value, 65_536, true, false)?),
            _ => return Err(err("ERR_VALIDATION", "patch 包含不允许编辑的字段")),
        }
    }
    let purpose_source = purpose.map(|p| if p.trim().is_empty() { "unknown" } else { "user_confirmed" });
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(map_write_error)?;
    let rows = tx.execute(
        "UPDATE assets SET display_name=coalesce(?1,display_name),
         primary_purpose=coalesce(?2,primary_purpose), purpose_source=coalesce(?3,purpose_source),
         is_favorite=coalesce(?4,is_favorite), quick_note=coalesce(?5,quick_note), tags_json=coalesce(?8,tags_json), is_pinned=coalesce(?9,is_pinned),
         revision=revision+1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id=?6 AND revision=?7 AND revision<9223372036854775807",
        params![name, purpose, purpose_source, favorite, note, id, revision, tags_json, pinned],
    ).map_err(map_write_error)?;
    if rows == 0 {
        let current: Option<i64> = tx.query_row("SELECT revision FROM assets WHERE id=?1", [id], |r| r.get(0))
            .optional().map_err(map_write_error)?;
        return Err(match current {
            None => err("ERR_NOT_FOUND", "未找到资产"),
            Some(r) if r == revision => err("ERR_DB_INCOMPATIBLE", "资产修订号已溢出"),
            Some(_) => err("ERR_STALE_REVISION", "此资产已被修改；请重新读取后再编辑"),
        });
    }
    let changed = tx.execute(
        "UPDATE catalog_meta SET global_revision=global_revision+1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id=1 AND global_revision BETWEEN 1 AND 9223372036854775806", [],
    ).map_err(map_write_error)?;
    if changed != 1 {
        return Err(err("ERR_DB_INCOMPATIBLE", "全局修订号无效或已溢出"));
    }
    let global_revision: i64 = tx.query_row("SELECT global_revision FROM catalog_meta WHERE id=1", [], |r| r.get(0))
        .map_err(map_write_error)?;
    tx.commit().map_err(map_write_error)?;
    Ok(json!({"asset_id":id,"revision":revision+1,"global_revision":global_revision}))
}

//! Reclassify only the current discovery suggestions; raw recognition and files stay untouched.
use super::*;
use rusqlite::{OptionalExtension,TransactionBehavior};
use std::collections::BTreeMap;
fn bad()->CoreError{err("ERR_VALIDATION","批量分类字段无效")}
fn stale()->CoreError{err("ERR_STALE_REVISION","候选、筛选或台账已改变，请重新预览")}
fn check_keys(p:&Value,keys:&[&str])->R<()>{if p.as_object().is_none_or(|m|m.keys().any(|k|!keys.contains(&k.as_str()))){Err(bad())}else{Ok(())}}
fn allowed(k:&str)->bool{matches!(k,"app"|"project"|"package"|"cli_tool"|"learning_collection"|"archive"|"unknown"|"component"|"resource"|"environment"|"script"|"resource_pack"|"portable")}
fn current(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn bump(c:&Connection,rev:i64)->R<i64>{
 let next=rev.checked_add(1).ok_or_else(stale)?;
 if c.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1 AND global_revision=?",params![next,rev])?!=1{return Err(stale())}Ok(next)
}
fn nonce()->R<String>{
 let mut bytes=[0u8;16];getrandom::getrandom(&mut bytes).map_err(|_|err("ERR_IO_PERMISSION","无法生成批次编号"))?;
 Ok(bytes.iter().map(|b|format!("{b:02x}")).collect())
}
fn valid_batch(s:&str)->bool{s.len()==32&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn parse(raw:&str)->R<Value>{
 let v:Value=serde_json::from_str(raw).map_err(|_|err("ERR_DB_INCOMPATIBLE","候选记录不能读取"))?;
 if !v.is_object(){return Err(bad())}Ok(v)
}
fn digest_bytes(raw:&str)->String{format!("{:x}",Sha256::digest(raw.as_bytes()))}
type Change=(String,Value,Value);
type Plan=(Value,Vec<Change>);
fn plan(c:&Connection,p:&Value)->R<Plan>{
 let kind=p["kind"].as_str().filter(|k|allowed(k)).ok_or_else(bad)?;
 let(sid,mut ids,rev)=pandian_discovery_panel_read::exact_selection(c,p["selection"].clone()).map_err(|e|err(e.code,"筛选范围不可用，请重新选择"))?;
 if ids.len()>10_000{return Err(err("ERR_VALIDATION","一次最多归类 10000 条，请缩小筛选范围"))}
 ids.sort_unstable();
 let mut q=c.prepare("SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND id=?")?;
 let mut changes=Vec::new();let mut markers=Vec::new();let mut counts=BTreeMap::<String,usize>::new();let mut bytes=0usize;let mut pinned=0;
 for id in &ids{
  let raw:String=q.query_row(params![sid,id],|r|r.get(0))?;
  bytes=bytes.saturating_add(raw.len());
  if raw.len()>256*1024-80||bytes>24*1024*1024{return Err(err("ERR_VALIDATION","候选证据合计过大，请缩小筛选范围"))}
  let v=parse(&raw)?;
  crate::root_review::require_fresh_candidate(c,&sid,id)?;
  if v["manual_decision"].is_object(){pinned+=1;continue;}
  let old=v["manual_bulk_kind"].as_str().or(v["kind"].as_str()).filter(|k|allowed(k)).unwrap_or("unknown");
  if old==kind{continue}
  *counts.entry(old.into()).or_default()+=1;
  markers.push(json!([id,digest_bytes(&raw)]));
  changes.push((id.to_owned(),v["manual_bulk_kind"].clone(),v));
 }
 let digest=digest_bytes(&json!(["bulk_kind.v55",sid,rev,p["selection"],kind,ids,markers]).to_string());
 Ok((json!({"session_id":sid,"expected_revision":rev,"selected_count":ids.len(),"changed_count":changes.len(),"protected_pinned":pinned,"unchanged_count":ids.len()-changes.len()-pinned,"before_counts":counts,"after_kind":kind,"digest":digest,"scope":"current_scan_review_only"}),changes))
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 check_keys(p,&["selection","kind"])?;
 let c=connection(data,false)?;Ok(plan(&c,p)?.0)
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 check_keys(p,&["selection","kind","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先预览并确认分类"))}
 let c=connection(data,false)?;
 // Recompute the exact selection at the required revision, then re-check under write lock.
 let(v,changed)=plan(&c,p)?;
 if p["digest"]!=v["digest"]{return Err(stale())}
 let rev=v["expected_revision"].as_i64().ok_or_else(bad)?;
 let count=changed.len();
 if count==0{return Ok(json!({"changed_count":0,"global_revision":rev,"restore_point_id":null}))}
 drop(c);
 // Same verified managed database snapshot as registration/pinning. No scanned target is backed up.
 let restore=catalog_snapshot(data,true)?;
 let mut c=connection(data,true)?;
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if current(&t)?!=rev{return Err(stale())}
 let exact_restore=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,rev],|r|r.get::<_,bool>(0))?;
 if !exact_restore{return Err(stale())}
 let mut undo=Vec::with_capacity(count);
 for(id,previous,mut row) in changed{
  crate::root_review::require_fresh_candidate(&t,v["session_id"].as_str().ok_or_else(bad)?,&id)?;
  row["manual_bulk_kind"]=v["after_kind"].clone();
  let encoded=row.to_string();
  if t.execute("UPDATE discovery_candidates SET proposed_asset_json=? WHERE scan_id=? AND id=?",params![encoded,v["session_id"].as_str(),id])?!=1{return Err(stale())}
  undo.push(json!({"id":id,"previous":previous,"after":digest_bytes(&encoded)}));
 }
 let batch=nonce()?;
 let next=bump(&t,rev)?;
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",
 params![batch,rev,next,json!({"version":55,"session":v["session_id"],"restore_point_id":restore,"changes":undo}).to_string()])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.classify_apply',?,1,'completed',?,datetime('now'),datetime('now'))",params![batch,restore,json!({"changed_count":count,"scope":"current_scan_review_only"}).to_string()])?;
 t.commit()?;
 Ok(json!({"batch_id":batch,"changed_count":count,"global_revision":next,"restore_point_id":restore}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 check_keys(p,&["batch_id","expected_revision","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","须明确确认撤销本次分类"))}
 let id=p["batch_id"].as_str().filter(|s|valid_batch(s)).ok_or_else(bad)?;
 let rev=p["expected_revision"].as_i64().ok_or_else(bad)?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if current(&t)?!=rev{return Err(stale())}
 let undo:String=t.query_row("SELECT undo_payload_json FROM review_batches WHERE id=? AND after_global_revision=? AND is_undone=0",params![id,rev],|r|r.get(0)).optional()?.ok_or_else(stale)?;
 let val=parse(&undo)?;
 if val["version"]!=55{return Err(stale())}
 let sid=val["session"].as_str().ok_or_else(bad)?;
 let changes=val["changes"].as_array().filter(|v|!v.is_empty()&&v.len()<=10_000).ok_or_else(bad)?;
 for x in changes{
  let item=x["id"].as_str().ok_or_else(bad)?;
  let raw:String=t.query_row("SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND id=?",params![sid,item],|r|r.get(0)).optional()?.ok_or_else(stale)?;
  if x["after"]!=digest_bytes(&raw){return Err(stale())}
  let mut v=parse(&raw)?;
  if let Some(previous)=x["previous"].as_str().filter(|k|allowed(k)){v["manual_bulk_kind"]=json!(previous)}else{v.as_object_mut().ok_or_else(bad)?.remove("manual_bulk_kind");}
  if t.execute("UPDATE discovery_candidates SET proposed_asset_json=? WHERE scan_id=? AND id=?",params![v.to_string(),sid,item])?!=1{return Err(stale())}
 }
 let next=bump(&t,rev)?;
 t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.classify_undo',?,1,'completed',?,datetime('now'),datetime('now'))",params![nonce()?,val["restore_point_id"].as_str(),json!({"batch_id":id,"restored_candidates":changes.len()}).to_string()])?;
 t.commit()?;
 Ok(json!({"restored_candidates":changes.len(),"global_revision":next}))
}

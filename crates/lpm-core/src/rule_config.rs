//! Config snapshots bind exact local active rule bytes, and are checked before
//! observation and inside the staging transaction. No candidate execution.
use super::*;
use pandian_recognize_m1_dev::Rules;
use pandian_native_catalog_bridge::active_set;
fn approved_error(_:String)->CoreError{err("ERR_STALE_REVISION","规则启停审批集合不完整或实际规则与确认不一致") }
const MAX_ACTIVE:usize=4;
struct PackRow{id:String,pack:String,version:String,source:String,raw:String,enabled:bool}
fn sha(raw:&[u8])->String{format!("{:x}",Sha256::digest(raw))}
fn rows(c:&Connection,chosen:Option<&str>)->R<Vec<PackRow>>{
 let mut st=c.prepare("SELECT id,pack_id,version,source_type,CASE WHEN length(CAST(manifest_yaml AS BLOB))<=524288 THEN manifest_yaml END,is_enabled FROM recognition_rule_packs WHERE is_enabled=1 OR id=? ORDER BY pack_id,version,id LIMIT 10")?;
 let out=st.query_map([chosen],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,bool>(5)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if out.len()>2*MAX_ACTIVE+1{return Err(err("ERR_VALIDATION","启用规则数超限"))}
 out.into_iter().map(|(id,pack,version,source,raw,enabled)|Ok(PackRow{id,pack,version,source,raw:raw.ok_or_else(||err("ERR_VALIDATION","规则包超过安全上限"))?,enabled})).collect()
}
pub struct Snapshot{pub receipt:Value,pub rules:Rules}
fn compile(items:&[PackRow])->R<Snapshot>{
 use std::collections::BTreeSet;
 if items.iter().any(|r|r.enabled&&!matches!(r.source.as_str(),"imported"|"personal")){return Err(err("ERR_VALIDATION","已启用规则来源不支持"))}
 let enabled=items.iter().filter(|r|r.enabled&&r.source=="imported").collect::<Vec<_>>();
 if enabled.len()>MAX_ACTIVE{return Err(err("ERR_VALIDATION","最多同时启用4个外部规则包"))}
 let mut ids=BTreeSet::new();let mut packs=vec![];
 for row in &enabled{
  if row.source!="imported"||!ids.insert(&row.pack){return Err(err("ERR_VALIDATION","只支持外部包且同包仅可启用一个版本"))}
  let m=pandian_recognize_m1_dev::validate_import(row.raw.as_bytes()).map_err(|e|err("ERR_VALIDATION",e))?;
  if m.pack_id!=row.pack||m.version!=row.version{return Err(err("ERR_VALIDATION","已保存清单与包标识或版本不一致"))}
  packs.push(json!({"id":row.id,"pack_id":row.pack,"version":row.version,"manifest_sha256":sha(row.raw.as_bytes())}));
 }
 let raw=enabled.iter().map(|r|r.raw.as_bytes()).collect::<Vec<_>>();
 let rules=Rules::compile_active(&raw).map_err(|e|err("ERR_VALIDATION",e))?;
 let builtin=sha(include_bytes!("../../lpm-rules/src/rules.json"));
 let semantic=packs.iter().map(|r|json!([r["pack_id"],r["version"],r["manifest_sha256"]])).collect::<Vec<_>>();
 let hash=if packs.is_empty(){builtin.clone()}else{sha(json!(["active-overlay-v85",builtin,sha(include_bytes!("../../lpm-rules/src/lib.rs")),semantic]).to_string().as_bytes())};
 Ok(Snapshot{receipt:json!({"hash":hash,"builtin_hash":builtin,"packs":packs,"ordinary_only":true}),rules})
}
pub fn snapshot(c:&Connection)->R<Snapshot>{
 let state=active_set::checked(c,None).map_err(approved_error)?;
 let mut s=compile(&rows(c,None)?)?;
 if s.receipt["packs"]!=json!(state.packs){return Err(approved_error(String::new()))}
 let personal=crate::component_ledger::advice_active_receipt(c)?;
 if personal!=json!(state.personal_receipts()){return Err(approved_error(String::new()))}
 s.receipt=active_set::snapshot_receipt(&state);Ok(s)
}
pub fn personal_active(s:&Value)->bool{s["personal_advice_v103"].as_array().is_some_and(|a|!a.is_empty())||s["personal_advice_v102"].is_object()}
pub fn any_active(s:&Value)->bool{active(s)||personal_active(s)}
pub fn active(s:&Value)->bool{s["packs"].as_array().is_some_and(|a|!a.is_empty())}
fn revision(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn plan(c:&Connection,p:&Value,apply:bool)->R<Value>{
 let fields=if apply{&["id","enabled","expected_revision","digest","confirm"][..]}else{&["id","enabled"][..]};
 if p.as_object().is_none_or(|o|o.keys().any(|k|!fields.contains(&k.as_str()))){return Err(err("ERR_VALIDATION","启停规则请求字段无效"))}
 let id=p["id"].as_str().filter(|s|!s.is_empty()&&s.len()<=128).ok_or_else(||err("ERR_VALIDATION","包编号无效"))?;
 let enable=p["enabled"].as_bool().ok_or_else(||err("ERR_VALIDATION","须明确选择启用或禁用"))?;
 let state=active_set::checked(c,if enable{None}else{Some(id)}).map_err(approved_error)?;
 let personal=crate::component_ledger::advice_active_receipt(c).or_else(|e|if !enable{crate::component_ledger::advice_active_receipt_from_set(c,&state)}else{Err(e)})?;
 if personal!=json!(state.personal_receipts()){return Err(approved_error(String::new()))}
 let mut items=rows(c,Some(id))?;
 let before=compile(&items).map(|s|s.receipt);
 if enable{let b=before.as_ref().map_err(|_|err("ERR_STALE_REVISION","现有启用规则不安全"))?;if b["packs"]!=json!(state.packs){return Err(approved_error(String::new()))}}
 let item=items.iter_mut().find(|r|r.id==id).ok_or_else(||err("ERR_NOT_FOUND","规则包不存在"))?;
 if item.source!="imported"{return Err(err("ERR_VALIDATION","只能更改明确导入的规则包"))}
 let old=item.enabled;let fingerprint=sha(item.raw.as_bytes());item.enabled=enable;
 let after=compile(&items)?.receipt;
 if !enable{let expected=state.packs.iter().filter(|p|p["id"]!=id).cloned().collect::<Vec<_>>();if after["packs"]!=json!(expected){return Err(approved_error(String::new()))}}
 let mut result=json!({"id":id,"enabled":enable,"changed":old!=enable,"expected_revision":revision(c)?,"manifest_sha256":fingerprint,"before":before.ok(),"after":after,"scanned":false,"ordinary_only":true,"approval_protocol":active_set::PROTOCOL,"before_set":state.set(),"previous_set_sha256":state.marker,"personal_advice_count":state.personal.len()});
 result["digest"]=json!(sha(result.to_string().as_bytes()));Ok(result)
}
pub fn preview(data:&Path,p:&Value)->R<Value>{let c=connection(data,false)?;let t=c.unchecked_transaction()?;let v=plan(&t,p,false)?;t.commit()?;Ok(v)}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","须先核对明确启停规则"))}
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let rev=revision(&t)?;if p["expected_revision"].as_i64()!=Some(rev){return Err(err("ERR_STALE_REVISION","规则或台账已经变化，请重新预览"))}
 let r=plan(&t,p,true)?;if p["digest"]!=r["digest"]{return Err(err("ERR_STALE_REVISION","规则启停预览已变化"))}
 let busy:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|q|q.get(0))?;
 if busy{return Err(err("ERR_STALE_REVISION","已有扫描，结束或取消后才能启停规则"))}
 let mut next=rev;
 if r["changed"]==true{
  next=rev.checked_add(1).ok_or_else(||err("ERR_DB_INCOMPATIBLE","修订号溢出"))?;
  if t.execute("UPDATE recognition_rule_packs SET is_enabled=? WHERE id=?",params![p["enabled"].as_bool(),p["id"].as_str()])?!=1{return Err(err("ERR_STALE_REVISION","规则记录变化"))}
  t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",params![next])?;
  active_set::append(&t,"rules.set_enabled",&migration::fresh_id()?,&migration::fresh_id()?,&r).map_err(approved_error)?;
 }
 let actual=snapshot(&t)?.receipt;t.commit()?;Ok(json!({"id":p["id"],"is_enabled":p["enabled"],"changed":r["changed"],"catalog_revision":next,"rule_engine":actual,"scanned":false}))
}

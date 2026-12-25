//! Future scans only. Never reads the selected paths, launches a scan, or erases an existing baseline.
use super::*;
use std::collections::BTreeSet;
fn parse_id(p:&Value)->R<&str>{p["root_id"].as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(||err("ERR_VALIDATION","无效的登记范围编号"))}
fn valid_rel(s:&str)->bool{!s.is_empty()&&s.len()<=2048&&!s.chars().any(char::is_control)&&!s.contains(['\\',':','*','?','<','>','|','"'])&&s.split('/').all(|v|!v.is_empty()&&v!="."&&v!=".."&&v.len()<=255&&!v.ends_with([' ','.']))}
fn fetch(c:&Connection,rid:&str)->R<(i64,Vec<String>)>{let (rev,raw):(i64,String)=c.query_row("SELECT m.global_revision,r.exclude_patterns_json FROM scan_roots r CROSS JOIN catalog_meta m WHERE r.id=? AND m.id=1",[rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","未找到登记范围"))?;if raw.len()>65536{return Err(err("ERR_VALIDATION","既有排除项超过可编辑限额"))}let paths:Vec<String>=serde_json::from_str(&raw).map_err(|_|err("ERR_VALIDATION","既有范围排除不可编辑"))?;if paths.len()>64||paths.iter().any(|s|!valid_rel(s)){return Err(err("ERR_VALIDATION","既有排除不能安全覆盖"))} Ok((rev,paths))}
pub fn read(c:&Connection,p:&Value)->R<Value>{if p.as_object().is_none_or(|v|v.len()!=1){return Err(err("ERR_VALIDATION","参数无效"))}let rid=parse_id(p)?;let (rev,paths)=fetch(c,rid)?;Ok(json!({"root_id":rid,"revision":rev,"paths":paths,"scanned":false}))}
pub fn write(data:&Path,p:&Value)->R<Value>{
 if p.as_object().is_none_or(|v|v.len()!=4||v.keys().any(|s|!["root_id","paths","expected_revision","confirm"].contains(&s.as_str()))){return Err(err("ERR_VALIDATION","范围排除参数无效"))}
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请先核对范围排除"))}let id=parse_id(p)?;let supplied=p["paths"].as_array().filter(|v|v.len()<=64).ok_or_else(||err("ERR_VALIDATION","单个根最多保存64条明确相对路径"))?;
 let mut paths=BTreeSet::new();for v in supplied {let path=v.as_str().filter(|s|valid_rel(s)).ok_or_else(||err("ERR_VALIDATION","只能排除本根内的相对路径，不接受通配符或上级路径"))?;paths.insert(path.to_owned());}
 let raw=json!(paths).to_string();if raw.len()>65536{return Err(err("ERR_VALIDATION","范围排除数据过大"))}
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (rev,previous)=fetch(&tx,id)?;if p["expected_revision"].as_i64()!=Some(rev){return Err(err("ERR_STALE_REVISION","扫描设置已经变化，请重新打开后再确认"))}
 let changed=previous.into_iter().collect::<BTreeSet<_>>()!=paths;
 let new=if changed{let next=rev.checked_add(1).ok_or_else(||err("ERR_DB_INCOMPATIBLE","无法推进版本"))?;tx.execute("UPDATE scan_roots SET exclude_patterns_json=? WHERE id=?",params![raw,id])?;tx.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",params![next])?;next}else{rev};
 tx.commit()?;Ok(json!({"root_id":id,"revision":new,"paths":paths,"changed":changed,"scanned":false,"prior_sessions_rewritten":false}))
}

//! Audit evidence: default anonymous, never a deletion/ownership policy.
use super::*;
#[derive(Deserialize)]#[serde(deny_unknown_fields)]pub(super) struct Query{
 pub(super) session_id:String,pub(super) root_id:String,#[serde(default)]include_local_labels:bool,
 #[serde(default="default_page")]page:usize,#[serde(default="default_size")]page_size:usize,
}
pub(super) fn read(c:&Connection,p:Query,revision:i64)->Result<Value>{
 let offset=pages(p.page,p.page_size)?;let(s,r,_)=context(c,&p.session_id,Some(&p.root_id))?;let labels=p.include_local_labels&&r.as_ref().is_some_and(|r|!r.anonymous);
 let (bytes,raw):(Option<i64>,Option<String>)=c.query_row("SELECT n,CASE WHEN n<=4194304 THEN v END FROM (SELECT v,length(CAST(v AS BLOB)) n FROM (SELECT json_extract(summary_json,'$.exclusion_evidence_v1') v FROM scan_sessions WHERE id=?1))",[&s.id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 let Some(_)=bytes else{return Ok(json!({"state":"not_recorded","session_id":s.id,"revision":revision,"items":[],"total_events":null,"total_returnable":null,"withheld":null,"can_act":false}))};
 let v=object(&raw.ok_or_else(||err("ERR_READ_BUDGET"))?,4194304)?;
 let events=v["events"].as_array().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;let state=text(&v,"state");
 let (Some(total),Some(withheld))=(v["total_events"].as_u64(),v["withheld"].as_u64())else{return Err(err("ERR_READ_INCOMPATIBLE"))};
 if v["version"]!=1||!matches!(state,"complete"|"partial"|"unavailable")||events.len()>8192||withheld.checked_add(events.len() as u64)!=Some(total){return Err(err("ERR_READ_INCOMPATIBLE"))}
 let mut rows=Vec::new();
 for e in events.iter().skip(offset).take(p.page_size){
  let id=text(e,"path_id");let path=text(e,"relative_path");if id.len()!=64||!id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))||!rel(path){return Err(err("ERR_READ_INCOMPATIBLE"))}
  let source=text(e,"source");if !matches!(source,"recognizer"|"user_scope"|"scanner_policy"|"filesystem"|"scan_control"){return Err(err("ERR_READ_INCOMPATIBLE"))}
  if ["reason","rule_id","status"].iter().any(|k|!token(text(e,k))){return Err(err("ERR_READ_INCOMPATIBLE"))}
  rows.push(json!({"path_ref":id,"relative_path":if labels{Some(path)}else{None},"label":if labels{Some(path)}else{None},"source":source,"reason":e["reason"],"rule_id":e["rule_id"],"status":e["status"]}));
 }
 Ok(json!({"revision":revision,"session_id":s.id,"state":state,"items":rows,"total_events":total,"total_returnable":events.len(),"withheld":withheld,"page":p.page,"page_size":p.page_size,"can_act":false}))
}

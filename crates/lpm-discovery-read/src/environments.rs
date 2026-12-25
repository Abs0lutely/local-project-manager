//! Same-session observed environment markers, strictly informational.
use super::*;
#[derive(Deserialize)]#[serde(deny_unknown_fields)]
pub(super) struct Query{session_id:String,root_id:String,#[serde(default)]include_local_labels:bool,#[serde(default="default_page")]page:usize,#[serde(default="default_size")]page_size:usize}
pub(super) fn read(c:&Connection,p:Query,revision:i64)->Result<Value>{
 let offset=pages(p.page,p.page_size)?;let (s,r,_)=context(c,&p.session_id,Some(&p.root_id))?;
 let labels=p.include_local_labels&&r.as_ref().is_some_and(|x|!x.anonymous);
 let (size,raw):(Option<i64>,Option<String>)=c.query_row("SELECT length(x),CASE WHEN length(CAST(x AS BLOB))<=?2 THEN x ELSE NULL END FROM (SELECT json_extract(summary_json,'$.environment_evidence_v65') x FROM scan_sessions WHERE id=?1)",rusqlite::params![s.id,512*1024+4096],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 let blank=||json!({"session_id":s.id,"revision":revision,"state":"not_recorded","total_recognized":null,"withheld":null,"total_matches":0,"items":[],"can_act":false,"source":"same_scan_environment_markers"});
 if size.is_none(){return Ok(blank())}
 let v=object(raw.as_ref().ok_or_else(||err("ERR_READ_BUDGET"))?,512*1024+4096)?;
 let state=text(&v,"state");if v["version"]!=1||v["source"]!="same_scan_environment_markers"||!matches!(state,"complete"|"partial"|"unavailable"){return Err(err("ERR_READ_INCOMPATIBLE"))}
 let rows=v["items"].as_array().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 let total=v["total_recognized"].as_u64().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;let withheld=v["withheld"].as_u64().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 if rows.len()>256||withheld.checked_add(rows.len() as u64)!=Some(total){return Err(err("ERR_READ_INCOMPATIBLE"))}
 let id=|p:&str|hash(&format!("scope-location\0{}\0{}",s.id,p));
 let mut items=Vec::new();
 for row in rows.iter().skip(offset).take(p.page_size){
    let path=inherit(row,"path").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;let marker=inherit(row,"marker").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
    let kind=text(row,"environment_kind");if !matches!(kind,"venv"|"conda"){return Err(err("ERR_READ_INCOMPATIBLE"))}
    let raw=row["verified_nested_files"].as_array().filter(|a|a.len()<=64).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
    let count=row["observed_nested_files"].as_u64().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
    let omitted=row["withheld_nested_files"].as_u64().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
    if omitted.checked_add(raw.len() as u64)!=Some(count){return Err(err("ERR_READ_INCOMPATIBLE"))}
    let tools=raw.iter().map(|x|{let rel=inherit(x,"path").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;Ok(json!({"location_ref":id(rel),"display_name":safe_label(rel,labels),"is_confirmed_entry":false}))}).collect::<Result<Vec<_>>>()?;
    items.push(json!({"location_ref":id(path),"display_name":safe_label(path,labels),"environment_kind":kind,"marker_label":safe_label(marker,labels),"marker_ref":id(marker),"nested_files_observed":count,"nested_files":tools,"nested_files_withheld":omitted,"runtime_verified":false,"exclusive_owner_known":false,"counts_as_main":false,"can_act":false}));
 }
 Ok(json!({"session_id":s.id,"revision":revision,"state":state,"total_recognized":total,"withheld":withheld,"total_matches":rows.len(),"items":items,"page":p.page,"page_size":p.page_size,"source":"same_scan_environment_markers","can_act":false}))
}

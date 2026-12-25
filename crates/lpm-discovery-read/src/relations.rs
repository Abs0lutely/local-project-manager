//! Read only a specific discovery session; proposed edges can neither launch nor move anything.
use super::*;
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub(super) struct Query{
 session_id:String, root_id:String, #[serde(default)]location_ref:Option<String>,
 #[serde(default)]include_local_labels:bool, #[serde(default="default_page")]page:usize,
 #[serde(default="default_size")]page_size:usize,
}
const KINDS:[&str;10]=["bundled_component","uses_resource","uses_environment","worktree_of","archive_of","workspace_member","parent_child","course_chapter","deployment_of","distribution_member"];
const MAX_JSON:usize=4*1024*1024;
pub(super) fn read(c:&Connection,p:Query,revision:i64)->Result<Value>{
 let offset=pages(p.page,p.page_size)?;
 if p.location_ref.as_ref().is_some_and(|s|s.len()!=64||!s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))){return Err(err("ERR_VALIDATION"))}
 let (s,r,_)=context(c,&p.session_id,Some(&p.root_id))?;
 let labels=p.include_local_labels&&r.as_ref().is_some_and(|x|!x.anonymous);
 let (size,raw):(Option<i64>,Option<String>)=c.query_row(
   "SELECT length(x), CASE WHEN length(CAST(x AS BLOB))<=?2 THEN x ELSE NULL END FROM (SELECT json_extract(summary_json,'$.relation_evidence_v1') x FROM scan_sessions WHERE id=?1)",rusqlite::params![s.id,MAX_JSON],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 let blank=|state:&str|json!({"session_id":s.id,"revision":revision,"state":state,"total_recognized":null,"withheld":null,"total_matches":0,"items":[],"source":"same_scan_observed","can_act":false,"scope":"recognized_edges_only"});
 if size.is_none(){return Ok(blank("not_recorded"))}
 let facts=object(raw.as_ref().ok_or_else(||err("ERR_READ_BUDGET"))?,MAX_JSON)?;
 let state=text(&facts,"state");
 if facts["version"]!=1||facts["producer"]!="same_scan_observed"||!matches!(state,"complete"|"partial"|"unavailable"){return Err(err("ERR_READ_INCOMPATIBLE"))}
 let edges=facts["edges"].as_array().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 let recognized=facts["total_recognized"].as_u64().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 let withheld=facts["withheld"].as_u64().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 if edges.len()>10000||withheld.checked_add(edges.len() as u64)!=Some(recognized){return Err(err("ERR_READ_INCOMPATIBLE"))}
 let mut count=0;let mut items=vec![];
 for e in edges{
   let from=inherit(e,"from").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;let to=inherit(e,"to").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
   let kind=text(e,"kind");if !KINDS.contains(&kind)||from==to{return Err(err("ERR_READ_INCOMPATIBLE"))}
   let id=|p:&str|hash(&format!("scope-location\0{}\0{}",s.id,p));
   let (a,b)=(id(from),id(to));if p.location_ref.as_ref().is_some_and(|needle|needle!=&a&&needle!=&b){continue}
   if count>=offset&&items.len()<p.page_size{
    items.push(json!({"kind":kind,"from_ref":a,"to_ref":b,"from_label":safe_label(from,labels),"to_label":safe_label(to,labels),"lifetime":"this_scan","user_confirmed":false}));
   }count+=1;
 }
 Ok(json!({"session_id":s.id,"revision":revision,"state":state,"total_recognized":recognized,"withheld":withheld,"total_matches":count,"items":items,"page":p.page,"page_size":p.page_size,"source":"same_scan_observed","can_act":false,"scope":"recognized_edges_only"}))
}

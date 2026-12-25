//! Relation receipts are informational engine projections, not asset ownership.
//! Only this checked projection enters scan_sessions.summary_json.
use crate::{branch_coverage,rel,word};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};
pub const MAX_EDGES:usize=512;
pub const MAX_BYTES:usize=512*1024;
const MAX_ENDPOINT_PATH_BYTES:usize=2048;

pub fn relation_path(p:&str)->bool{
 rel(p)&&p.len()<=MAX_ENDPOINT_PATH_BYTES&&p.split('/').all(|s|{
    if s=="."{return p=="."}
    let stem=s.split('.').next().unwrap_or("").to_ascii_uppercase();
    s.len()<=255&&!s.ends_with(['.',' '])&&!s.contains('%')&&
    !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CLOCK$"|"CONIN$"|"CONOUT$")&&
    !(stem.chars().count()==4&&(stem.starts_with("COM")||stem.starts_with("LPT"))&&
      stem.chars().last().is_some_and(|c|c.is_ascii_digit()||matches!(c,'¹'|'²'|'³')))
 })
}
pub struct Coverage<'a>(branch_coverage::Index<'a>);
impl<'a> Coverage<'a>{
 pub fn new(coverage:&'a[Value])->Self{Self(branch_coverage::Index::new(coverage))}
 pub fn contains(&self,p:&str)->bool{self.0.safe_relation_endpoint(p)}
}
pub fn relation_type(s:&str)->bool{
 matches!(s,"bundled_component"|"uses_resource"|"uses_environment"|"parent_child"|"course_chapter"|
   "workspace_member"|"worktree_of"|"archive_of"|"deployment_of"|"distribution_member")
}
pub fn relation_identity<'a>(v:&'a Value,volume:&str)->Option<(&'a str,&'a str)>{
 let vol=v["volume_id"].as_str()?;
 let id=v["file_id"].as_str()?;
 (vol==volume&&word(vol)&&word(id)&&!id.bytes().all(|c|c==b'0')).then_some((vol,id))
}
pub fn receipt(state:&str,total:usize,edges:Vec<Value>)->Value{
 json!({"version":1,"state":state,"producer":"same_scan_observed","total_recognized":total,
   "withheld":total.saturating_sub(edges.len()),"edges":edges})
}
fn triple(v:&Value)->Option<(&str,&str,&str)>{
 let (f,t,k)=(v["from"].as_str()?,v["to"].as_str()?,v["kind"].as_str()?);
 (f!=t&&relation_path(f)&&relation_path(t)&&relation_type(k)).then_some((f,t,k))
}
/// Keep an independently derived count and verify every edge against this
/// transaction's engine output, bounded metadata witness + branch coverage.
pub(super) fn validate(value:&Value,local:&branch_coverage::Index<'_>,volume:&str,can_stage:bool)->Value{
 let Some(claim)=value.get("relation_evidence_v1")else{return Value::Null};
 let raw=value["relations"].as_array();
 let total=raw.map_or(0,Vec::len);
 if !can_stage||raw.is_none(){return receipt("unavailable",total,vec![])}
 let Some(ev)=claim["edges"].as_array()else{return receipt("partial",total,vec![])};
 if claim["version"]!=1||claim["producer"]!="same_scan_observed"||!matches!(claim["state"].as_str(),Some("complete"|"partial"))||
    claim["total_recognized"].as_u64()!=Some(total as u64)||ev.len()>total||
    claim["withheld"].as_u64()!=Some(total.saturating_sub(ev.len()) as u64)||ev.len()>MAX_EDGES {
    return receipt("partial",total,vec![])
 }
 let Some(witness)=value["relation_observations_v1"].as_array().filter(|r|r.len()<=MAX_EDGES*2)else{
    return receipt("partial",total,vec![]);
 };
 let mut observed=BTreeMap::new();let mut ambiguous=BTreeSet::new();
 for w in witness{
    let Some(p)=w["path"].as_str().filter(|p|relation_path(p))else{continue};
    let Some(id)=relation_identity(&w["identity"],volume)else{continue};
    if observed.insert(p,id).is_some(){ambiguous.insert(p);}
 }
 // Index only requested triples (at most MAX_EDGES), never clone every raw relation.
 let proposed:BTreeSet<_>=ev.iter().filter_map(triple).collect();
 let mut recognized=BTreeMap::new();
 for r in raw.into_iter().flatten(){
   if let Some(key)=triple(r).filter(|k|proposed.contains(k)){let n=recognized.entry(key).or_insert(0u8);*n=n.saturating_add(1);}
 }
 let mut result=Vec::new();let mut seen=BTreeSet::new();let mut bytes=0usize;
 for e in ev{
    let Some((f,t,k))=triple(e)else{continue};
    let key=(f,t,k);
    if recognized.get(&key)!=Some(&1)||!seen.insert(key)||ambiguous.contains(f)||ambiguous.contains(t)||
       !local.safe_relation_endpoint(f)||!local.safe_relation_endpoint(t){continue;}
    let (Some(fi),Some(ti))=(relation_identity(&e["from_identity"],volume),relation_identity(&e["to_identity"],volume))else{continue};
    if fi==ti||observed.get(f)!=Some(&fi)||observed.get(t)!=Some(&ti){continue;}
    let safe=json!({"from":f,"to":t,"kind":k,"from_identity":{"volume_id":fi.0,"file_id":fi.1},"to_identity":{"volume_id":ti.0,"file_id":ti.1}});
    let size=safe.to_string().len().saturating_add(1);
    if bytes.saturating_add(size)>MAX_BYTES{continue;}bytes+=size;
    result.push(safe);
 }
 let state=if result.len()==total&&claim["state"]=="complete"{"complete"}else{"partial"};
 receipt(state,total,result)
}

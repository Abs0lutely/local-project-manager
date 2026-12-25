//! Pure relation-axis aggregation of bounded per-rule advisory receipts.
//! Never chooses a parent when rules or stronger observations disagree.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
pub const FORMAT:&str="personal_component_advice_set_v103";
const MAX_RULES:usize=4;
const MAX_ITEMS:usize=256;
const MAX_RAW:usize=2*1024*1024;
const STATES:[&str;6]=["confirmed","pending_review","existing_lock","conflict","withheld","different_structure"];
fn blank(rid:&str,sid:&str,state:&str,reason:&str)->V{json!({"format":FORMAT,"root_id":rid,"session_id":sid,"state":state,"reason":reason,"items":[],"pending_count":0,"automatic_relation_write":false,"actual_t3_precedence_engine":false})}
// Every entry retains the exact rule, original raw proof and per-source state.
// Matching is by exact child path and physical proof; aliases never establish
// ownership. Conflicting parents, facts, or missing proof cannot be an action.
pub fn merge(rid:&str,sid:&str,revision:i64,rule_state:&V,projections:Vec<V>)->V{
 let res=(||->R<V>{
  let rules=rule_state["personal_advice_v103"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_RULES).ok_or_else(||err("rule_set"))?;
  if projections.len()!=rules.len()||rule_state["hash"].as_str().is_none_or(|v|v.len()!=64){return Err(err("rule_set"))}
  let mut summary=vec![];let mut total_bytes=0usize;let mut all=0usize;let mut eligible=0;let mut unavailable=0;let mut samples=0usize;
  let mut by_path=BTreeMap::<String,Vec<(V,V)>>::new();
  let mut physical=BTreeMap::<String,BTreeSet<String>>::new();
  for (record,r) in projections.iter().zip(rules){
   if record["rule"]!=*r{return Err(err("rule_id"))}
   let p=&record["projection"];total_bytes=total_bytes.saturating_add(record.to_string().len());if total_bytes>MAX_RAW{return Err(err("budget"))}
   if p["root_id"]!=rid||p["session_id"]!=sid||p["automatic_relation_write"]!=false||p["actual_t3_precedence_engine"]!=false{return Err(err("projection"))}
   let in_scope=r["root_id"]==rid;let state=p["state"].as_str().ok_or_else(||err("projection"))?;
   if in_scope{eligible+=1;if state!="complete"{unavailable+=1;}}
   else if state!="out_of_scope"{return Err(err("projection scope"))}
   summary.push(json!({"rule_id":r["id"],"pack_id":r["pack_id"],"manifest_sha256":r["manifest_sha256"],"activation_sha256":r["activation_sha256"],"in_selected_scope":in_scope,"state":state,"reason":p["reason"],"source_samples":p["source_samples"]}));
   if state!="complete"{if p["items"]!=json!([])||p["pending_count"]!=0{return Err(err("unavailable proof"))}continue}
   if !in_scope||p["active_receipt"]!=*r||p["publication_revision"]!=revision{return Err(err("stale projection"))}
   samples=samples.checked_add(p["source_samples"].as_u64().filter(|x|*x<=8).ok_or_else(||err("samples"))? as usize).ok_or_else(||err("budget"))?;
   let items=p["items"].as_array().filter(|a|a.len()<=64).ok_or_else(||err("items"))?;
   all=all.saturating_add(items.len());if all>MAX_ITEMS{return Err(err("items"))}
   for x in items{
    let parent=x["parent_path"].as_str().filter(|v|rel(v)).ok_or_else(||err("parent"))?;
    let child=x["child_path"].as_str().filter(|v|rel(v)&&*v!=".").ok_or_else(||err("child"))?;
    if !(parent=="."||child.strip_prefix(parent).is_some_and(|s|s.starts_with('/')))||x["ownership_inferred"]!=false||x["source_type"]!="personal"||!x["state"].as_str().is_some_and(|s|STATES.contains(&s)){return Err(err("shape"))}
    if x["state"]=="pending_review"{
     let proof=&x["proof"];if !proof["child_identity"].is_object()||!proof["parent_identity"].is_object(){return Err(err("identity"))}
     physical.entry(proof["child_identity"].to_string()).or_default().insert(child.to_owned());
    }
    by_path.entry(child.to_owned()).or_default().push((r.clone(),x.clone()));
   }
  }
  let state=if eligible==0{"out_of_scope"}else if unavailable>0{"unavailable"}else{"complete"};
  let why=if eligible==0{"different_selected_root"}else if unavailable>0{"one_or_more_rules_unavailable"}else{"current_complete_personal_advice"};
  let aliases=physical.values().filter(|paths|paths.len()>1).flatten().cloned().collect::<BTreeSet<_>>();
  let mut counts:BTreeMap<String,usize>=STATES.iter().map(|s|(s.to_string(),0)).collect();let mut out=vec![];
  if state=="complete"{
   for(child,mut group)in by_path{
    group.sort_by(|(r,x),(s,y)|record_order(r,s).then(x["parent_path"].as_str().cmp(&y["parent_path"].as_str())));
    let pending=group.iter().filter(|(_,x)|x["state"]=="pending_review").map(|(_,x)|x).collect::<Vec<_>>();
    let confirmed=group.iter().filter(|(_,x)|x["state"]=="confirmed").map(|(_,x)|x).collect::<Vec<_>>();
    let parents=group.iter().filter(|(_,x)|x["state"]!="different_structure").map(|(_,x)|x["parent_path"].as_str().unwrap_or("")).collect::<BTreeSet<_>>();
    let mutual=parents.len()>1&&(pending.len()+confirmed.len()>0);
    let different_proof=pending.first().is_some_and(|first|pending.iter().any(|x|x["proof"]["parent_identity"]!=first["proof"]["parent_identity"]||x["proof"]["child_identity"]!=first["proof"]["child_identity"]));
    let choose_state=if group.iter().any(|(_,x)|x["state"]=="existing_lock"){"existing_lock"}else if mutual||different_proof||aliases.contains(&child)||group.iter().any(|(_,x)|x["state"]=="conflict"){"conflict"}else if group.iter().any(|(_,x)|x["state"]=="withheld"){"withheld"}else if !confirmed.is_empty(){"confirmed"}else if !pending.is_empty(){"pending_review"}else{"different_structure"};
    let selected=group.iter().find(|(_,x)|x["state"]==choose_state).unwrap_or(&group[0]);
    let why=if mutual||different_proof{"competing_personal_rule_parents"}else if aliases.contains(&child){"shared_or_unverified_link_count"}else{selected.1["reason"].as_str().unwrap_or("current_scope_or_source_evidence_unavailable")};
    let parent=if choose_state=="pending_review"{pending[0]["parent_path"].clone()}else{selected.1["parent_path"].clone()};
    let sources=group.iter().map(|(r,x)|json!({"rule_id":r["id"],"pack_id":r["pack_id"],"manifest_sha256":r["manifest_sha256"],"activation_sha256":r["activation_sha256"],"state":x["state"],"parent_path":x["parent_path"],"reason":x["reason"]})).collect::<Vec<_>>();
    *counts.get_mut(choose_state).ok_or_else(||err("state"))?+=1;
    out.push(json!({"child_path":child,"parent_path":parent,"state":choose_state,"reason":why,"sources":sources,"source_type":"personal","ownership_inferred":false}));
   }
  }
  let mut v=json!({"format":FORMAT,"root_id":rid,"session_id":sid,"publication_revision":revision,"active_receipt":rules,"rule_snapshot_hash":rule_state["hash"],"approval_set_v103":rule_state["approval_set_v103"],"rule_projections":projections,"rule_summary":summary,"state":state,"reason":why,"items":out,"counts":counts,"pending_count":counts["pending_review"],"source_samples":samples,"eligible_rules":eligible,"withheld_rules":unavailable,"automatic_relation_write":false,"actual_t3_precedence_engine":false});
  v["receipt_digest"]=json!(hash(&v.to_string()));if v.to_string().len()>MAX_RAW{return Err(err("budget"))}Ok(v)
 })();res.unwrap_or_else(|_|blank(rid,sid,"unavailable","personal_set_evidence_over_budget_or_invalid"))
}
fn record_order(a:&V,b:&V)->std::cmp::Ordering{(a["pack_id"].as_str(),a["version"].as_str(),a["id"].as_str()).cmp(&(b["pack_id"].as_str(),b["version"].as_str(),b["id"].as_str()))}
#[cfg(test)]mod tests{use super::*;
 fn receipt(id:&str)->V{json!({"id":id,"pack_id":id,"version":"1","root_id":"r","manifest_sha256":"h","activation_sha256":"a"})}
 fn row(parent:&str,child:&str,state:&str,child_id:&str)->V{json!({"parent_path":parent,"child_path":child,"state":state,"reason":"unit_evidence","source_type":"personal","ownership_inferred":false,"proof":if state=="pending_review"{json!({"parent_identity":{"id":parent},"child_identity":{"id":child_id}})}else{V::Null}})}
 fn run(x:V,y:V)->V{let a=receipt("a");let b=receipt("b");let projection=|r:&V,i:V|json!({"root_id":"r","session_id":"s","state":"complete","active_receipt":r,"publication_revision":3,"items":[i],"pending_count":1,"source_samples":2,"automatic_relation_write":false,"actual_t3_precedence_engine":false});let rs=vec![json!({"rule":a,"projection":projection(&a,x)}),json!({"rule":b,"projection":projection(&b,y)})];merge("r","s",3,&json!({"personal_advice_v103":[a,b],"hash":"a".repeat(64)}),rs)}
 #[test]fn duplicate_sources(){let v=run(row("a","a/b/x","pending_review","c"),row("a","a/b/x","pending_review","c"));assert_eq!(v["pending_count"],1);assert_eq!(v["items"][0]["sources"].as_array().unwrap().len(),2)}
 #[test]fn incompatible_parents_conflict(){let v=run(row("a","a/b/x","pending_review","c"),row("a/b","a/b/x","pending_review","c"));assert_eq!(v["pending_count"],0);assert_eq!(v["items"][0]["state"],"conflict");assert_eq!(v["items"][0]["sources"].as_array().unwrap().len(),2)}
 #[test]fn locks_and_aliases(){let v=run(row("a","a/b/x","pending_review","c"),row("a","a/b/x","existing_lock","c"));assert_eq!(v["items"][0]["state"],"existing_lock");assert_eq!(v["pending_count"],0);let v=run(row("a","a/b/x","pending_review","same"),row("b","b/x","pending_review","same"));assert_eq!(v["counts"]["conflict"],2);assert_eq!(v["pending_count"],0)}
}

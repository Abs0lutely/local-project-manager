//! Read-only before/after comparison on one immutable observed snapshot.
use super::*;
#[derive(Serialize,PartialEq)]
struct View<'a>{kind:&'a str,delivery:&'a str,purpose:&'a str,confidence:f64,protected:bool,resource_hints:Vec<(&'a str,&'a str)>,owner:Option<&'a str>,tier:&'a str,roles:Vec<(&'a str,&'a str,bool)>}
fn view(c:&Candidate)->View<'_>{View{kind:&c.kind,delivery:&c.delivery_form,purpose:&c.primary_purpose,confidence:c.confidence,protected:c.protected,resource_hints:c.extraction_resource_hints.iter().map(|h|(h.path.as_str(),h.resource_type)).collect(),owner:c.owner.as_deref(),tier:c.tier,roles:c.entries.iter().map(|e|(e.path.as_str(),e.role,e.requires_review)).collect()}}
fn mains(o:&Output)->usize{o.candidates.iter().filter(|c|c.owner.is_none()&&c.tier=="auto_recommended").count()}
pub fn simulate(i:&Input,before:&Rules,after:&Rules)->Result<Value>{
 let a=recognize(i,before)?;let b=recognize(i,after)?;
 let budget_incomplete=a.candidates.iter().chain(&b.candidates).any(|c|matches!(c.reason,"condition_budget_exceeded"|"rule_extraction_incomplete"));
 let aa:BTreeMap<_,_>=a.candidates.iter().map(|c|(&c.path,c)).collect();let bb:BTreeMap<_,_>=b.candidates.iter().map(|c|(&c.path,c)).collect();
 let paths:BTreeSet<_>=aa.keys().chain(bb.keys()).copied().collect();
 let mut diff=vec![];let mut protected=vec![];let mut stale=vec![];
 for p in paths{let old=aa.get(p).map(|v|view(v));let new=bb.get(p).map(|v|view(v));if old!=new{
   diff.push(serde_json::json!({"path":p,"before":old,"after":new}));}
   if bb.get(p).is_some_and(|c|c.override_retained){protected.push(p)}else if bb.get(p).is_some_and(|c|c.reason=="manual_identity_changed_or_unverified"){stale.push(p)}
 }
 Ok(serde_json::json!({"schema_version":"1.0","budget_incomplete":budget_incomplete,"read_only":true,"applied":false,
  "recommended_top_level_before":mains(&a),"recommended_top_level_after":mains(&b),
  "recommended_top_level_delta":mains(&b) as i64-mains(&a) as i64,"changed":diff,
  "relationship_added":b.relations.difference(&a.relations).collect::<Vec<_>>(),
  "relationship_removed":a.relations.difference(&b.relations).collect::<Vec<_>>(),
  "protected_manual":protected,"manual_identity_changed":stale}))
}

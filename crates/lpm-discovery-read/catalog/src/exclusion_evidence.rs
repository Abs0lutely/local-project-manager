//! Local-only R09/R15 evidence. No traversal, launches, or asynchronous mutation.
//! The stored relative label must be stripped by default in read APIs.
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::collections::BTreeSet;
const MAX_EVENTS:usize=2048;
const MAX_BYTES:usize=512*1024;
const MAX_LABEL:usize=2048;

fn token(v:&str)->bool{!v.is_empty()&&v.len()<=120&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn label(v:&str)->bool{v.len()<=MAX_LABEL&&crate::rel(v)}
/// Explicit planned protection and default structural exclusions are known
/// scope, not access failures. External uncertainty and an omitted user
/// subtree are noncomparable to a complete baseline.
pub fn filesystem_baseline_complete(rows:&[Value])->bool{
 rows.iter().all(|r|match (r["status"].as_str(),r["reason"].as_str()){
    (Some("completed"),_)=>true,
    (Some("excluded"),Some("git_objects_not_traversed"|"dependency_or_build_boundary"|"protected_application_directory"))=>true,
    _=>false,
 })
}
fn origin(status:&str,reason:&str,marker:Option<&str>)->Option<(&'static str,&'static str)>{
 Some(match (status,reason){
    ("excluded","explicit_user_exclusion") if marker==Some("system.scope.partitioned_selected_child")=>
        ("scanner_policy","system.scope.partitioned_selected_child"),
    ("excluded","explicit_user_exclusion")=>("user_scope","user.scope.exclude_path"),
    ("excluded","protected_application_directory")=>("scanner_policy","system.scope.protect_catalog"),
    ("excluded","git_objects_not_traversed")=>("scanner_policy","builtin.git_internal_directory"),
    ("excluded","dependency_or_build_boundary")=>("scanner_policy","builtin.generated_or_dependency_boundary"),
    ("skipped","symlink_or_reparse")=>("scanner_policy","system.scope.do_not_follow_links"),
    ("depth_limited","configured_depth")=>("user_scope","user.scope.configured_depth"),
    ("skipped","observation_limit"|"observation_control_stopped"|"scan_budget_exhausted"|"root_entry_budget_reached"|"batch_entry_budget_reached"|"root_time_budget_reached")=>("scan_control","system.scan.bounded_observation"),
    ("canceled","explicit_cancel"|"user_cancel_before_publish")=>("scan_control","user.scan.cancel"),
    ("failed","scan_control_unavailable")=>("scan_control","system.scan.control_unavailable"),
    ("failed","permission_denied")=>("filesystem","system.fs.permission_denied"),
    ("offline","missing"|"offline_or_nonlocal"|"scope_not_available"|"scope_volume_offline")=>("filesystem","system.fs.scope_unavailable"),
    ("failed","scope_not_available"|"io"|"missing"|"offline_or_nonlocal"|"entry_changed"|"unsafe_path"|"unsupported_platform")=>
        ("filesystem","system.fs.observation_failed"),
    ("failed","recognition_projection_unavailable")=>("scan_control","system.scan.recognition_unavailable"),
    ("skipped","unrepresentable_child_name"|"unrepresentable_child_path"|"not_a_regular_entry"|"entry_changed")=>
        ("scanner_policy","system.scope.representable_regular_entries"),
    ("skipped"|"failed","cross_mount_scope"|"protected_catalog_alias"|"scope_identity_changed")=>
        ("scanner_policy","system.scope.physical_boundary"),
    ("failed","symlink_or_reparse")=>("scanner_policy","system.scope.do_not_follow_links"),
    _=>return None,
 })
}
fn private_id(nonce:&str,p:&str)->String{
 let mut h=Sha256::new();h.update(b"pandian.exclusion-evidence.v1\0");h.update(nonce.as_bytes());
 h.update((p.len() as u64).to_be_bytes());h.update(p.as_bytes());format!("{:x}",h.finalize())
}
fn receipt(state:&str,total:usize,events:Vec<Value>)->Value{
 json!({"version":1,"state":state,"total_events":total,"withheld":total.saturating_sub(events.len()),"events":events})
}
pub fn project(rec:&Value,coverage:&[Value],scan_status:&str,can_stage:bool)->Value{
 let Some(nonce)=rec.get("exclusion_nonce_v1")else{return Value::Null};
 let rules=rec["exclusions"].as_array();
 let fs_count=coverage.iter().filter(|v|v["status"]!="completed").count();
 let total=fs_count.saturating_add(rules.map_or(0,Vec::len));
 let Some(nonce)=nonce.as_str().filter(|v|v.len()==32&&v.bytes().all(|b|b.is_ascii_hexdigit()))else{
    return receipt("unavailable",total,vec![]);
 };
 let actual=rec["exclusion_observed_paths_v1"].as_array().into_iter().flatten().take(MAX_EVENTS)
   .filter_map(Value::as_str).filter(|p|label(p)).collect::<BTreeSet<_>>();
 let mut events=Vec::new();let mut seen=BTreeSet::new();let mut bytes=0usize;
 let mut emit=|path:&str,source:&str,status:&str,reason:&str,rule:&str|{
    if events.len()>=MAX_EVENTS||bytes>=MAX_BYTES||!label(path)||!token(reason)||!token(rule){return;}
    let e=json!({"path_id":private_id(nonce,path),"relative_path":path,"source":source,"status":status,"reason":reason,"rule_id":rule});
    let size=e.to_string().len().saturating_add(1);
    if bytes.saturating_add(size)>MAX_BYTES{return;}
    if !seen.insert((path.to_owned(),source.to_owned(),status.to_owned(),reason.to_owned(),rule.to_owned())){return;}
    bytes+=size;events.push(e);
 };
 for c in coverage.iter().filter(|v|v["status"]!="completed"){
    let (Some(path),Some(status),Some(reason))=(c["path"].as_str(),c["status"].as_str(),c["reason"].as_str())else{continue};
    if let Some((source,rule))=origin(status,reason,c["rule_id"].as_str()){emit(path,source,status,reason,rule);}
 }
 if can_stage&&scan_status=="completed"{
   for x in rules.into_iter().flatten(){
    let (Some(path),Some(reason),Some(rule))=(x["path"].as_str(),x["reason"].as_str(),x["rule_id"].as_str())else{continue};
    if !actual.contains(path){continue}
    if matches!(reason,"npm_temporary_execution_directory"|"git_internal_directory"|"environment_not_main"|
        "generated_or_dependency_directory"|"configuration_without_project_evidence"|"no_positive_rule")
        &&rule!=format!("builtin.{reason}"){continue}
    emit(path,"recognizer","excluded_log",reason,rule);
   }
 }
 let state=if scan_status=="completed"&&rules.is_some()&&events.len()==total{"complete"}else if events.is_empty()&&total==0{"unavailable"}else{"partial"};
 receipt(state,total,events)
}

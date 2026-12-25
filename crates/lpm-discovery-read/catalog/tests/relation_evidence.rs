use pandian_native_catalog_bridge::{publish,publish_cancellable,synthetic_memory_catalog,Scope};
use pandian_native_catalog_bridge::relation_evidence::{receipt,MAX_EDGES};
use rusqlite::Connection;
use serde_json::{json,Value};
const HASH:&str="0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn scope()->Scope<'static>{
 Scope{root_id:"relation-root",canonical_root:"D:/Synthetic",volume_id:"vol",depth:6,resource_tier:"balanced",rule_hash:HASH}
}
fn cov(p:&str,status:&str)->Value{json!({"path":p,"status":status,"reason":"synthetic_coverage"})}
fn id(file:&str)->Value{json!({"volume_id":"vol","file_id":file})}
fn edge(f:&str,t:&str,k:&str,fi:&str,ti:&str)->Value{
 json!({"from":f,"to":t,"kind":k,"from_identity":id(fi),"to_identity":id(ti),"SENTINEL":"excluded"})
}
fn fixture(rows:Vec<Value>)->Value{
 let engine=rows.iter().map(|e|json!({"from":e["from"],"to":e["to"],"kind":e["kind"]})).collect::<Vec<_>>();
 let mut witness=std::collections::BTreeMap::new();
 for e in &rows {witness.insert(e["from"].as_str().unwrap(),e["from_identity"].clone());witness.insert(e["to"].as_str().unwrap(),e["to_identity"].clone());}
 let witness=witness.into_iter().map(|(p,v)|json!({"path":p,"identity":v,"SENTINEL":"excluded"})).collect::<Vec<_>>();
 json!({"candidates":[],"relations":engine,"relation_evidence_v1":receipt("complete",rows.len(),rows),"relation_observations_v1":witness})
}
fn saved(c:&Connection,s:&str)->Value{
 let raw:String=c.query_row("SELECT summary_json FROM scan_sessions WHERE id=?",[s],|r|r.get(0)).unwrap();
 assert!(!raw.contains("SENTINEL"));
 serde_json::from_str::<Value>(&raw).unwrap()["relation_evidence_v1"].clone()
}
#[test]
fn same_round_components_and_shared_reference_survive_without_candidates_or_new_assets(){
 let mut c=synthetic_memory_catalog().unwrap();
 let r=fixture(vec![edge("Application/support.exe","Application","bundled_component","code","app"),
     edge("Application","Shared/model.gguf","uses_resource","app","model"),
     edge("Library","Shared/model.gguf","uses_resource","lib","model")]);
 publish(&mut c,scope(),"relations","completed",&[cov(".","completed"),cov("Application","completed"),cov("Shared","completed"),cov("Library","completed")],&r,1).unwrap();
 let q=saved(&c,"relations");assert_eq!(q["state"],"complete");assert_eq!(q["edges"].as_array().unwrap().len(),3);
 assert_eq!(q["edges"][1]["kind"],"uses_resource");assert_eq!(q["withheld"],0);
 for table in ["assets","deployments","discovery_candidates"]{
    let n:i64=c.query_row(&format!("SELECT count(*) FROM {table}"),[],|row|row.get(0)).unwrap();assert_eq!(n,0);
 }
}
#[test]
fn independent_guards_withhold_changed_identity_and_out_of_scope_or_unobserved_edges(){
 let mut c=synthetic_memory_catalog().unwrap();
 let mut r=fixture(vec![edge("Good/replace.exe","Good","bundled_component","old","app"),
   edge("Good/alias.exe","Good","bundled_component","app","app"),
   edge("Blocked/payload.exe","Good","uses_resource","payload","app"),
   edge("../outside","Good","uses_resource","outside","app"),
   edge("Good/fake.exe","Good","bundled_component","fake","app"),
   edge("Good/cross.exe","Good","bundled_component","cross","app")]);
 r["relations"].as_array_mut().unwrap()[4]["from"]=json!("Good/other.exe");
 let w=r["relation_observations_v1"].as_array_mut().unwrap();
 w.iter_mut().find(|o|o["path"]=="Good/replace.exe").unwrap()["identity"]=id("new");
 w.iter_mut().find(|o|o["path"]=="Good/cross.exe").unwrap()["identity"]["volume_id"]=json!("other_volume");
 publish(&mut c,scope(),"partial","completed",&[cov(".","completed"),cov("Good","completed"),cov("Blocked","offline")],&r,1).unwrap();
 let q=saved(&c,"partial");assert_eq!(q["state"],"partial");assert_eq!(q["withheld"],6);assert_eq!(q["edges"],json!([]));
}
#[test]
fn healthy_sibling_receipt_cancel_and_legacy_unknown_preserve_prior_round(){
 let mut c=synthetic_memory_catalog().unwrap();
 publish(&mut c,scope(),"legacy","completed",&[cov(".","completed")],&json!({"candidates":[]}),1).unwrap();
 assert!(saved(&c,"legacy").is_null());
 let r=fixture(vec![edge("Healthy/a","Healthy","bundled_component","a","healthy"),
   edge("Healthy","Blocked/model.gguf","uses_resource","healthy","model")]);
 let cov=[cov(".","completed"),cov("Healthy","completed"),cov("Blocked","failed")];
 publish(&mut c,scope(),"siblings","completed",&cov,&r,2).unwrap();
 let q=saved(&c,"siblings");assert_eq!(q["state"],"partial");assert_eq!(q["withheld"],1);assert_eq!(q["edges"][0]["from"],"Healthy/a");
 c.execute("INSERT INTO tasks(id,task_type,status,cancel_requested,started_at) VALUES('batch','scan','canceling',1,datetime('now'))",[]).unwrap();
 publish_cancellable(&mut c,scope(),"cut","completed",&cov,&r,3,"batch").unwrap();
 assert_eq!(saved(&c,"cut")["state"],"unavailable");assert_eq!(saved(&c,"cut")["edges"],json!([]));
 assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots",[],|r|r.get::<_,String>(0)).unwrap(),"legacy");
 assert_eq!(saved(&c,"siblings"),q);
}
#[test]
fn excess_dto_is_withheld_and_unrecognized_same_directory_is_zero(){
 let mut c=synthetic_memory_catalog().unwrap();
 let r=fixture(vec![edge("Healthy/a","Healthy","bundled_component","a","healthy");MAX_EDGES+1]);
 publish(&mut c,scope(),"over","completed",&[cov(".","completed"),cov("Healthy","completed")],&r,1).unwrap();
 let q=saved(&c,"over");assert_eq!(q["state"],"partial");assert_eq!(q["withheld"],MAX_EDGES+1);
 let r=fixture(vec![]);
 publish(&mut c,scope(),"unrelated","completed",&[cov(".","completed")],&r,2).unwrap();
 assert_eq!(saved(&c,"unrelated")["state"],"complete");assert_eq!(saved(&c,"unrelated")["total_recognized"],0);
}

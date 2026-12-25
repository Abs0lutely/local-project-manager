use pandian_native_catalog_bridge::{exclusion_evidence::{project,filesystem_baseline_complete},publish,publish_cancellable,synthetic_memory_catalog,Scope};
use serde_json::{json,Value};
const NONCE:&str="0123456789abcdef0123456789abcdef";
const HASH:&str="0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn cv(path:&str,status:&str,reason:&str)->Value{json!({"path":path,"status":status,"reason":reason})}
fn data()->Value{json!({"candidates":[],"exclusions":[],"exclusion_nonce_v1":NONCE,"exclusion_observed_paths_v1":[]})}
fn scope()->Scope<'static>{Scope{root_id:"fixture",canonical_root:"X:/AnonymousScope",volume_id:"testvol",depth:9,resource_tier:"balanced",rule_hash:HASH}}
fn material(c:&rusqlite::Connection,s:&str)->Value{
 let v:String=c.query_row("SELECT summary_json FROM scan_sessions WHERE id=?",[s],|r|r.get(0)).unwrap();
 assert!(!v.contains(NONCE));
 serde_json::from_str::<Value>(&v).unwrap()["exclusion_evidence_v1"].clone()
}
#[test]
fn recognizer_event_requires_real_observation_and_actual_rule_and_keeps_sibling_distinct(){
 let path="npm/_npx/同 名 work";let mut d=data();
 d["exclusions"]=json!([{"path":path,"reason":"npm_temporary_execution_directory","rule_id":"builtin.npm_temporary_execution_directory"},
   {"path":"work","reason":"npm_temporary_execution_directory","rule_id":"builtin.unsupported"},
   {"path":"NotObserved","reason":"npm_temporary_execution_directory","rule_id":"builtin.npm_temporary_execution_directory"}]);
 d["exclusion_observed_paths_v1"]=json!([path,"work"]);
 let r=project(&d,&[cv(".","completed","directory_enumeration_finished")],"completed",true);
 assert_eq!(r["total_events"],3);assert_eq!(r["withheld"],2);
 let one=&r["events"][0];
 assert_eq!(one["relative_path"],path);assert_eq!(one["rule_id"],"builtin.npm_temporary_execution_directory");
 assert_eq!(one["path_id"].as_str().unwrap().len(),64);
 assert!(!r.to_string().contains(NONCE));
 d["exclusion_nonce_v1"]=json!("abcdef0123456789abcdef0123456789");
 assert_ne!(r["events"][0]["path_id"],project(&d,&[],"completed",true)["events"][0]["path_id"]);
}
#[test]
fn transaction_retains_baseline_on_user_exclusion_link_failure_offline_and_cancel(){
 let mut c=synthetic_memory_catalog().unwrap();let r=data();
 let done=[cv(".","completed","directory_enumeration_finished")];
 publish(&mut c,scope(),"good","completed",&done,&r,1).unwrap();
 let partial=[done[0].clone(),cv("UserChoice","excluded","explicit_user_exclusion"),
     cv("Loop","skipped","symlink_or_reparse"),cv("Denied","failed","permission_denied")];
 let cut=publish(&mut c,scope(),"partial","completed",&partial,&r,2).unwrap();
 assert_eq!(cut["baseline_advanced"],false);
 let exclusions=material(&c,"partial");
 assert_eq!(exclusions["events"][0]["source"],"user_scope");assert_eq!(exclusions["events"][1]["rule_id"],"system.scope.do_not_follow_links");
 assert_eq!(exclusions["events"][2]["reason"],"permission_denied");
 publish(&mut c,scope(),"offline","offline",&[cv(".","offline","scope_volume_offline")],&r,3).unwrap();
 assert_eq!(material(&c,"offline")["events"][0]["status"],"offline");
 c.execute("INSERT INTO tasks(id,task_type,status,cancel_requested,started_at) VALUES('job','scan','canceling',1,'now')",[]).unwrap();
 publish_cancellable(&mut c,scope(),"canceled","completed",&done,&r,4,"job").unwrap();
 assert_eq!(material(&c,"canceled")["events"][0]["rule_id"],"user.scan.cancel");
 assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots",[],|r|r.get::<_,String>(0)).unwrap(),"good");
 assert_eq!(c.query_row("SELECT COUNT(*) FROM assets",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}
#[test]
fn policy_exclusions_can_still_be_a_scan_baseline_but_explicit_user_omissions_cannot(){
 assert!(filesystem_baseline_complete(&[cv(".","completed","directory_finished"),cv("App/.git","excluded","git_objects_not_traversed")]));
 assert!(!filesystem_baseline_complete(&[cv(".","completed","directory_finished"),cv("private","excluded","explicit_user_exclusion")]));
 let mut partition=cv("Nested","excluded","explicit_user_exclusion");
 partition["rule_id"]=json!("system.scope.partitioned_selected_child");
 assert_eq!(project(&data(),&[partition],"completed",true)["events"][0]["source"],"scanner_policy");
}
#[test]
fn bounds_withheld_and_legacy_unknown(){
 let synthetic=(0..2100).map(|n|cv(&format!("loc-{n}"),"skipped","symlink_or_reparse")).collect::<Vec<_>>();
 let r=project(&data(),&synthetic,"completed",true);
 assert_eq!(r["total_events"],2100);assert!(r["withheld"].as_u64().unwrap()>0);assert_eq!(r["state"],"partial");
 assert!(project(&json!({"candidates":[]}),&synthetic,"completed",true).is_null());
}
#[test]
fn compatibility_history_keeps_same_prior_baseline_when_native_rules_omit_user_branch(){
 use pandian_native_catalog_bridge::{init_combined,ingest_combined};
 let mut c=rusqlite::Connection::open_in_memory().unwrap();
 init_combined(&mut c).unwrap();
 let mut r=data();r["schema_version"]=json!("1.0");
 let scan=json!({"schema_version":"1.0","run":{"status":"completed"},"coverage":[cv(".","completed","directory_finished")],
   "observations":[{"path":".","kind":"directory","identity":{"volume_id":"testvol","file_id":"root-file"}}]});
 ingest_combined(&mut c,scope(),"prior",&scan,&r,1).unwrap();
 let mut partial=scan.clone();partial["coverage"].as_array_mut().unwrap().push(cv("Skip","excluded","explicit_user_exclusion"));
 let res=ingest_combined(&mut c,scope(),"current",&partial,&r,2).unwrap();
 assert_eq!(res["native"]["baseline_advanced"],false);
 assert_eq!(res["history"]["advanced"],false);assert_eq!(res["history"]["reason"],"run_not_completely_observed");
 assert_eq!(pandian_history_lab::view(&c,"fixture").unwrap()["baseline_seq"],1);
}

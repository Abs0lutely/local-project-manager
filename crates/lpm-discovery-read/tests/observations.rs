use pandian_discovery_panel_read::{join_observations_local,query};
use pandian_native_catalog_bridge::{observation_witness,publish,publish_cancellable,synthetic_memory_catalog,Scope};
use rusqlite::Connection;
use serde_json::{json,Value};

const RULE:&str="0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NONCE:&str="deadfeed0123456789abcdef01234567";
const ROOT:&str="R:/PLANTED_ROOT";
fn scope()->Scope<'static>{Scope{root_id:"test-root",canonical_root:ROOT,volume_id:"V-LOCAL",depth:6,resource_tier:"balanced",rule_hash:RULE}}
fn cov(p:&str,status:&str,reason:&str)->Value{json!({"path":p,"status":status,"reason":reason})}
fn id(file:&str)->Value{json!({"volume_id":"V-LOCAL","file_id":file})}
fn item(p:&str,k:&str,identity:Value)->Value{json!({"path":p,"kind":k,"identity":identity,"text":"PLANTED_BODY"})}
fn scan_rows()->Vec<Value>{vec![item(".","directory",id("ROOT_ID")),item("Projects","directory",id("P_ID")),
  item("Projects/PLANTED_APP.exe","file",id("PLANTED_ID")),item("Peers","directory",id("PEERS_ID")),
  item("Peers/PLANTED_ALIAS.exe","file",id("PLANTED_ID")),item("Deep","directory",Value::Null)]}
fn doc(items:Vec<Value>,complete:bool)->Value{
 let snap=json!({"run":{"status":"completed","incomplete":!complete},"observations":items});
 json!({"candidates":[],"observation_witness_input_v53":observation_witness::build(&snap,NONCE)})
}
fn call(db:&Connection,s:&str,list:Vec<Value>)->Value{
 join_observations_local(db,&json!({"session_id":s,"root_id":"test-root","targets":list})).unwrap()
}
fn exact(p:&str,f:&str)->Value{json!({"relative_path":p,"volume_id":"V-LOCAL","file_id":f})}
fn assert_private(v:&Value){
 let flat=v.to_string();
 for forbidden in ["PLANTED","V-LOCAL","ROOT_ID","relative_path","file_id","volume_id",NONCE]{
    assert!(!flat.contains(forbidden),"{forbidden}");
 }
}
#[test]
fn anonymous_page_and_exact_local_join_share_keys_but_never_split_link_alias_as_different_physics(){
 let mut c=synthetic_memory_catalog().unwrap();
 let coverage=[cov(".","completed","directory_finished"),cov("Projects","completed","directory_finished"),cov("Peers","completed","directory_finished"),cov("Deep","depth_limited","configured_depth")];
 publish(&mut c,scope(),"current","completed",&coverage,&doc(scan_rows(),false),1).unwrap();
 let q=|page|query(&c,json!({"method":"discovery.observations","params":{"session_id":"current","root_id":"test-root","page":page,"page_size":2}})).unwrap()["data"].clone();
 let page1=q(1);let page2=q(2);assert_eq!(page1["next_page"],2);assert_ne!(page1["items"][0]["path_ref"],page2["items"][0]["path_ref"]);
 assert_private(&page1);
 let joined=call(&c,"current",vec![exact("Projects/PLANTED_APP.exe","PLANTED_ID"),exact("Peers/PLANTED_ALIAS.exe","PLANTED_ID"),
    exact("Projects/PLANTED_APP.exe","different"),json!({"relative_path":"Deep"}),json!({"relative_path":"Projects/missing.exe"}),json!({"relative_path":"Deep/missing.exe"})]);
 assert_private(&joined);
 assert_eq!(joined["items"][0]["status"],"exact_identity_observed");
 assert_eq!(joined["items"][1]["physical_ref"],joined["items"][0]["physical_ref"]);
 assert_ne!(joined["items"][1]["path_ref"],joined["items"][0]["path_ref"]);
 assert_eq!(joined["items"][2]["status"],"path_observed_identity_differs");
 assert_eq!(joined["items"][3]["status"],"path_observed_without_verified_identity");
 assert_eq!(joined["items"][4]["status"],"not_observed_in_snapshot");
 assert_eq!(joined["items"][5]["status"],"unknown_in_incomplete_witness");
 assert_eq!(joined["items"][5]["coverage_hint"],"depth_limit_in_this_branch");
 let s:String=c.query_row("SELECT json_extract(summary_json,'$.observation_witness_v53') FROM scan_sessions WHERE id='current'",[],|r|r.get(0)).unwrap();
 for bad in ["PLANTED","V-LOCAL","ROOT_ID"]{assert!(!s.contains(bad))}
 let b:i64=c.query_row("SELECT count(*) FROM discovery_candidates",[],|r|r.get(0)).unwrap();assert_eq!(b,0);
}
#[test]
fn legacy_unknown_and_partial_cancel_keep_older_baseline_separate(){
 let mut c=synthetic_memory_catalog().unwrap();
 let coverage=[cov(".","completed","directory_finished"),cov("Projects","completed","directory_finished")];
 publish(&mut c,scope(),"old","completed",&coverage,&json!({"candidates":[]}),1).unwrap();
 assert_eq!(call(&c,"old",vec![exact("Projects/PLANTED_APP.exe","PLANTED_ID")])["items"][0]["status"],"historical_not_recorded");
 let snap=json!({"run":{"status":"limited","incomplete":true},"observations":[],
    "partial_observation_footprint_v53":{"observed_total":10,"items":scan_rows()}});
 let r=json!({"candidates":[],"observation_witness_input_v53":observation_witness::build(&snap,NONCE)});
 c.execute("INSERT INTO tasks(id,task_type,status,cancel_requested,started_at) VALUES('job','scan','canceling',1,'today')",[]).unwrap();
 let receipt=publish_cancellable(&mut c,scope(),"interrupted","limited",&coverage,&r,2,"job").unwrap();
 assert_eq!(receipt["baseline_advanced"],false);
 let v=call(&c,"interrupted",vec![exact("Projects/PLANTED_APP.exe","PLANTED_ID"),exact("Projects/unknown.exe","unseen")]);
 assert_eq!(v["scan_outcome"],"canceled");assert_eq!(v["withheld"],4);
 assert_eq!(v["items"][0]["status"],"exact_identity_observed");
 assert_eq!(v["items"][1]["status"],"unknown_in_incomplete_witness");
 assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots WHERE id='test-root'",[],|r|r.get::<_,String>(0)).unwrap(),"old");
 assert!(query(&c,json!({"method":"discovery.observations_join_local","params":{"session_id":"old","root_id":"test-root","targets":[exact("Projects/PLANTED_APP.exe","PLANTED_ID")]}})).is_err());
}
#[test]
fn global_limit_has_no_per_path_claim_and_a_real_local_exclusion_is_reported(){
 let mut c=synthetic_memory_catalog().unwrap();
 let coverage=[cov(".","skipped","observation_limit"),cov("Private","excluded","explicit_user_exclusion")];
 let snap=json!({"run":{"status":"limited","incomplete":true},"observations":[],
    "partial_observation_footprint_v53":{"observed_total":6,"items":scan_rows()}});
 let rec=json!({"candidates":[],"observation_witness_input_v53":observation_witness::build(&snap,NONCE)});
 publish(&mut c,scope(),"limited","limited",&coverage,&rec,1).unwrap();
 let r=call(&c,"limited",vec![exact("Private/something.exe","x"),exact("Elsewhere/no-proof.exe","y")]);
 assert_eq!(r["items"][0]["coverage_hint"],"explicit_exclusion_in_this_branch");
 assert_eq!(r["items"][1]["coverage_hint"],"session_limited_no_path_local_boundary");
 assert!(r["items"].as_array().unwrap().iter().all(|x|x["status"]=="unknown_in_incomplete_witness"));
 assert!(join_observations_local(&c,&json!({"session_id":"limited","root_id":"test-root","targets":[exact("R:/PLANTED_ROOT/file","x")]})).is_err());
 assert!(join_observations_local(&c,&json!({"session_id":"limited","root_id":"test-root","targets":[exact("../out-of-root","x")]})).is_err());
}

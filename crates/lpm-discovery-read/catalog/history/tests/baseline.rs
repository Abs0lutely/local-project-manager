use pandian_history_lab::*;use serde_json::{json,Value};use tempfile::tempdir;
fn pair(file:&str,mode:&str)->(Value,Value){
 let id=json!({"volume_id":"v","file_id":file});
 (json!({"schema_version":"1.0","run":{"status":"completed"},"coverage":[{"path":".","status":"completed"}],
 "observations":[{"path":".","identity":{"volume_id":"v","file_id":"root"}},{"path":"tool","identity":id},{"path":"tool/run","details":{"entry_mode":mode}}]}),
 json!({"schema_version":"1.0","candidates":[{"path":"tool","kind":"project","tier":"auto_recommended","delivery_form":"unknown","identity":id,"entries":[{"path":"tool/run","role":"daily"}]}]}))
}
#[test]fn identity_reuse_sticky_review_and_old_manual_survive_restart(){
 let d=tempdir().unwrap();let root=d.path().join("state");init(&root).unwrap();let mut c=open(&root,true).unwrap();
 let (scan,out)=pair("1","bare_interpreter");ingest(&mut c,"scope",&scan,&out).unwrap();pin(&mut c,"scope","tool",1,"cli_tool").unwrap();drop(c);
 let mut c=open(&root,true).unwrap();let (s,o)=pair("1","local_interpreter_observed");
 let r=&ingest(&mut c,"scope",&s,&o).unwrap()["candidates"][0];assert_eq!(r["event"],"reclassified");assert_eq!(r["effective_kind"],"cli_tool");assert_eq!(r["requires_review"],true);
 let (s,o)=pair("2","local_interpreter_observed");let r=&ingest(&mut c,"scope",&s,&o).unwrap()["candidates"][0];assert_eq!(r["event"],"identity_replaced");assert_eq!(r["manual_lock"],false);assert!(pin(&mut c,"scope","tool",1,"cli_tool").is_err());
 let r=&ingest(&mut c,"scope",&s,&o).unwrap()["candidates"][0];assert_eq!(r["open_review"],"identity_replaced");
 assert_eq!(c.query_row("SELECT count(*) FROM pin",[],|r|r.get::<_,i32>(0)).unwrap(),1);
}
#[test]fn canceled_offline_wrong_volume_incomplete_and_invalid_batch_keep_baseline(){
 let d=tempdir().unwrap();let root=d.path().join("state");init(&root).unwrap();let mut c=open(&root,true).unwrap();let(s,o)=pair("2","old");ingest(&mut c,"scope",&s,&o).unwrap();
 for code in ["canceled","offline","failed"]{let mut x=s.clone();x["run"]["status"]=json!(code);assert_eq!(ingest(&mut c,"scope",&x,&o).unwrap()["advanced"],false)}
 let mut x=s.clone();x["coverage"].as_array_mut().unwrap().push(json!({"path":"protected","status":"failed"}));assert_eq!(ingest(&mut c,"scope",&x,&o).unwrap()["advanced"],false);
 let mut x=s.clone();x["observations"][0]["identity"]["volume_id"]=json!("other");assert!(ingest(&mut c,"scope",&x,&o).is_err());
 let mut r=o.clone();r["candidates"].as_array_mut().unwrap().push(json!({"path":"not-enumerated"}));assert!(ingest(&mut c,"scope",&s,&r).is_err());
 assert_eq!(c.query_row("SELECT seq FROM root",[],|r|r.get::<_,i64>(0)).unwrap(),1);
}

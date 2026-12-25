use pandian_history_lab::{init_connection,ingest,view};use rusqlite::Connection;use serde_json::{json,Value};
fn id(n:i32)->Value{json!({"volume_id":"lab","file_id":n.to_string()})}
fn fixture()->(Value,Value){
 (json!({"schema_version":"1.0","run":{"status":"completed"},"coverage":[{"path":".","status":"completed"}],"observations":[{"path":".","kind":"directory","identity":id(1)},{"path":"pack","kind":"directory","identity":id(2)},{"path":"pack/bin/mode.exe","kind":"file","identity":id(3),"text":"NEVER_SAVE_THE_SYNTHETIC_SENTINEL"}]}),
 json!({"schema_version":"1.0","candidates":[{"path":"pack","kind":"project","tier":"auto_recommended","delivery_form":"unknown","identity":id(2),"customer_note":"NEVER_SAVE_THE_SYNTHETIC_SENTINEL","entries":[{"path":"pack/bin/mode.exe","role":"secondary","requires_review":true,"arguments":"NEVER_SAVE_THE_SYNTHETIC_SENTINEL"}]}],"relations":[],"resources":[],"relation_evidence":[{"source":"pack/bin/mode.exe","target":"pack","kind":"bundled_component","basis":"installed_record_digest","source_identity":id(3),"target_identity":id(2)}]}))
}
#[test]fn private_memory_and_disk_share_data_contract(){let mut c=Connection::open_in_memory().unwrap();init_connection(&c).unwrap();assert!(init_connection(&c).is_err());let(s,r)=fixture();ingest(&mut c,"local",&s,&r).unwrap();
 let a=view(&c,"local").unwrap();assert_eq!(a["relations"][0]["exclusive"],false);assert_eq!(a["recognition"]["candidates"][0]["entries"][0]["role"],"secondary");assert!(!a.to_string().contains("SYNTHETIC_SENTINEL"));
 let stored:String=c.query_row("SELECT metadata FROM recognition_item WHERE bucket='candidates'",[],|r|r.get(0)).unwrap();assert!(!stored.contains("SYNTHETIC_SENTINEL"));
 let mut s2=s.clone();s2["run"]["status"]=json!("canceled");ingest(&mut c,"local",&s2,&r).unwrap();let b=view(&c,"local").unwrap();assert_eq!(b["recognition"],a["recognition"]);assert_eq!(b["relations"][0]["scope_state"],"retained_from_last_success");
}
#[test]fn identity_mismatch_is_not_ownership_and_invalid_batch_rolls_back(){let mut c=Connection::open_in_memory().unwrap();init_connection(&c).unwrap();let(s,mut r)=fixture();ingest(&mut c,"local",&s,&r).unwrap();
 r["relation_evidence"][0]["source_identity"]=id(99);ingest(&mut c,"local",&s,&r).unwrap();let old=view(&c,"local").unwrap();assert_eq!(old["relations"],json!([]));
 r["relation_evidence"][0]["target"]=json!("other");assert!(ingest(&mut c,"local",&s,&r).is_err());assert_eq!(view(&c,"local").unwrap(),old);
}

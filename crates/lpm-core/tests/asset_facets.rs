use lpm_core::{initialize,invoke};use rusqlite::Connection;use serde_json::{Value,json};use std::path::Path;
fn set(dir:&Path,rev:i64,p:Value)->Result<Value,lpm_core::CoreError>{invoke(dir,"assets.update",json!({"asset_id":"seed","expected_revision":rev,"patch":p}))}
fn seed()->tempfile::TempDir{let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();let c=Connection::open(d.path().join("catalog.sqlite3")).unwrap();c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('seed','neutral','电路练习工具','app','past','past')",[]).unwrap();d}
#[test]fn one_software_many_personal_views_no_invented_owner_or_channel(){
 let d=seed();set(d.path(),1,json!({"primary_purpose":"学习电路，也作为普通软件使用","tags":["课程工具"," 学习 ","课程工具","工具集合"]})).unwrap();
 let view=invoke(d.path(),"assets.get",json!({"asset_id":"seed"})).unwrap();
 assert_eq!(view["kind"],"app");assert_eq!(view["purpose_source"],"user_confirmed");assert_eq!(view["tags"],json!(["课程工具","学习","工具集合"]));
 for t in [json!(["学习"]),json!(["工具集合"]),json!(["课程工具","学习"])]{
  let r=invoke(d.path(),"assets.search",json!({"kinds":["app"],"tags":t})).unwrap();assert_eq!(r["total_assets"],1);assert_eq!(r["items"][0]["id"],"seed");}
 let c=Connection::open(d.path().join("catalog.sqlite3")).unwrap();
 for table in ["asset_relations","deployments","entrypoints","shared_resources"]{let count:i64=c.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0)).unwrap();assert_eq!(count,0, "{table} not derived from a tag");}
 assert_eq!(set(d.path(),1,json!({"tags":[]})).unwrap_err().code,"ERR_STALE_REVISION");
 set(d.path(),2,json!({"tags":[]})).unwrap();let a=invoke(d.path(),"assets.get",json!({"id":"seed"})).unwrap();assert_eq!(a["tags"],json!([]));assert_eq!(a["kind"],"app");assert_eq!(a["purpose_source"],"user_confirmed");
}
#[test]fn rejected_tag_edit_is_atomic(){
 let d=seed();
 for t in [json!("group"),json!([1]),json!(["has\nnewline"]),json!(vec!["x";33]),json!([""])]{
  assert_eq!(set(d.path(),1,json!({"primary_purpose":"not applied","tags":t})).unwrap_err().code,"ERR_VALIDATION")}
 let v=invoke(d.path(),"assets.get",json!({"asset_id":"seed"})).unwrap();assert_eq!(v["revision"],1);assert_eq!(v["purpose_source"],"unknown");
}

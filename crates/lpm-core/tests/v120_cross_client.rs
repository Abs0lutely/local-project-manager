// Actual core native GUI actor dispatch ↔ separately compiled CLI.
// Synthetic inert file identities only, never candidate execution.
use lpm_core::{initialize,invoke_from,ActorKind};
use rusqlite::{Connection,params};
use serde_json::{json,Value};
use std::{fs,path::Path,process::Command};
fn run_cli(d:&Path,verb:&str,p:&Value)->Value{
 let bin=std::env::var("PANDIAN_TEST_LPM").expect("frozen independently built CLI path");
 let out=Command::new(bin).arg("--json").arg("--data-dir").arg(d).args(["asset",verb,&p.to_string()]).output().unwrap();
 let v:Value=serde_json::from_slice(&out.stdout).unwrap();assert_eq!(v["ok"],true,"{v}");v["data"].clone()
}
fn gui(d:&Path,method:&str,p:Value)->Value{invoke_from(d,method,p,ActorKind::Gui).unwrap()}
fn rev(d:&Path)->i64{gui(d,"system.health",json!({}))["global_revision"].as_i64().unwrap()}
fn merge(d:&Path,a:&str,b:&str)->Value{json!({"action":"merge_assets","source_asset_id":a,"target_asset_id":b,"preferred_deployment_id":"d2","expected_revision":rev(d)})}
fn split(d:&Path,a:&str)->Value{json!({"action":"split_deployment","source_asset_id":a,"deployment_id":"d1","new_name":"New independent","remaining_preferred_deployment_id":"d2","metadata_policy":"keep_on_source","expected_revision":rev(d)})}
fn confirm(mut p:Value,preview:&Value)->Value{p["confirm_token"]=preview["confirm_token"].clone();p["confirm"]=json!(true);p}
fn database(d:&Path)->Connection{Connection::open(d.join("catalog.sqlite3")).unwrap()}
fn check_actor(d:&Path,op:&str,actor:&str,executor:&str){let c=database(d);let n:i64=c.query_row("SELECT count(*) FROM confirm_tokens WHERE operation_type=? AND actor_kind=? AND consumed_at IS NOT NULL",params![op,actor],|r|r.get(0)).unwrap();assert!(n>0);let n:i64=c.query_row("SELECT count(*) FROM operation_journal WHERE operation_type=? AND json_extract(detail_json,'$.confirmed_actor')=?",params![format!("asset.{op}"),executor],|r|r.get(0)).unwrap();assert!(n>0);}
#[test]
fn actual_native_gui_cli_both_directions_merge_and_split(){
 let temp=tempfile::tempdir().unwrap();let d=temp.path().join("catalog");fs::create_dir(&d).unwrap();initialize(&d).unwrap();let c=database(&d);
 for (a,dep,e) in [("a1","d1","e1"),("a2","d2","e2")]{
  let f=temp.path().join(format!("{a}.bat"));fs::write(&f,b"REM inert").unwrap();
  let obs=pandian_scanner::observe_regular_identity(&f).unwrap();let path=f.to_str().unwrap().replace('\\',"/");
  c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,'cli_tool',datetime('now'),datetime('now'))",params![a,a,a]).unwrap();
  c.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'single_file',datetime('now'),datetime('now'))",params![dep,a,dep,path,path,obs["volume_id"].as_str(),obs["file_id"].as_str()]).unwrap();
  c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,target_file_id,created_at,updated_at) VALUES(?,?,?,'primary','script',?,?,datetime('now'),datetime('now'))",params![e,dep,e,path,obs["file_id"].as_str()]).unwrap();
 }drop(c);
 let m=merge(&d,"a1","a2");let p=gui(&d,"assets.relation_preview",m.clone());let a=run_cli(&d,"adjust-relation",&confirm(m,&p));assert_eq!(a["retained_asset_id"],"a2");check_actor(&d,"merge_assets","gui","cli");
 let s=split(&d,"a2");let p=run_cli(&d,"relation-preview",&s);let a=gui(&d,"assets.adjust_relation",confirm(s,&p));check_actor(&d,"split_deployment","cli","gui");
 let new=a["new_asset_id"].as_str().unwrap();
 let m=merge(&d,new,"a2");let p=run_cli(&d,"relation-preview",&m);gui(&d,"assets.adjust_relation",confirm(m,&p));check_actor(&d,"merge_assets","cli","gui");
 let s=split(&d,"a2");let p=gui(&d,"assets.relation_preview",s.clone());let a=run_cli(&d,"adjust-relation",&confirm(s,&p));assert_eq!(a["deployment_id"],"d1");check_actor(&d,"split_deployment","gui","cli");
 let c=database(&d);assert_eq!(c.query_row("SELECT count(*) FROM assets",[],|r|r.get::<_,i64>(0)).unwrap(),2);assert_eq!(c.query_row("SELECT count(*) FROM entrypoints",[],|r|r.get::<_,i64>(0)).unwrap(),2);
}

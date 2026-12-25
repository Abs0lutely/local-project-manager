//! Drives the actual CLI/core/scanner without synthesized scanner outputs.
#![cfg(unix)]
use serde_json::{json,Value};
use std::{path::Path,process::Command,time::{SystemTime,UNIX_EPOCH}};
fn cli(data:&Path,sub:&[&str])->Value{
 let cmd=Command::new(env!("CARGO_BIN_EXE_lpm")).arg("--json").arg("--data-dir").arg(data).args(sub).output().unwrap();
 serde_json::from_slice(&cmd.stdout).unwrap_or_else(|_|panic!("CLI envelope: {}",String::from_utf8_lossy(&cmd.stderr)))
}
#[test]fn selected_root_custom_budget_is_real_and_never_overruns_batch(){
 let td=std::env::temp_dir().join(format!("pandian-v53-budget-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
 std::fs::create_dir(&td).unwrap();
 let data=td.join("data");std::fs::create_dir(&data).unwrap();let a=td.join("a-fixture");let b=td.join("b-fixture");
 for r in [&a,&b]{std::fs::create_dir(r).unwrap();for i in 0..12{std::fs::write(r.join(format!("ordinary-{i:03}.txt")),b"synthetic metadata").unwrap();}}
 assert_eq!(cli(&data,&["init"])["ok"],true);
 let a=cli(&data,&["root","add",a.to_str().unwrap(),"--depth","0"])["data"]["root_id"].as_str().unwrap().to_owned();
 let b=cli(&data,&["root","add",b.to_str().unwrap(),"--depth","0"])["data"]["root_id"].as_str().unwrap().to_owned();
 for bad in [
       json!([{"root_id":&a,"max_entries":0}]),
       json!([{"root_id":&a,"max_ms":15001}]),
       json!([{"root_id":&b,"max_ms":4000}]),
       json!([{"root_id":&a,"max_entries":3},{"root_id":&a,"max_ms":4000}]),
       json!([{"root_id":&a,"max_entries":3.0}]),
 ]{
   let v=cli(&data,&["discovery","prepare",&a,"--confirm","--root-budgets",&bad.to_string()]);
   assert_eq!(v["error"]["code"],"ERR_VALIDATION","{v}");
 }
 assert_eq!(cli(&data,&["discovery","prepare",&a,"--confirm","--batch-max-entries","80001"])["error"]["code"],"ERR_VALIDATION");
 let good=json!([{"root_id":&a,"max_entries":3,"max_ms":4000},{"root_id":&b,"max_entries":4}]).to_string();
 let q=cli(&data,&["discovery","prepare",&a,&b,"--confirm","--root-budgets",&good,"--batch-max-entries","5"]);
 assert_eq!(q["ok"],true,"{q}");assert_eq!(q["data"]["scanned"],false);
 let c=rusqlite::Connection::open(data.join("catalog.sqlite3")).unwrap();
 let pre:i64=c.query_row("SELECT count(*) FROM scan_sessions",[],|r|r.get(0)).unwrap();assert_eq!(pre,0);
 let x=cli(&data,&["discovery","run",q["data"]["task_id"].as_str().unwrap()]);
 assert_eq!(x["ok"],true,"{x}");let done=&x["data"];
 assert_eq!(done["result_state"],"completed_with_gaps","{x}");assert_eq!(done["batch_entries_enumerated"],5);
 let r=done["results"].as_array().unwrap();
 let ra=r.iter().find(|x|x["root_id"]==a).unwrap();
 let rb=r.iter().find(|x|x["root_id"]==b).unwrap();
 assert_eq!(ra["entries_enumerated"],3);assert_eq!(ra["filesystem_budget"]["stop_reason"],"root_entry_budget_reached");
 assert_eq!(ra["filesystem_budget"]["max_ms"],4000);assert_eq!(ra["staging"]["baseline_advanced"],false);
 assert_eq!(rb["entries_enumerated"],2);assert_eq!(rb["filesystem_budget"]["stop_reason"],"batch_entry_budget_reached");
 assert_eq!(rb["filesystem_budget"]["effective_max_entries"],2);assert_eq!(rb["staging"]["published_candidates"],0);
 let rows:i64=c.query_row("SELECT count(*) FROM scan_roots WHERE last_baseline_scan_id IS NOT NULL",[],|r|r.get(0)).unwrap();assert_eq!(rows,0);
 let payload=json!({"method":"discovery.overview","params":{"root_id":&a,"session_id":ra["session_id"]}}).to_string();
 let history=cli(&data,&["discovery","query",&payload]);
 assert_eq!(history["data"]["selected_session"]["filesystem_budget"],ra["filesystem_budget"],"{history}");
 drop(c);
 std::fs::remove_dir_all(td).unwrap();
}

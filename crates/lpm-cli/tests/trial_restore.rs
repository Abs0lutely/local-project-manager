use std::{fs,path::Path,process::Command};
use serde_json::{json,Value};
fn run(dir:&Path,args:&[&str])->(i32,Value){let o=Command::new(env!("CARGO_BIN_EXE_lpm")).arg("--json").arg("--data-dir").arg(dir).args(args).output().unwrap();(o.status.code().unwrap(),serde_json::from_slice(&o.stdout).unwrap())}
#[test]fn isolated_restore_roundtrip(){
 let p=std::env::temp_dir().join(format!("native-trial-{}-{:?}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&p).unwrap();
 assert_eq!(run(&p,&["init"]).0,0);let c=rusqlite::Connection::open(p.join("catalog.sqlite3")).unwrap();
 c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('a','a','Before','project','t','t')",[]).unwrap();drop(c);
 let (exit,backup)=run(&p,&["backup","create","--catalog"]);assert_eq!(exit,0,"{backup}");let id=backup["data"]["backup_id"].as_str().unwrap();
 assert_eq!(run(&p,&["asset","edit","a","1",&json!({"display_name":"After"}).to_string()]).0,0);
 let(exit,pv)=run(&p,&["restore","preview",id,"--isolated-trial"]);assert_eq!(exit,0,"{pv}");let tk=pv["data"]["confirm_token"].as_str().unwrap();
 let(exit,ap)=run(&p,&["restore","apply",tk]);assert_eq!(exit,0,"{ap}");let jid=ap["data"]["job_id"].as_str().unwrap();
 assert_eq!(run(&p,&["backup","list"]).1["data"]["items"][0]["trial_restore_ok"],true);assert_eq!(run(&p,&["restore","apply",tk]).0,5);assert_eq!(run(&p,&["asset","show","a"]).1["data"]["display_name"],"After");
 assert_eq!(run(&p.join("restore-trials").join(jid),&["asset","show","a"]).1["data"]["display_name"],"Before");
 // Simulate the exact on-disk boundary of a process that copied and synced but never marked complete.
 let c=rusqlite::Connection::open(p.join("catalog.sqlite3")).unwrap();c.execute("UPDATE operation_journal SET status='in_progress' WHERE id=?",[jid]).unwrap();drop(c);
 let(_,inspection)=run(&p,&["journal","inspect",jid]);assert_eq!(inspection["data"]["disk_evidence"],"verified_copy");assert_eq!(inspection["data"]["can_finalize"],true);
 assert_eq!(run(&p,&["journal","finalize",jid,"--confirm-log-only"]).0,0);assert_eq!(run(&p,&["journal","finalize",jid,"--confirm-log-only"]).0,4);
 let trial_db=p.join("restore-trials").join(jid).join("catalog.sqlite3");
 let changed=rusqlite::Connection::open(&trial_db).unwrap();changed.pragma_update(None,"journal_mode","WAL").unwrap();changed.pragma_update(None,"wal_autocheckpoint",0).unwrap();
 changed.execute("UPDATE assets SET display_name='Changed after copy' WHERE id='a'",[]).unwrap();
 let(_,inspection)=run(&p,&["journal","inspect",jid]);assert_eq!(inspection["data"]["disk_evidence"],"partial_or_changed");drop(changed);
 let(_,j)=run(&p,&["journal","list"]);assert!(!j.to_string().contains(tk));assert!(j["data"]["jobs"].as_array().unwrap().iter().any(|r|r["operation"]=="isolated_trial_restore"&&r["status"]=="completed"));
 let (_,pv)=run(&p,&["restore","preview",id,"--isolated-trial"]);let b=pv["data"]["confirm_token"].as_str().unwrap();assert_eq!(run(&p,&["asset","edit","a","2",&json!({"display_name":"Later"}).to_string()]).0,0);assert_eq!(run(&p,&["restore","apply",b]).0,4);
 let(_,other)=run(&p,&["backup","create","--catalog"]);let other=other["data"]["backup_id"].as_str().unwrap();let(_,asked)=run(&p,&["restore","preview",other,"--isolated-trial"]);let t=asked["data"]["confirm_token"].as_str().unwrap();
 let original=p.join("restore-points").join(format!("{other}.sqlite3"));let replaced=original.with_extension("replaced");fs::rename(&original,&replaced).unwrap();fs::copy(&replaced,&original).unwrap();assert_eq!(run(&p,&["restore","apply",t]).0,4);
 let (_,pv)=run(&p,&["restore","preview",id,"--isolated-trial"]);let b=pv["data"]["confirm_token"].as_str().unwrap();fs::write(p.join("restore-points").join(format!("{id}.sqlite3")),b"fault fixture").unwrap();
 assert_eq!(run(&p,&["restore","apply",b]).0,4);assert_eq!(run(&p,&["restore","preview",id,"--isolated-trial"]).0,4);
 assert_eq!(run(&p,&["restore","preview","../outside","--isolated-trial"]).0,2);assert_eq!(run(&p,&["asset","show","a"]).1["data"]["display_name"],"Later");fs::remove_dir_all(p).unwrap();
}

//! Official native CLI generation contract; each action is a fresh process.
#![cfg(target_os="linux")]
use serde_json::{json,Value};
use std::{fs,path::{Path,PathBuf},process::Command,time::{SystemTime,UNIX_EPOCH}};
fn cli(d:&Path,a:&[&str])->Value{
 let o=Command::new(env!("CARGO_BIN_EXE_lpm")).arg("--json").arg("--data-dir").arg(d).args(a).output().unwrap();
 serde_json::from_slice(&o.stdout).unwrap_or_else(|_|panic!("CLI: {}",String::from_utf8_lossy(&o.stderr)))
}
fn fixture()->(PathBuf,PathBuf,PathBuf,String){
 let td=std::env::temp_dir().join(format!("v54-segment-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
 fs::create_dir(&td).unwrap();
 let (data,root)=(td.join("db"),td.join("fixture"));
 fs::create_dir(&data).unwrap();fs::create_dir(&root).unwrap();
 for name in ["tool-a","tool-b"]{
   let child=root.join(name);fs::create_dir(&child).unwrap();
   fs::write(child.join("pyproject.toml"),b"[project]\nname='synthetic'\n").unwrap();
   fs::write(child.join("server.py"),b"# business fixture never executed").unwrap();
 }
 assert_eq!(cli(&data,&["init"])["ok"],true);
 let q=cli(&data,&["root","add",root.to_str().unwrap(),"--depth","5"]);
 assert_eq!(q["ok"],true,"{q}");
 (td,data,root,q["data"]["root_id"].as_str().unwrap().into())
}
fn start(data:&Path,root:&str)->String{start_with_entries(data,root,3)}
fn start_with_entries(data:&Path,root:&str,max_entries:usize)->String{
 let caps=json!([{"root_id":root,"max_entries":max_entries,"max_ms":8000}]).to_string();
 let q=cli(data,&["discovery","prepare",root,"--confirm","--segmented","--root-budgets",&caps]);
 assert_eq!(q["ok"],true,"{q}");
 q["data"]["task_id"].as_str().unwrap().into()
}
fn count(data:&Path,table:&str)->i64{
 rusqlite::Connection::open_with_flags(data.join("catalog.sqlite3"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
  .query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0)).unwrap()
}
#[test]fn finite_generation_reopens_and_cannot_publish_partial(){
 let (_keep,data,_root,root)=fixture();
 let task=start(&data,&root);
 let p=cli(&data,&["discovery","pending-segments"]);
 assert_eq!(p["data"]["items"][0]["task_id"],task);
 assert_eq!(cli(&data,&["discovery","run",&task])["ok"],false);
 let s=cli(&data,&["discovery","step",&task]);
 assert_eq!(s["ok"],true,"{s}");assert_eq!(s["data"]["status"],"paused","{s}");
 assert!(s["data"]["segmented_progress"]["completed_directories"].as_u64().unwrap()>0);
 assert_eq!(count(&data,"scan_sessions"),0);
 assert_eq!(count(&data,"discovery_candidates"),0);
 let mut terminal=Value::Null;
 for _ in 0..8{
   let r=cli(&data,&["discovery","continue",&task]);assert_eq!(r["ok"],true,"{r}");
   if r["data"]["status"]!="paused"{terminal=r;break;}
   assert_eq!(count(&data,"scan_sessions"),0);
 }
 assert_eq!(terminal["data"]["status"],"completed","{terminal}");
 assert_eq!(terminal["data"]["segmented_progress"]["assembled"],true);
 assert_eq!(count(&data,"scan_sessions"),1);
 assert_eq!(count(&data,"assets"),0);
 assert_eq!(cli(&data,&["discovery","step",&task])["data"]["status"],"completed");
 assert_eq!(count(&data,"scan_sessions"),1);
}
#[test]fn changed_completed_directory_and_cancel_fail_closed(){
 let (_keep,data,root_path,root)=fixture();
 let task=start(&data,&root);
 let first=cli(&data,&["discovery","step",&task]);assert_eq!(first["data"]["status"],"paused","{first}");
 fs::write(root_path.join("new-file.txt"),b"synthetic boundary changed").unwrap();
 let mut terminal=Value::Null;
 for _ in 0..8{
   let r=cli(&data,&["discovery","step",&task]);assert_eq!(r["ok"],true,"{r}");
   if r["data"]["status"]!="paused"{terminal=r;break;}
 }
 assert_eq!(terminal["data"]["status"],"failed","{terminal}");
 assert_eq!(count(&data,"scan_sessions"),0);assert_eq!(count(&data,"discovery_candidates"),0);
 // The modified root now has exactly three entries. At the boundary the
 // scanner cannot assert that the directory ended without another read.
 let at_bound=start(&data,&root);assert_ne!(at_bound,task);
 let bounded=cli(&data,&["discovery","step",&at_bound]);
 assert_eq!(bounded["ok"],true,"{bounded}");
 assert_eq!(bounded["data"]["status"],"failed","{bounded}");
 assert_eq!(bounded["data"]["segmented_progress"]["entries_enumerated"],3,"{bounded}");
 assert_eq!(bounded["data"]["segmented_progress"]["coverage_gap_reasons"]["single_directory_exceeds_slice"],1,"{bounded}");
 assert_eq!(count(&data,"scan_sessions"),0);
 assert_eq!(count(&data,"discovery_candidates"),0);
 // Start another generation with one entry of headroom to exercise actual
 // paused/canceled state without weakening the exactly-at-limit check above.
 let newer=start_with_entries(&data,&root,4);assert_ne!(newer,task);assert_ne!(newer,at_bound);
 let paused=cli(&data,&["discovery","step",&newer]);assert_eq!(paused["data"]["status"],"paused","{paused}");
 let c=cli(&data,&["discovery","cancel",&newer]);
 assert_eq!(c["data"]["status"],"canceled","{c}");
 assert_eq!(c["data"]["segmented_progress"]["completed_directories"],paused["data"]["segmented_progress"]["completed_directories"]);
 assert_eq!(cli(&data,&["discovery","continue",&newer])["data"]["status"],"canceled");
 assert_eq!(count(&data,"scan_sessions"),0);
 let ordinary=cli(&data,&["discovery","prepare",&root,"--confirm"]);
 assert_eq!(ordinary["ok"],true,"{ordinary}");
}

#[test]fn overlapping_resume_cannot_claim_a_second_worker(){
 let (_keep,data,_root,root)=fixture();let task=start(&data,&root);
 let fd=fs::File::open(data.join("catalog.sqlite3")).unwrap();
 fd.try_lock().unwrap();
 let rejected=cli(&data,&["discovery","step",&task]);
 assert_eq!(rejected["error"]["code"],"ERR_SCAN_BUSY","{rejected}");
 assert_eq!(cli(&data,&["discovery","status",&task])["data"]["status"],"queued");
 assert_eq!(count(&data,"scan_sessions"),0);
 drop(fd);
 let work=cli(&data,&["discovery","step",&task]);
 assert_eq!(work["data"]["status"],"paused","{work}");
}

#[test]fn depth_preview_confirmed_widening_retains_ancestors_and_baseline(){
 let (_td,data,root,rid)=fixture();
 let original=start_with_entries(&data,&rid,1000);
 for _ in 0..5{let r=cli(&data,&["discovery","step",&original]);if r["data"]["status"]=="completed"{break}}
 let before=count(&data,"scan_sessions");assert_eq!(before,1);
 let conn=rusqlite::Connection::open(data.join("catalog.sqlite3")).unwrap();
 let baseline=||conn.query_row("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?1",[&rid],|r|r.get::<_,String>(0)).unwrap();
 let base=baseline();let tree=root.join("one/two/three/four/five/six/seven/eight/nine");
 fs::create_dir_all(&tree).unwrap();fs::write(tree.join("pyproject.toml"),"[project]\nname='deep'").unwrap();fs::write(tree.join("server.py"),"# never run").unwrap();
 let job=start_with_entries(&data,&rid,1000);assert_eq!(cli(&data,&["discovery","deepen",&job,"--confirm"])["ok"],false);
 let mut waiting=Value::Null;
 for _ in 0..10{let r=cli(&data,&["discovery","step",&job]);if r["data"]["segmented_progress"]["awaiting_depth_consent"]==true{waiting=r;break}}
 assert_eq!(waiting["data"]["status"],"paused","{waiting}");
 assert_eq!(baseline(),base);assert_eq!(before,count(&data,"scan_sessions"));
 let pv=cli(&data,&["discovery","scoped-preview",&job]);
 assert_eq!(pv["data"]["scope_depth"],5);assert_eq!(pv["data"]["baseline_advanced"],false);assert!(pv["data"]["verified_object_count"].as_u64().unwrap()>1);
 assert!(pv["data"]["filesystem_only_candidate_preview"]["count"].as_u64().unwrap()>=2,"{pv}");
 assert!(!pv.to_string().contains("seven"));assert_eq!(cli(&data,&["discovery","step",&job]),waiting);
 let deep=cli(&data,&["discovery","deepen",&job,"--confirm"]);assert_eq!(deep["data"]["segmented_progress"]["effective_depth"],32,"{deep}");
 assert!(deep["data"]["segmented_progress"]["retained_directories"].as_u64().unwrap()>=2);assert_eq!(deep["data"]["segmented_progress"]["queued_directories"],1);
 let mut terminal=Value::Null;for _ in 0..15{let r=cli(&data,&["discovery","step",&job]);if r["data"]["status"]!="paused"{terminal=r;break}}
 assert_eq!(terminal["data"]["status"],"completed","{terminal}");assert_ne!(baseline(),base);
 assert_eq!(before+1,count(&data,"scan_sessions"));assert_eq!(count(&data,"assets"),0);
 assert_eq!(conn.query_row("SELECT max_depth FROM scan_roots WHERE id=?1",[&rid],|r|r.get::<_,i32>(0)).unwrap(),5);
 assert_eq!(terminal["data"]["results"][0]["staging"]["baseline_advanced"],true);
 assert!(terminal["data"]["results"][0]["staging"]["published_candidates"].as_u64().unwrap()>=3);
}

#[test]fn changed_frontier_fails_closed_before_expanding(){
 let (_td,data,root,rid)=fixture();let p=root.join("a/b/c/d/e/f/g");
 fs::create_dir_all(&p).unwrap();let job=start_with_entries(&data,&rid,1000);
 for _ in 0..10{if cli(&data,&["discovery","step",&job])["data"]["segmented_progress"]["awaiting_depth_consent"]==true{break}}
 fs::write(root.join("new-observation.txt"),"modified since preview").unwrap();
 let r=cli(&data,&["discovery","deepen",&job,"--confirm"]);
 assert_eq!(r["data"]["status"],"failed","{r}");assert_eq!(count(&data,"scan_sessions"),0);assert_eq!(count(&data,"assets"),0);
}

#[test]fn explicit_boundaries_and_cycle_are_not_asserted_complete(){
 let (td,data,_root,_rid)=fixture();
 for depth in [0,1,32,33]{
   let rt=td.join(format!("explicit-{depth}"));fs::create_dir(&rt).unwrap();let mut sub=rt.clone();
   for i in 0..35{sub=sub.join(format!("child{i}"));fs::create_dir(&sub).unwrap();}
   let r=cli(&data,&["root","add",rt.to_str().unwrap(),"--depth",&depth.to_string()]);
   if depth==33{assert_eq!(r["error"]["code"],"ERR_VALIDATION","{r}");continue}
   assert_eq!(r["ok"],true,"{r}");let rid=r["data"]["root_id"].as_str().unwrap();let job=start_with_entries(&data,rid,1000);
   let mut state=Value::Null;for _ in 0..50{state=cli(&data,&["discovery","step",&job]);let v=&state["data"];
      if v["status"]!="paused"||v["segmented_progress"]["awaiting_depth_consent"]==true{break}}
   let v=&state["data"];if depth<32{assert_eq!(v["segmented_progress"]["awaiting_depth_consent"],true,"{state}");}
   else{assert_eq!(v["status"],"failed","{state}");assert_eq!(v["segmented_progress"]["reason"],"maximum_depth_boundary");}
   let p=cli(&data,&["discovery","scoped-preview",&job]);assert_eq!(p["data"]["scope_depth"],depth,"{p}");assert_eq!(count(&data,"scan_sessions"),0);
 }
 let rt=td.join("cycle-root");fs::create_dir(&rt).unwrap();fs::create_dir_all(rt.join("a/b/c/d/e/f/g/h")).unwrap();
 std::os::unix::fs::symlink(&rt,rt.join("a/b/c/d/e/f/g/h/back")).unwrap();
 let rid=cli(&data,&["root","add",rt.to_str().unwrap(),"--depth","5"])["data"]["root_id"].as_str().unwrap().to_string();
 let job=start_with_entries(&data,&rid,1000);for _ in 0..20{if cli(&data,&["discovery","step",&job])["data"]["segmented_progress"]["awaiting_depth_consent"]==true{break}}
 assert_eq!(cli(&data,&["discovery","deepen",&job,"--confirm"])["ok"],true);
 let mut end=Value::Null;for _ in 0..30{end=cli(&data,&["discovery","step",&job]);if end["data"]["status"]!="paused"{break}}
 assert_eq!(end["data"]["status"],"failed","{end}");assert_eq!(end["data"]["segmented_progress"]["revalidation"]["coverage_boundaries"]["link_not_followed"],1);
 assert_eq!(count(&data,"scan_sessions"),0);assert_eq!(count(&data,"assets"),0);
}

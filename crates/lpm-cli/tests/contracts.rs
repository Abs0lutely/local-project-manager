use std::{path::PathBuf,process::{Command,Output}};
use serde_json::Value;

fn run(args:&[&str])->Output {
    Command::new(env!("CARGO_BIN_EXE_lpm")).args(args).output().expect("run compiled lpm")
}
fn assert_validation(out:Output, command:&str) {
    assert_eq!(out.status.code(),Some(2),"{:?}",out);
    let v:Value=serde_json::from_slice(&out.stdout).expect("single stdout envelope");
    assert_eq!(v["ok"],false);
    assert_eq!(v["command"],command);
    assert_eq!(v["api_version"],"1.0");
    assert!(v["data"].is_null());
    assert_eq!(v["error"]["code"],"ERR_VALIDATION");
}
#[test]
fn errors_and_stdout_contract(){
    assert_validation(run(&["search","--json","--page","0"]),"search");
    assert_validation(run(&["--json","asset","show"]),"asset show");
    assert_validation(run(&["--json","health"]),"health");
    assert_validation(run(&["search","--data-dir","--json"]),"search");
}
#[test]
fn read_cli_does_not_seed_absent_data_dir() {
    let path:PathBuf=std::env::temp_dir().join(format!("lpm-missing-read-test-{}",std::process::id()));
    assert!(!path.exists());
    let arg=path.to_str().unwrap();
    for args in [vec!["--data-dir",arg,"health","--json"],vec!["search","--data-dir",arg,"--json"]] {
        let out=run(&args);
        let v:Value=serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["api_version"],"1.0");
        assert_eq!(v["ok"],out.status.success());
        assert!(!path.exists(),"read-only CLI created data directory");
    }
}
#[test]
fn json_help_stays_machine_readable() {
    let out=run(&["--json","--help"]);
    assert!(out.status.success());
    let v:Value=serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["data"]["usage"].as_str().unwrap().contains("asset show") || v["data"]["usage"].as_str().unwrap().contains("asset show ID"));
}

#[test]
fn explicit_init_health_search_and_not_found() {
    let path=std::env::temp_dir().join(format!("lpm-init-contract-{}",std::process::id()));
    assert!(!path.exists());
    std::fs::create_dir(&path).unwrap();
    let dir=path.to_str().unwrap();
    let out=run(&["--data-dir",dir,"init","--json"]);
    assert!(out.status.success(),"{:?}",out);
    assert!(path.join("catalog.sqlite3").is_file());
    for cmd in ["health","search"] {
        let out=run(&[cmd,"--data-dir",dir,"--json"]);
        assert!(out.status.success(),"{:?}",out);
        let v:Value=serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["ok"],true);
        assert_eq!(v["command"],cmd);
        assert!(v["error"].is_null());
    }
    {
        let db=rusqlite::Connection::open(path.join("catalog.sqlite3")).unwrap();
        for (id,label) in [("fixture-a","Anonymous A"),("fixture-b","Anonymous B")] {
            db.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?1,?1,?2,'project','synthetic','synthetic')",[id,label]).unwrap();
        }
    }
    let out=run(&["--json","search","Anonymous","--kind","project","--page","2","--page-size","1","--data-dir",dir]);
    assert!(out.status.success(),"{:?}",out);
    let v:Value=serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["data"]["total_assets"],2);
    assert_eq!(v["data"]["items"].as_array().unwrap().len(),1);
    assert_eq!(v["data"]["items"][0]["id"],"fixture-b");
    let out=run(&["--json","asset","show","fixture-b","--data-dir",dir]);
    assert!(out.status.success(),"{:?}",out);
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap()["data"]["display_name"],"Anonymous B");
    let out=run(&["asset","show","unregistered","--data-dir",dir,"--json"]);
    assert_eq!(out.status.code(),Some(3),"{:?}",out);
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap()["error"]["code"],"ERR_NOT_FOUND");
    let out=run(&["init","--data-dir",dir,"--json"]);
    assert!(!out.status.success(),"{:?}",out);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn locate_is_readonly_exact_and_private() {
 let root=std::env::temp_dir().join(format!("lpm-m03-nav-{}",std::process::id()));
 std::fs::create_dir(&root).unwrap();
 let d=root.to_str().unwrap();
 assert!(run(&["--data-dir",d,"init","--json"]).status.success());
 let db=rusqlite::Connection::open(root.join("catalog.sqlite3")).unwrap();
 db.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('r','r','Study shelf','project','synthetic-private','t','t')",[]).unwrap();
 db.execute("INSERT INTO deployments(id,asset_id,label,root_path,delivery_form,created_at,updated_at) VALUES('d','r','one','D:/LAB/读 书','dev_repo','t','t')",[]).unwrap();
 for (s,expected) in [(r"d:\LAB\读 书\","matched"),(r"D:\lab\读 书\unknown","not_registered"),(r"D:\lab\读 书副本","not_registered")]{
   let x=run(&["--json","--data-dir",d,"asset","locate",s]);assert!(x.status.success(),"{x:?}");let v:Value=serde_json::from_slice(&x.stdout).unwrap();
   assert_eq!(v["data"]["status"],expected);assert_eq!(v["command"],"asset locate");assert!(!v.to_string().contains("synthetic-private"));
 }
 assert_validation(run(&["--data-dir",d,"--json","asset","locate",r"\\server\x"]),"asset locate");
 assert_eq!(db.query_row("SELECT global_revision FROM catalog_meta",[],|r|r.get::<_,i64>(0)).unwrap(),1);
 drop(db);
 std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn three_cli_writers_and_core_reader_share_guarded_wal() {
 use std::{sync::{Arc,Barrier},thread};
 let path=std::env::temp_dir().join(format!("lpm-m03-wal-{}",std::process::id()));std::fs::create_dir(&path).unwrap();
 let dir=path.to_str().unwrap();assert!(run(&["--json","--data-dir",dir,"init"]).status.success());
 let db=rusqlite::Connection::open(path.join("catalog.sqlite3")).unwrap();
 db.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('a','a','a','project','t','t')",[]).unwrap();
 drop(db);
 let gate=Arc::new(Barrier::new(4));
 thread::scope(|scope|{
  let mut workers=vec![];for i in 0..3{let g=gate.clone();workers.push(scope.spawn(move||{
   g.wait();let patch=format!(r#"{{"quick_note":"fixture-{i}"}}"#);
   let x=run(&["--json","--data-dir",dir,"asset","edit","a","1",&patch]);
   let v:Value=serde_json::from_slice(&x.stdout).unwrap();assert_eq!(v["ok"],x.status.success());x.status.code().unwrap()
  }))}
  gate.wait();
  for _ in 0..6{assert_eq!(lpm_core::invoke_from(&path,"system.health",serde_json::json!({}),lpm_core::ActorKind::Gui).unwrap()["quick_check"],"ok")}
  let mut outcomes:Vec<i32>=workers.into_iter().map(|w|w.join().unwrap()).collect();outcomes.sort();assert_eq!(outcomes,[0,4,4]);
 });
 let db=rusqlite::Connection::open(path.join("catalog.sqlite3")).unwrap();
 assert_eq!(db.query_row("SELECT global_revision FROM catalog_meta",[],|r|r.get::<_,i64>(0)).unwrap(),2);
 assert_eq!(db.query_row("SELECT revision FROM assets WHERE id='a'",[],|r|r.get::<_,i64>(0)).unwrap(),2);
 drop(db);std::fs::remove_dir_all(path).unwrap();
}
#[cfg(target_os="linux")]
#[test]
fn rules_simulate_actual_cli_read_only_selected_scope(){
 use std::os::unix::fs::MetadataExt;
 let temp=std::env::temp_dir().join(format!("lpm-rule-cli-{}",std::process::id()));assert!(!temp.exists());
 std::fs::create_dir(&temp).unwrap();
 let data=temp.join("catalog");let root=temp.join("root");let pack=temp.join("new.yaml");
 std::fs::create_dir(&data).unwrap();std::fs::create_dir(&root).unwrap();
 let dir=data.to_str().unwrap();
 assert!(run(&["--json","--data-dir",dir,"init"]).status.success());
 let folder=root.join("One");std::fs::create_dir(&folder).unwrap();std::fs::write(folder.join("Marker.fixture"),"inert").unwrap();
 std::fs::write(&pack,r#"schema_version: "1.0"
min_app_version: "0.1.0"
pack_id: "cli.fixture"
version: "1.0.0"
name: "CLI fixture"
rules:
  - id: "cli-marker"
    priority_tier: personal
    target_kind: package
    target_delivery: repack
    confidence: 0.94
    when:
      all:
        - file_exists_any: [Marker.fixture]
"#).unwrap();
 let c=rusqlite::Connection::open(data.join("catalog.sqlite3")).unwrap();
 c.execute("INSERT INTO scan_roots(id,path,volume_id,created_at) VALUES('cli-root',?,?,datetime('now'))",rusqlite::params![root.to_str().unwrap(),format!("dev-{:x}",std::fs::metadata(&root).unwrap().dev())]).unwrap();drop(c);
 let old=std::fs::read(data.join("catalog.sqlite3")).unwrap();
 let out=run(&["--json","--data-dir",dir,"rules","simulate","--pack",pack.to_str().unwrap(),"--root-id","cli-root"]);
 assert!(out.status.success(),"{out:?}");
 let v:Value=serde_json::from_slice(&out.stdout).unwrap();assert_eq!(v["command"],"rules simulate");assert_eq!(v["data"]["recommended_top_level_delta"],1,"{v}");assert_eq!(v["data"]["applied"],false);
 assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),old);
 assert_validation(run(&["--json","--data-dir",dir,"rules","simulate","--pack",pack.to_str().unwrap()]),"rules simulate");
 assert_validation(run(&["--json","--data-dir",dir,"rules","simulate","--pack",temp.join("absent.yaml").to_str().unwrap(),"--root-id","cli-root"]),"rules simulate");
 std::fs::remove_dir_all(temp).unwrap();
}

#[cfg(target_os="linux")]
#[test]
fn real_discovery_registered_scope_scan_paging_preview_and_failure(){
 let temp=std::env::temp_dir().join(format!("lpm-discovery-contract-{}",std::process::id()));assert!(!temp.exists());std::fs::create_dir(&temp).unwrap();
 let data=temp.join("catalog");let root=temp.join("scan");std::fs::create_dir(&data).unwrap();std::fs::create_dir(&root).unwrap();
 let dir=data.to_str().unwrap();
 let call=|args:&[&str]|{let mut a=vec!["--json","--data-dir",dir];a.extend(args);let out=run(&a);serde_json::from_slice::<Value>(&out.stdout).unwrap()};
 let query=|method:&str,params:Value|call(&["discovery","query",&serde_json::json!({"method":method,"params":params}).to_string()]);
 assert_eq!(call(&["init"])["ok"],true);
 for i in 0..27 {let p=root.join(format!("Example-{i:02}"));std::fs::create_dir(&p).unwrap();std::fs::write(p.join("package.json"),r#"{"name":"test","scripts":{"start":"node main.js"}}"#).unwrap();std::fs::write(p.join("main.js"),"// inert").unwrap();}
 let invalid=call(&["root","add",temp.to_str().unwrap()]);assert_eq!(invalid["ok"],false);
 let reg=call(&["root","add",root.to_str().unwrap()]);assert_eq!(reg["ok"],true,"{reg}");let rid=reg["data"]["root_id"].as_str().unwrap();
 let db=rusqlite::Connection::open(data.join("catalog.sqlite3")).unwrap();
 let count=|table:&str|db.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get::<_,i64>(0)).unwrap();
 assert_eq!(count("scan_sessions"),0);assert_eq!(count("assets"),0);
 assert_eq!(call(&["discovery","scan",rid])["ok"],false);assert_eq!(count("scan_sessions"),0);
 let scanned=call(&["discovery","scan",rid,"--confirm"]);assert_eq!(scanned["ok"],true,"{scanned}");let sid=scanned["data"]["session_id"].as_str().unwrap();assert_eq!(count("assets"),0);
 let ov=query("discovery.overview",serde_json::json!({"root_id":rid,"session_id":sid}));assert_eq!(ov["data"]["selected_session"]["staged_count"],27,"{ov}");
 let filters=serde_json::json!({"kind":"project","include_local_labels":true});
 let rows=query("discovery.list",serde_json::json!({"root_id":rid,"session_id":sid,"page":2,"page_size":10,"filter":filters}));assert_eq!(rows["data"]["items"].as_array().unwrap().len(),10);assert_eq!(rows["data"]["total_matches"],27);
 let skip=rows["data"]["items"][0]["id"].as_str().unwrap();let rev=rows["data"]["revision"].as_i64().unwrap();
 let one=query("discovery.selection_preview",serde_json::json!({"root_id":rid,"session_id":sid,"filter":filters,"include_ids":[skip],"expected_revision":rev}));assert_eq!(one["data"]["selected_count"],1);assert_eq!(one["data"]["all_filtered_pages"],false);
 let sel=query("discovery.selection_preview",serde_json::json!({"root_id":rid,"session_id":sid,"filter":filters,"exclude_ids":[skip],"expected_revision":rev}));assert_eq!(sel["data"]["selected_count"],26);assert_eq!(sel["data"]["can_apply"],false);
 // depth-limited result remains distinct and explicitly refuses to advance old complete baseline.
 db.execute("UPDATE scan_roots SET max_depth=0 WHERE id=?",[rid]).unwrap();
 let partial=call(&["discovery","scan",rid,"--confirm"]);assert_eq!(partial["data"]["coverage_complete"],false,"{partial}");assert_eq!(partial["data"]["staging"]["baseline_advanced"],false);
 let new=partial["data"]["session_id"].as_str().unwrap();assert_ne!(sid,new);
 let newov=query("discovery.overview",serde_json::json!({"root_id":rid,"session_id":new}));
 assert_eq!(newov["data"]["selected_session"]["retained_baselines_not_mixed_into_current"][0]["session_id"],sid);
 assert_eq!(query("discovery.selection_preview",serde_json::json!({"root_id":rid,"session_id":sid,"filter":filters,"expected_revision":rev}))["ok"],false);
 // Offline scope is a separate failed session with zero staged candidates, old baseline retained.
 std::fs::rename(&root,temp.join("disconnected")).unwrap();
 let off=call(&["discovery","scan",rid,"--confirm"]);assert_eq!(off["data"]["status"],"offline","{off}");assert_eq!(off["data"]["staging"]["published_candidates"],0);
 assert_eq!(count("assets"),0);assert_eq!(count("scan_sessions"),3);
 drop(db);std::fs::remove_dir_all(temp).unwrap();
}

#[cfg(target_os="linux")]
#[test]
fn ledgerflow_multiroot_commit_search_rescan_cancel_and_partial_identity(){
 let temp=std::env::temp_dir().join(format!("lpm-ledgerflow-{}",std::process::id()));assert!(!temp.exists());std::fs::create_dir(&temp).unwrap();
 let data=temp.join("catalog");let a=temp.join("root-a");let b=temp.join("root-b");for p in [&data,&a,&b]{std::fs::create_dir(p).unwrap();}
 let cli=|args:&[&str]|{let mut z=vec!["--json","--data-dir",data.to_str().unwrap()];z.extend(args);let out=run(&z);serde_json::from_slice::<Value>(&out.stdout).expect("JSON output")};
 let query=|method:&str,params:Value|cli(&["discovery","query",&serde_json::json!({"method":method,"params":params}).to_string()]);
 assert_eq!(cli(&["init"])["ok"],true);
 let project=a.join("CourseTool");std::fs::create_dir(&project).unwrap();std::fs::write(project.join("package.json"),r#"{"name":"synthetic","scripts":{"start":"node main.js"}}"#).unwrap();std::fs::write(project.join("main.js"),"// inert").unwrap();
 let lost=a.join("WillDisappear");std::fs::create_dir(&lost).unwrap();std::fs::write(lost.join("Cargo.toml"),"[package]\nname='lost'\nversion='1.0.0'").unwrap();std::fs::create_dir(lost.join("src")).unwrap();std::fs::write(lost.join("src/main.rs"),"// inert").unwrap();
 let other=b.join("OtherProject");std::fs::create_dir(&other).unwrap();std::fs::write(other.join("pyproject.toml"),"[project]\nname='other'").unwrap();std::fs::write(other.join("main.py"),"# inert").unwrap();
 let x=cli(&["root","add",a.to_str().unwrap()]);let y=cli(&["root","add",b.to_str().unwrap()]);
 let x=x["data"]["root_id"].as_str().unwrap();let y=y["data"]["root_id"].as_str().unwrap();
 let c=rusqlite::Connection::open(data.join("catalog.sqlite3")).unwrap();
 let count=|s:&str|c.query_row(&format!("SELECT count(*) FROM {s}"),[],|r|r.get::<_,i64>(0)).unwrap();
 let queued=cli(&["discovery","prepare",x,y,"--confirm"]);assert_eq!(queued["ok"],true,"{queued}");let task=queued["data"]["task_id"].as_str().unwrap();
 assert_eq!(count("scan_sessions"),0);
 let result=cli(&["discovery","run",task]);assert_eq!(result["ok"],true,"{result}");assert_eq!(result["data"]["status"],"completed","{result}");assert_eq!(result["data"]["results"].as_array().unwrap().len(),2,"{result}");
 assert_eq!(count("assets"),0);assert_eq!(count("scan_sessions"),2);
 let sid=result["data"]["results"][0]["session_id"].as_str().unwrap();
 let list=query("discovery.list",serde_json::json!({"session_id":sid,"root_id":x,"filter":{"kind":"project","include_local_labels":true}}));assert_eq!(list["data"]["total_matches"],2,"{list}");
 let rev=list["data"]["revision"].as_i64().unwrap();let selection=serde_json::json!({"session_id":sid,"root_id":x,"filter":{"kind":"project","include_local_labels":true},"expected_revision":rev});
 let plan=cli(&["review","preview",&serde_json::json!({"selection":selection,"action":"accept"}).to_string()]);
 assert_eq!(plan["ok"],true,"{plan}");assert_eq!(plan["data"]["eligible_before_disk_check"],2,"{plan}");
 assert_eq!(count("backup_records"),0);assert_eq!(count("assets"),0);
 let digest=plan["data"]["digest"].as_str().unwrap();
 std::fs::rename(&lost,temp.join("gone")).unwrap();
 let req=serde_json::json!({"selection":selection,"action":"accept","digest":digest,"confirm":true});
 let applied=cli(&["review","apply",&req.to_string()]);assert_eq!(applied["ok"],true,"{applied}");assert_eq!(applied["data"]["succeeded"].as_array().unwrap().len(),1,"{applied}");assert_eq!(applied["data"]["failed"].as_array().unwrap().len(),1,"{applied}");assert_eq!(count("assets"),1);assert_eq!(count("backup_records"),1);
 let found=cli(&["search","CourseTool"]);assert_eq!(found["data"]["total_assets"],1,"{found}");
 let aid=found["data"]["items"][0]["id"].as_str().unwrap();let info=cli(&["asset","show",aid]);let version=info["data"]["revision"].as_i64().unwrap().to_string();
 let edit=cli(&["asset","edit",aid,&version,r#"{"primary_purpose":"人工确认：课程复习","tags":["课程"]}"#]);assert_eq!(edit["ok"],true,"{edit}");
 let new=cli(&["discovery","prepare",x,"--confirm"]);let t=new["data"]["task_id"].as_str().unwrap();let re=cli(&["discovery","run",t]);assert_eq!(re["data"]["status"],"completed","{re}");let s=re["data"]["results"][0]["session_id"].as_str().unwrap();
 let list=query("discovery.list",serde_json::json!({"session_id":s,"root_id":x,"filter":{"kind":"project","include_local_labels":true}}));
 let sel=serde_json::json!({"session_id":s,"root_id":x,"filter":{"kind":"project","include_local_labels":true},"expected_revision":list["data"]["revision"]});
 let p=cli(&["review","preview",&serde_json::json!({"selection":sel,"action":"accept"}).to_string()]);assert_eq!(p["ok"],true,"{p}");
 let app=cli(&["review","apply",&serde_json::json!({"selection":sel,"action":"accept","digest":p["data"]["digest"],"confirm":true}).to_string()]);
 assert_eq!(app["ok"],true,"{app}");assert_eq!(count("assets"),1);
 let again=cli(&["asset","show",aid]);assert_eq!(again["data"]["primary_purpose"],"人工确认：课程复习","{again}");assert_eq!(again["data"]["tags"],serde_json::json!(["课程"]));
 let before:i64=count("scan_sessions");
 let q=cli(&["discovery","prepare",x,y,"--confirm"]);let tid=q["data"]["task_id"].as_str().unwrap();
 let cancel=cli(&["discovery","cancel",tid]);assert_eq!(cancel["data"]["status"],"canceled");assert_eq!(cli(&["discovery","run",tid])["ok"],false);assert_eq!(count("scan_sessions"),before);
 drop(c);std::fs::remove_dir_all(temp).unwrap();
}

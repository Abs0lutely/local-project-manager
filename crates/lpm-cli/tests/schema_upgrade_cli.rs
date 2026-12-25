use rusqlite::Connection;
use serde_json::Value;
use std::{fs,path::Path,process::Command};
const V1:&str=include_str!("../../../migrations/001.sql");
fn call(d:&Path,args:&[&str])->(i32,Value){
    let out=Command::new(env!("CARGO_BIN_EXE_lpm")).arg("--json").arg("--data-dir").arg(d).args(args).output().unwrap();
    (out.status.code().unwrap(),serde_json::from_slice(&out.stdout).unwrap())
}
#[test]
fn cli_read_is_nonmutating_and_explicit_upgrade_works(){
    let dir=std::env::temp_dir().join(format!("lpm-migration-cli-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();let d=dir.as_path();
    let c=Connection::open(d.join("catalog.sqlite3")).unwrap();
    c.execute_batch(V1).unwrap();c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('asset','asset','Fixture','project','t','t')",[]).unwrap();drop(c);
    let (code,h)=call(d,&["health"]);assert_eq!(code,0);assert_eq!(h["data"]["schema_version"],1);assert!(!d.join("backups").exists());
    let (code,e)=call(d,&["upgrade"]);assert_eq!(code,5);assert_eq!(e["error"]["code"],"ERR_CONFIRM_REQUIRED");assert!(!d.join("backups").exists());
    let (code,u)=call(d,&["upgrade","--confirm"]);assert_eq!(code,0);assert_eq!(u["data"]["schema_version"],9);assert_eq!(u["data"]["migrated"],true);
    assert_eq!(call(d,&["search","Fixture"]).1["data"]["items"][0]["id"],"asset");
    assert_eq!(call(d,&["upgrade","--confirm"]).1["data"]["migrated"],false);
    assert_eq!(fs::read_dir(d.join("backups")).unwrap().count(),1);
    fs::remove_dir_all(&dir).unwrap();
}

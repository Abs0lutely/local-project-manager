// Native desktop dispatch using independently compiled CLI + inert layout.
use std::{fs,path::Path,process::Command};
use lpm_desktop::dispatch;
use serde_json::{json,Value};
fn cli(d:&Path,args:&[&str])->Value{let exe=std::env::var("PANDIAN_TEST_LPM").unwrap();let out=Command::new(exe).arg("--json").arg("--data-dir").arg(d).args(args).output().unwrap();let v:Value=serde_json::from_slice(&out.stdout).unwrap();assert_eq!(v["ok"],true,"{v}");v["data"].clone()}
fn rpc(d:&Path,m:&str,p:Value)->Value{dispatch(d,json!({"jsonrpc":"2.0","id":1,"method":m,"params":p}))}
#[test]
fn config_probe_native_allowlist_and_explicit_request(){
 let t=tempfile::tempdir().unwrap();let d=t.path().join("db");fs::create_dir(&d).unwrap();cli(&d,&["init"]);
 let root=t.path().join("scope");let r=root.join("Example");for p in ["app","runtime/bin/server","runtime/lib"]{fs::create_dir_all(r.join(p)).unwrap();}
 for p in ["App.exe","runtime/bin/jli.dll","runtime/bin/server/jvm.dll","runtime/lib/modules"]{fs::write(r.join(p),b"INERT no run").unwrap()}
 fs::write(r.join("runtime/release"),b"JAVA_VERSION=\"21.0.5\"\nMODULES=\"java.base java.desktop\"\n").unwrap();
 fs::write(r.join("app/App.cfg"),b"[Application]\napp.runtime=$ROOTDIR/runtime\n[JavaOptions]\njava-options=-Dprivate=V121_PRIVATE_SENTINEL\n").unwrap();
 let n=cli(&d,&["root","add",root.to_str().unwrap(),"--depth","32"]);let rid=n["root_id"].as_str().unwrap();
 let s=cli(&d,&["discovery","scan",rid,"--confirm"]);let sid=s["session_id"].as_str().unwrap();
 let status=rpc(&d,"java_runtime.status",json!({"root_id":rid,"session_id":sid,"include_local_labels":true}));assert_eq!(status["result"]["state"],"observed","{status}");
 let z=&status["result"]["items"][0];assert_eq!(z["layout"]["configuration_contents_read"],false);
 let mut p=json!({"root_id":rid,"session_id":sid,"proposal_id":z["proposal_id"],"launcher_path":z["layout"]["launchers"][0]["entry"]["path"],"expected_revision":status["result"]["revision"],"include_local_labels":true,"confirm_read_runtime_field":false});
 let before=fs::read(d.join("catalog.sqlite3")).unwrap();
 let v=rpc(&d,"java_runtime.config_probe",p.clone());assert_eq!(v["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
 p["confirm_read_runtime_field"]=json!(true);let mut extra=p.clone();extra["path"]=json!("C:/unrelated");assert_eq!(rpc(&d,"java_runtime.config_probe",extra)["error"]["code"],-32602);
 let mut wrong=p.clone();wrong["launcher_path"]=json!("../outside");assert!(rpc(&d,"java_runtime.config_probe",wrong)["error"].is_object());
 let v=rpc(&d,"java_runtime.config_probe",p);assert_eq!(v["result"]["state"],"explicit_same_image","{v}");assert_eq!(v["result"]["runtime_verified"],false);assert!(!v.to_string().contains("V121_PRIVATE_SENTINEL"));
 assert_eq!(before,fs::read(d.join("catalog.sqlite3")).unwrap());
}

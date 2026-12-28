//! First narrow Node source-project root subtype on the existing project-name rows.
use pandian_recognize_m1_dev::node_manifest as manifest;
use serde_json::{json,Value};
use std::path::Path;
pub(crate) const POLICY:&str="node_package_source_structure_v1";
const MAX_PROBES:usize=128;
fn ancestor(parent:&str,path:&str)->bool{parent=="."||parent==path||path.strip_prefix(parent).is_some_and(|x|x.starts_with('/'))}
fn blocked(path:&str)->bool{path.split('/').any(|s|matches!(s.to_ascii_lowercase().as_str(),"node_modules"|"bower_components"|"jspm_packages"|".pnpm"|".pnpm-store"|"pnpm-store"|"vendor"|"target"|"site-packages"|"venv"|".venv"|"dist"|"build"|"out"|"generated"|"cache"|".cache"|"coverage"|".next"|".nuxt"|".output"|".git"|".obsidian"|"resources"|"plugins"|"app.asar"|"app.asar.unpacked"))}
fn node_marker<'a>(candidate:&'a Value,path:&str)->Option<&'a Value>{
    let expected=if path=="."{"package.json".to_owned()}else{format!("{path}/package.json")};
    candidate["evidence"].as_array()?.iter().find(|v|v["kind"]=="manifest_name"&&v["relative_path"]==expected)
}
fn eligibility(report:&Value,group:&Value,path:&str)->Result<u64,&'static str>{
    if blocked(path){return Err("node_ambiguous_context")}
    // Existing resource/bundle evidence overrides an ambiguous developer-name
    // hint in the same or descendant directory, including unresolved roots.
    if ["resource_collections","bundle_collections"].iter().any(|key|
        report[*key]["items"].as_array().is_some_and(|items|items.iter().any(|i|
            i["relative_root"].as_str().is_some_and(|p|ancestor(p,path))))){return Err("node_ambiguous_context")}
    if report["automatic_installed_classification"]["groups"].as_array().is_some_and(|items|items.iter().any(|i|
        i["category"]=="installed"&&i["relative_root"].as_str().is_some_and(|p|ancestor(p,path)))){return Err("node_ambiguous_context")}
    let candidates=report["projects"]["candidates"].as_array().ok_or("node_missing_observation")?;
    let candidate=candidates.iter().find(|c|c["relative_root"]==path).ok_or("node_missing_observation")?;
    let marker=node_marker(candidate,path).ok_or("node_missing_manifest")?;
    if candidate["direct_coverage"]!="completed"||candidate["observed_gap_in_subtree"]!=false||
        candidate["possible_embedded_layout_name"]!=false||candidate["nested_candidate_ancestor"]!=Value::Null{return Err("node_incomplete_or_embedded")}
    if group["members"].as_array().is_some_and(|members|members.iter().any(|m|{
        let Some(p)=m["relative_root"].as_str()else{return true};
        p!=path&&candidates.iter().any(|c|c["relative_root"]==p&&node_marker(c,p).is_some())
    })){return Err("node_nested_package_unconfirmed")}
    let disk=report["software_groups"]["boundary_policy"]=="windows_drive_root_isolated";
    if ["candidates","deferred"].iter().any(|key|report["software_candidates"][*key].as_array().into_iter().flatten().any(|r|{
        r["relative_root"].as_str().is_some_and(|p|!(disk&&p==".")&&ancestor(p,path))&&r["non_auxiliary_exe_names"].as_u64().is_some_and(|n|n>0)
    })){return Err("node_ambiguous_context")}
    marker["size_bytes"].as_u64().filter(|n|*n>0&&*n<=manifest::MAX_MANIFEST_BYTES as u64).ok_or("node_manifest_budget")
}
pub(crate) fn classify(root:&Path,instance:&str,report:&Value)->Value{
    classify_stoppable(root,instance,report,None)
}
pub(crate) fn classify_stoppable(root:&Path,instance:&str,report:&Value,stop:Option<&crate::volume_project_preview::ScanCancellation>)->Value{
    let mut rows=Vec::new();let mut attempts=0;
    if let Some(groups)=report["project_groups"]["groups"].as_array(){
        for g in groups{
            if crate::volume_project_preview::scan_requested(stop){break;}
            let Some(path)=g["relative_root"].as_str()else{continue};
            let result=match eligibility(report,g,path){
                Err(e)=>Err(e),
                Ok(_) if attempts>=MAX_PROBES=>Err("node_probe_budget"),
                Ok(size)=>{
                    attempts+=1;
                    pandian_scanner::node_project_structure::verify(root,&report["inventory"]["root_identity"],instance,path,size,|bytes|{
                        let p=manifest::parse(bytes)?;
                        Ok(pandian_scanner::node_project_structure::Plan{package:p.package,private:p.private,metadata_basis:p.metadata_basis,
                            targets:p.targets.into_iter().map(|t|(t.path,t.basis)).collect()})
                    })
                }
            };
            rows.push(match result{
                Ok(proof)=>json!({"relative_root":path,"category":"project","reason":"verified_node_package_source_root","proof":proof}),
                Err(reason)=>json!({"relative_root":path,"category":"unclassified","reason":reason})
            });
        }
    }
    json!({"policy":POLICY,"attempted":attempts,"limit":MAX_PROBES,"groups":rows})
}
pub(crate) fn valid(row:&Value,root:&Value)->bool{
    let p=&row["proof"];let m=&p["manifest"];let s=&p["source_target"];let v=&p["vite_layout"];
    let local=|id:&Value|id["volume_id"]==root["volume_id"]&&id["file_id"].as_str().is_some_and(|v|!v.is_empty());
    let witness=|x:&Value|local(&x["identity"])&&x["size_bytes"].as_u64().is_some_and(|n|n>0);
    let vite=s["basis"]=="vite_layout";
    row["category"]=="project"&&row["reason"]=="verified_node_package_source_root"&&
    p["package_name"].as_str().is_some_and(manifest::package_name)&&local(&p["directory_identity"])&&p["directory_stamp"]["identity"]==p["directory_identity"]&&
    (p["private"].is_boolean()||p["private"].is_null())&&matches!(p["metadata_basis"].as_str(),Some("private"|"version"|"scripts"|"dependencies"|"type"))&&
    witness(m)&&witness(s)&&m["identity"]!=s["identity"]&&m["path"]=="package.json"&&m["size_bytes"].as_u64().is_some_and(|n|n<=manifest::MAX_MANIFEST_BYTES as u64)&&
    m["sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')))&&
    s["relative_path"].as_str().is_some_and(manifest::source_path)&&matches!(s["basis"].as_str(),Some("main"|"module"|"bin"|"exports"|"script_start"|"script_dev"|"default_src"|"vite_layout"))&&
    (if vite{v["contents_read"]==false&&witness(&v["config"])&&witness(&v["html"])&&v["html"]["relative_path"]=="index.html"&&
        matches!(v["config"]["relative_path"].as_str(),Some("vite.config.ts"|"vite.config.js"|"vite.config.mjs"|"vite.config.mts"|"vite.config.cjs"|"vite.config.cts"))}else{v.is_null()})&&
    p["manifest_text_retained"]==false&&p["source_contents_read"]==false&&p["execution_verified"]==false
}

#[cfg(all(test,target_os="linux"))]
mod tests{
 use super::*;
 use crate::{connection,provisional_library::QualificationCatalog};
 use std::{fs,os::{fd::AsRawFd,unix::fs::{symlink,PermissionsExt}}};
 const GOOD:&str=r#"{"name":"main-app","private":true,"main":"./src/index.js","description":"PRIVATE_PACKAGE_TEXT_NOT_RETAINED"}"#;
 fn layout(root:&Path,relative:&str,manifest:&str,source:Option<&str>){
    let p=root.join(relative);fs::create_dir_all(&p).unwrap();fs::write(p.join("package.json"),manifest).unwrap();
    if let Some(s)=source{let file=p.join(s);fs::create_dir_all(file.parent().unwrap()).unwrap();fs::write(&file,b"export const a=1; // PRIVATE_NODE_SOURCE_NOT_READ").unwrap();fs::set_permissions(&file,fs::Permissions::from_mode(0)).unwrap();}
 }
 fn python(root:&Path,relative:&str){
    let p=root.join(relative);fs::create_dir_all(p.join(".git")).unwrap();fs::write(p.join(".git/HEAD"),b"ref: refs/heads/main\n").unwrap();
    fs::write(p.join("requirements.txt"),b"fastapi==0.1\nuvicorn>=0.2").unwrap();fs::write(p.join("README.md"),b"fixture").unwrap();
    fs::write(p.join("web.py"),b"import fastapi\ndef index():\n    return 1\n").unwrap();
 }
 fn rust(root:&Path,relative:&str){
    let p=root.join(relative);fs::create_dir_all(p.join("src")).unwrap();fs::write(p.join("Cargo.toml"),b"[package]\nname='rust_fixture'\nversion='0.1.0'").unwrap();
    fs::write(p.join("src/lib.rs"),b"pub fn demo(){}").unwrap();
 }
 fn pe()->Vec<u8>{
    let mut x=vec![0u8;256];x[..2].copy_from_slice(b"MZ");x[60..64].copy_from_slice(&64u32.to_le_bytes());
    x[64..68].copy_from_slice(b"PE\0\0");x[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    x[70..72].copy_from_slice(&1u16.to_le_bytes());x[84..86].copy_from_slice(&112u16.to_le_bytes());x[88..90].copy_from_slice(&0x20bu16.to_le_bytes());x
 }
 fn observe(root:&Path)->(crate::shallow_project_preview::TrustedShallowReport,String){
    let id=pandian_scanner::observe_item_identity(root).unwrap();let h=fs::File::open(root).unwrap();
    let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
    let mut report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();
    report.classify_python_projects(root,Some(&instance));report.classify_rust_projects(root,&instance);report.classify_node_projects(root,&instance);
    (report,instance)
 }
 #[test]fn s6b_generated_and_package_store_roots_never_eligible(){
    for path in ["web/.next/standalone","out/package","generated/pkg",".pnpm-store/dep","app/resources/pkg","app.asar.unpacked/pkg","foo/.output/server","app/node_modules/lib","coverage/report"]{assert!(blocked(path),"{path}");}
    assert!(!blocked("workspace/web-app"));
 }
 #[test]fn s6b_real_node_metadata_roots_persist_three_languages_one_group(){
    let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
    fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
    layout(&root,"Main",GOOD,Some("src/index.js"));
    layout(&root,"Start",r#"{"name":"start-app","scripts":{"start":"node src/server.mjs"}}"#,Some("src/server.mjs"));
    layout(&root,"Default",r#"{"name":"default-app","private":true}"#,Some("src/index.ts"));
    let vite=r#"{"name":"vite-app","private":true,"scripts":{"dev":"vite"},"devDependencies":{"vite":"^6"}}"#;
    layout(&root,"Vite",vite,Some("src/main.tsx"));
    fs::write(root.join("Vite/vite.config.ts"),b"PRIVATE_VITE_CONFIG_NOT_READ").unwrap();fs::write(root.join("Vite/index.html"),b"PRIVATE_HTML_NOT_READ").unwrap();
    fs::set_permissions(root.join("Vite/vite.config.ts"),fs::Permissions::from_mode(0)).unwrap();fs::set_permissions(root.join("Vite/index.html"),fs::Permissions::from_mode(0)).unwrap();
    layout(&root,"siblings/Alpha",r#"{"name":"alpha","version":"1.0.0","module":"src/index.js"}"#,Some("src/index.js"));
    layout(&root,"siblings/Beta",r#"{"name":"@scope/beta","private":true,"bin":{"beta":"cli/run.ts"}}"#,Some("cli/run.ts"));
    fs::write(root.join("siblings/Alpha/.git"),b"gitdir: ../worktree").unwrap();fs::write(root.join("siblings/Beta/.git"),b"gitdir: ../worktree").unwrap();
    layout(&root,"Triple",GOOD,Some("src/index.js"));python(&root,"Triple");rust(&root,"Triple");
    python(&root,"Python");rust(&root,"Rust");
    layout(&root,"Duplicate",r#"{"name":"x","name":"y","private":true,"main":"src/index.js"}"#,Some("src/index.js"));
    layout(&root,"Malformed","not JSON",Some("src/index.js"));
    layout(&root,"NoSource",GOOD,None);
    layout(&root,"Generated",r#"{"name":"generated","private":true,"main":"dist/index.js"}"#,Some("dist/index.js"));
    layout(&root,"Escapes",r#"{"name":"escape","private":true,"main":"../index.js"}"#,Some("src/index.js"));
    layout(&root,"External",r#"{"name":"external","private":true,"main":"C:\\other.js"}"#,Some("src/index.js"));
    layout(&root,"Dynamic",r#"{"name":"dynamic","private":true,"scripts":{"start":"npm run other && node src/index.js"}}"#,Some("src/index.js"));
    layout(&root,"NoMetadata",r#"{"name":"nometa","main":"src/index.js"}"#,Some("src/index.js"));
    layout(&root,"Link",GOOD,None);fs::create_dir(root.join("Link/src")).unwrap();symlink(root.join("Main/src/index.js"),root.join("Link/src/index.js")).unwrap();
    layout(&root,"Workspace",r#"{"name":"workspace","private":true,"workspaces":["packages/*"]}"#,None);
    layout(&root,"Nested",r#"{"name":"nested","private":true,"workspaces":["child"]}"#,None);layout(&root,"Nested/child",GOOD,Some("src/index.js"));
    layout(&root,"Exports",r#"{"name":"conditional","version":"1.0.0","exports":{"import":"./src/index.js"}}"#,Some("src/index.js"));
    layout(&root,"ViteNoConfig",vite,Some("src/main.tsx"));
    layout(&root,"node_modules/Dep",GOOD,Some("src/index.js"));layout(&root,"vendor/Dep",GOOD,Some("src/index.js"));
    layout(&root,"a/b/c/d/Deep",GOOD,Some("src/index.js"));
    fs::create_dir(root.join("LockOnly")).unwrap();fs::write(root.join("LockOnly/package-lock.json"),b"{}").unwrap();fs::write(root.join("LockOnly/README.md"),b"readme").unwrap();
    layout(&root,"InstalledLike/plugins/Plugin",GOOD,Some("src/index.js"));fs::write(root.join("InstalledLike/App.exe"),pe()).unwrap();
    layout(&root,"Vault",GOOD,Some("src/index.js"));fs::create_dir(root.join("Vault/.obsidian")).unwrap();fs::write(root.join("Vault/.obsidian/app.json"),b"config").unwrap();fs::write(root.join("Vault/note.md"),b"note").unwrap();
    layout(&root,"Bundle",GOOD,Some("src/index.js"));fs::create_dir_all(root.join("Bundle/runtime")).unwrap();fs::create_dir(root.join("Bundle/models")).unwrap();
    fs::write(root.join("Bundle/runtime/python.exe"),pe()).unwrap();fs::write(root.join("Bundle/start.bat"),br"runtime\python.exe webui.py --model-dir models").unwrap();fs::write(root.join("Bundle/webui.py"),b"source").unwrap();fs::write(root.join("Bundle/models/weight.pth"),b"fixture").unwrap();
    let (observed,instance)=observe(&root);let r=observed.as_json();let rows=r["automatic_node_classification"]["groups"].as_array().unwrap();
    for p in ["Main","Start","Default","Vite","siblings/Alpha","siblings/Beta","Triple"]{assert!(rows.iter().any(|x|x["relative_root"]==p&&x["category"]=="project"),"{p}: {rows:?}");}
    for p in ["Duplicate","Malformed","NoSource","Generated","Escapes","External","Dynamic","NoMetadata","Link","Workspace","Nested","Exports","ViteNoConfig","Vault","Bundle"]{assert!(rows.iter().any(|x|x["relative_root"]==p&&x["category"]=="unclassified"),"{p}: {rows:?}");}
    let verified:Vec<_>=rows.iter().filter(|i|i["category"]=="project").collect();assert_eq!(verified.len(),7);
    assert!(verified.iter().all(|p|p["proof"]["source_contents_read"]==false&&p["proof"]["manifest_text_retained"]==false&&p["proof"]["execution_verified"]==false));
    assert!(!r["automatic_node_classification"].to_string().contains("PRIVATE_NODE_SOURCE_NOT_READ"));assert!(!r["automatic_node_classification"].to_string().contains("PRIVATE_PACKAGE_TEXT_NOT_RETAINED"));assert!(!r["automatic_node_classification"].to_string().contains("PRIVATE_VITE_CONFIG_NOT_READ"));
    assert!(verified.iter().any(|i|i["relative_root"]=="Vite"&&i["proof"]["source_target"]["basis"]=="vite_layout"&&i["proof"]["vite_layout"]["contents_read"]==false));
    // Authentic root/files above with an injected installed context; no
    // synthetic registry row is persisted or claimed to be Windows evidence.
    let mut installed_context=r.clone();installed_context["automatic_installed_classification"]=json!({"groups":[{"relative_root":"Main","category":"installed"}]});
    assert!(classify(&root,&instance,&installed_context)["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="Main"&&x["category"]=="unclassified"&&x["reason"]=="node_ambiguous_context"));
    assert!(r["automatic_project_classification"]["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="Triple"&&x["category"]=="project"));
    assert!(r["automatic_rust_classification"]["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="Triple"&&x["category"]=="project"));
    crate::initialize(&data).unwrap();let c=connection(&data,true).unwrap();c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','app','keep me','now','now')",[]).unwrap();drop(c);
    let cat=QualificationCatalog::open(&data).unwrap();let saved=cat.save(&observed).unwrap();assert_eq!(saved["inserted"],saved["candidates_observed"]);
    let normal=cat.list_normal_roles().unwrap();let items=normal["items"].as_array().unwrap();
    assert_eq!(items.iter().filter(|x|x.get("automatic_node_role").is_some()).count(),7);
    for p in ["Main","Start","Default","Vite","siblings/Alpha","siblings/Beta","Triple"]{assert_eq!(items.iter().filter(|x|x["relative_group_path"]==p).count(),1);}
    let triple=items.iter().find(|x|x["relative_group_path"]=="Triple").unwrap();assert!(triple.get("automatic_node_role").is_some()&&triple.get("automatic_rust_role").is_some()&&triple["group_evidence"]["automatic_classification"]["category"]=="project");
    assert!(items.iter().any(|x|x["relative_group_path"]=="Vault"&&x["category"]=="resource"));
    assert!(items.iter().any(|x|x["relative_group_path"]=="Bundle"&&x["category"]=="bundle"));
    let ids:std::collections::BTreeSet<_>=items.iter().filter(|x|x.get("automatic_node_role").is_some()).map(|x|x["provisional_id"].to_string()).collect();assert_eq!(ids.len(),7);
    drop(cat);let cat=QualificationCatalog::open(&data).unwrap();assert_eq!(cat.list_normal_roles().unwrap(),normal);
    assert_eq!(cat.save(&observe(&root).0).unwrap()["inserted"],0);
    let current=cat.list_normal_roles().unwrap();assert_eq!(current["items"].as_array().unwrap().iter().filter(|x|x.get("automatic_node_role").is_some()).map(|x|x["provisional_id"].to_string()).collect::<std::collections::BTreeSet<_>>(),ids);
    let c=connection(&data,false).unwrap();assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep me");
    assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),11);
    println!("S6B_NORMAL_LIST={current}");
    let selected=observe(&root.join("Main")).0;assert!(selected.as_json()["automatic_node_classification"]["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="."&&x["category"]=="project"));
    let old=current["items"].as_array().unwrap().iter().find(|x|x["relative_group_path"]=="Main").unwrap();let id=old["provisional_id"].clone();let basis=old["automatic_node_role"]["basis_report_digest"].clone();
    cat.save(&crate::shallow_project_preview::observe_shallow_report(&root).unwrap()).unwrap();let historical=cat.list_normal_roles().unwrap();
    let prior=historical["items"].as_array().unwrap().iter().find(|x|x["relative_group_path"]=="Main").unwrap();assert_eq!(prior["provisional_id"],id);assert_eq!(prior["automatic_node_role"]["basis_report_digest"],basis);assert_ne!(prior["last_report_digest"],basis);
    fs::write(root.join("Main/package.json"),b"not JSON anymore").unwrap();cat.save(&observe(&root).0).unwrap();
    let later=cat.list_normal_roles().unwrap();let pending=later["items"].as_array().unwrap().iter().find(|x|x["relative_group_path"]=="Main").unwrap();
    assert_eq!(pending["provisional_id"],id);assert!(pending.get("automatic_node_role").is_none());assert_eq!(pending["group_evidence"]["automatic_node_classification"]["category"],"unclassified");
    assert!(later["reports"].as_array().unwrap().iter().any(|r|r["report_digest"]==basis));
 }
}

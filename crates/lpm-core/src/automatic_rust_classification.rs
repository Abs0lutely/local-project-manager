//! First narrow Rust package root subtype on the existing project-name rows.
use pandian_recognize_m1_dev::cargo_manifest as manifest;
use serde_json::{json,Value};
use std::path::Path;
pub(crate) const POLICY:&str="rust_cargo_package_structure_v1";
const MAX_PROBES:usize=128;
fn ancestor(parent:&str,path:&str)->bool{parent=="."||parent==path||path.strip_prefix(parent).is_some_and(|x|x.starts_with('/'))}
fn blocked(path:&str)->bool{path.split('/').any(|s|matches!(s.to_ascii_lowercase().as_str(),"node_modules"|"vendor"|"target"|"site-packages"|"venv"|".venv"|"dist"|"build"|"cache"|".cache"|".git"|".obsidian"|"resources"|"plugins"))}
fn cargo_marker<'a>(candidate:&'a Value,path:&str)->Option<&'a Value>{
    let expected=if path=="."{"Cargo.toml".to_owned()}else{format!("{path}/Cargo.toml")};
    candidate["evidence"].as_array()?.iter().find(|v|v["kind"]=="manifest_name"&&v["relative_path"]==expected)
}
fn eligibility(report:&Value,group:&Value,path:&str)->Result<u64,&'static str>{
    if blocked(path){return Err("cargo_ambiguous_context")}
    // Existing resource/bundle evidence overrides an ambiguous developer-name
    // hint in the same or descendant directory, including unresolved roots.
    if ["resource_collections","bundle_collections"].iter().any(|key|
        report[*key]["items"].as_array().is_some_and(|items|items.iter().any(|i|
            i["relative_root"].as_str().is_some_and(|p|ancestor(p,path))))){return Err("cargo_ambiguous_context")}
    let candidates=report["projects"]["candidates"].as_array().ok_or("cargo_missing_observation")?;
    let candidate=candidates.iter().find(|c|c["relative_root"]==path).ok_or("cargo_missing_observation")?;
    let marker=cargo_marker(candidate,path).ok_or("cargo_missing_manifest")?;
    if candidate["direct_coverage"]!="completed"||candidate["observed_gap_in_subtree"]!=false||
        candidate["possible_embedded_layout_name"]!=false||candidate["nested_candidate_ancestor"]!=Value::Null{return Err("cargo_incomplete_or_embedded")}
    if group["members"].as_array().is_some_and(|members|members.iter().any(|m|{
        let Some(p)=m["relative_root"].as_str()else{return true};
        p!=path&&candidates.iter().any(|c|c["relative_root"]==p&&cargo_marker(c,p).is_some())
    })){return Err("cargo_nested_package_unconfirmed")}
    let disk=report["software_groups"]["boundary_policy"]=="windows_drive_root_isolated";
    if ["candidates","deferred"].iter().any(|key|report["software_candidates"][*key].as_array().into_iter().flatten().any(|r|{
        r["relative_root"].as_str().is_some_and(|p|!(disk&&p==".")&&ancestor(p,path))&&r["non_auxiliary_exe_names"].as_u64().is_some_and(|n|n>0)
    })){return Err("cargo_ambiguous_context")}
    marker["size_bytes"].as_u64().filter(|n|*n>0&&*n<=manifest::MAX_MANIFEST_BYTES as u64).ok_or("cargo_manifest_budget")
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
                Ok(_) if attempts>=MAX_PROBES=>Err("cargo_probe_budget"),
                Ok(size)=>{
                    attempts+=1;
                    pandian_scanner::cargo_project_structure::verify(root,&report["inventory"]["root_identity"],instance,path,size,|bytes|{
                        let p=manifest::parse(bytes)?;
                        Ok(pandian_scanner::cargo_project_structure::Plan{package:p.package,workspace_declared:p.workspace_declared,
                            targets:p.targets.into_iter().map(|t|(t.path,t.kind,t.basis)).collect()})
                    })
                }
            };
            rows.push(match result{
                Ok(proof)=>json!({"relative_root":path,"category":"project","reason":"verified_rust_cargo_source_root","proof":proof}),
                Err(reason)=>json!({"relative_root":path,"category":"unclassified","reason":reason})
            });
        }
    }
    json!({"policy":POLICY,"attempted":attempts,"limit":MAX_PROBES,"groups":rows})
}
pub(crate) fn valid(row:&Value,root:&Value)->bool{
    let p=&row["proof"];let m=&p["manifest"];let s=&p["source_target"];
    let local=|id:&Value|id["volume_id"]==root["volume_id"]&&id["file_id"].as_str().is_some_and(|v|!v.is_empty());
    row["category"]=="project"&&row["reason"]=="verified_rust_cargo_source_root"&&
    p["package_name"].as_str().is_some_and(manifest::package_name)&&local(&p["directory_identity"])&&
    p["directory_stamp"]["identity"]==p["directory_identity"]&&local(&m["identity"])&&local(&s["identity"])&&m["identity"]!=s["identity"]&&
    m["path"]=="Cargo.toml"&&m["size_bytes"].as_u64().is_some_and(|n|n>0&&n<=manifest::MAX_MANIFEST_BYTES as u64)&&
    m["sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')))&&
    s["relative_path"].as_str().is_some_and(manifest::target_path)&&matches!(s["kind"].as_str(),Some("lib"|"bin"))&&
    (s["basis"]=="explicit"||s["basis"]=="default"&&((s["kind"]=="lib"&&s["relative_path"]=="src/lib.rs")||(s["kind"]=="bin"&&s["relative_path"]=="src/main.rs")))&&
    s["size_bytes"].as_u64().is_some_and(|n|n>0)&&p["workspace_declared"].is_boolean()&&p["workspace_members_verified"]==false&&
    p["manifest_text_retained"]==false&&p["source_contents_read"]==false&&p["execution_verified"]==false
}

#[cfg(all(test,target_os="linux"))]
mod tests{
    use super::*;
    use crate::{connection,provisional_library::QualificationCatalog};
    use std::{fs,os::{fd::AsRawFd,unix::fs::{symlink,PermissionsExt}}};
    const GOOD:&str="[package]\nname='crate_demo'\nversion='0.1.0'\ndescription='PRIVATE_MANIFEST_TEXT_NOT_RETAINED'\n";
    fn layout(root:&Path,relative:&str,manifest:&str,src:Option<&str>){
        let p=root.join(relative);fs::create_dir_all(&p).unwrap();fs::write(p.join("Cargo.toml"),manifest).unwrap();
        if let Some(s)=src{
            let target=p.join(s);fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target,b"fn main() {} // PRIVATE_RUST_SOURCE_BODY_NOT_READ").unwrap();
            fs::set_permissions(&target,fs::Permissions::from_mode(0)).unwrap();
        }
    }
    fn python(root:&Path,relative:&str){
        let p=root.join(relative);fs::create_dir_all(p.join(".git")).unwrap();
        fs::write(p.join(".git/HEAD"),b"ref: refs/heads/main\n").unwrap();
        fs::write(p.join("requirements.txt"),b"fastapi==0.1\nuvicorn>=0.2").unwrap();
        fs::write(p.join("README.md"),b"fixture").unwrap();fs::write(p.join("web.py"),b"import fastapi\ndef index():\n    return 1\n").unwrap();
    }
    fn scan(root:&Path)->crate::shallow_project_preview::TrustedShallowReport{
        let id=pandian_scanner::observe_item_identity(root).unwrap();let h=fs::File::open(root).unwrap();
        let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
        let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
        let mut report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();
        report.classify_python_projects(root,Some(&instance));report.classify_rust_projects(root,&instance);report
    }
    #[test]fn s6a_real_manifest_metadata_roots_keep_old_python_and_vault(){
        let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
        fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
        layout(&root,"Default",GOOD,Some("src/main.rs"));
        layout(&root,"Library",GOOD,Some("src/lib.rs"));
        layout(&root,"Explicit","[package]\nname='explicit_app'\nautobins=false\nautolib=false\n[[bin]]\nname='custom'\npath='app/entry.rs'",Some("app/entry.rs"));
        layout(&root,"siblings/Alpha",GOOD,Some("src/main.rs"));
        layout(&root,"siblings/Beta","[package]\nname='beta'\n[lib]\npath='custom/lib.rs'",Some("custom/lib.rs"));
        // A Git worktree marker does not group sibling package roots.
        fs::write(root.join("siblings/Alpha/.git"),b"gitdir: ../external-worktree").unwrap();
        fs::write(root.join("siblings/Beta/.git"),b"gitdir: ../external-worktree").unwrap();
        python(&root,"Python");layout(&root,"Dual",GOOD,Some("src/lib.rs"));python(&root,"Dual");
        layout(&root,"Bad","[package]\nname='bad'\nname='duplicate'",Some("src/main.rs"));
        layout(&root,"NoSource",GOOD,None);
        layout(&root,"NoAuto","[package]\nname='no_auto'\nautobins=false\nautolib=false",Some("src/main.rs"));
        layout(&root,"Escapes","[package]\nname='no_escape'\n[lib]\npath='../outside.rs'",Some("src/main.rs"));
        layout(&root,"Virtual","[workspace]\nmembers=['member']",None);
        layout(&root,"Nested","[workspace]\nmembers=['member']",None);layout(&root,"Nested/member",GOOD,Some("src/lib.rs"));
        layout(&root,"External","[package]\nname='external'\nworkspace='..'",Some("src/lib.rs"));
        layout(&root,"Link",GOOD,None);fs::create_dir(root.join("Link/src")).unwrap();symlink(root.join("Default/src/main.rs"),root.join("Link/src/main.rs")).unwrap();
        layout(&root,"target/Build",GOOD,Some("src/main.rs"));layout(&root,"vendor/Dependency",GOOD,Some("src/main.rs"));
        layout(&root,"a/b/c/d/Deep",GOOD,Some("src/main.rs"));
        fs::create_dir(root.join("LockOnly")).unwrap();fs::write(root.join("LockOnly/Cargo.lock"),b"fake lock").unwrap();fs::write(root.join("LockOnly/README.md"),b"readme").unwrap();
        layout(&root,"Vault",GOOD,Some("src/main.rs"));fs::create_dir(root.join("Vault/.obsidian")).unwrap();fs::write(root.join("Vault/.obsidian/app.json"),b"config").unwrap();fs::write(root.join("Vault/note.md"),b"note").unwrap();
        let observed=scan(&root);let r=observed.as_json();
        let rows=r["automatic_rust_classification"]["groups"].as_array().unwrap();
        for p in ["Default","Library","Explicit","siblings/Alpha","siblings/Beta","Dual"]{
            assert!(rows.iter().any(|x|x["relative_root"]==p&&x["category"]=="project"),"{p}: {rows:?}");
        }
        for p in ["Bad","NoSource","NoAuto","Escapes","Virtual","Nested","External","Link","Vault"]{
            assert!(rows.iter().any(|x|x["relative_root"]==p&&x["category"]=="unclassified"),"{p}: {rows:?}");
        }
        assert!(!rows.iter().any(|x|x["category"]=="project"&&["target/Build","vendor/Dependency","a/b/c/d/Deep","LockOnly","Nested/member"].contains(&x["relative_root"].as_str().unwrap_or(""))));
        let positive:Vec<_>=rows.iter().filter(|i|i["category"]=="project").collect();assert_eq!(positive.len(),6);
        assert!(positive.iter().all(|p|p["proof"]["source_contents_read"]==false&&p["proof"]["manifest_text_retained"]==false&&p["proof"]["execution_verified"]==false));
        assert!(!r["automatic_rust_classification"].to_string().contains("PRIVATE_RUST_SOURCE_BODY_NOT_READ"));assert!(!r["automatic_rust_classification"].to_string().contains("PRIVATE_MANIFEST_TEXT_NOT_RETAINED"));
        assert!(r["automatic_project_classification"]["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="Python"&&x["category"]=="project"));
        assert!(r["automatic_project_classification"]["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="Dual"&&x["category"]=="project"));
        crate::initialize(&data).unwrap();
        let c=connection(&data,true).unwrap();c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','app','keep me','now','now')",[]).unwrap();drop(c);
        let cat=QualificationCatalog::open(&data).unwrap();let saved=cat.save(&observed).unwrap();assert_eq!(saved["inserted"],saved["candidates_observed"]);
        let normal=cat.list_normal_roles().unwrap();let items=normal["items"].as_array().unwrap();
        let rusty:Vec<_>=items.iter().filter(|x|x.get("automatic_rust_role").is_some()).collect();assert_eq!(rusty.len(),6);
        for p in ["Default","Library","Explicit","siblings/Alpha","siblings/Beta","Dual"]{assert_eq!(items.iter().filter(|x|x["relative_group_path"]==p).count(),1);}
        assert!(items.iter().any(|x|x["relative_group_path"]=="Python"&&x["group_evidence"]["automatic_classification"]["category"]=="project"));
        assert!(items.iter().any(|x|x["relative_group_path"]=="Dual"&&x["group_evidence"]["automatic_classification"]["category"]=="project"&&x.get("automatic_rust_role").is_some()));
        assert!(items.iter().any(|x|x["relative_group_path"]=="Vault"&&x["category"]=="resource"));
        let ids:std::collections::BTreeSet<_>=rusty.iter().map(|x|x["provisional_id"].to_string()).collect();
        assert_eq!(ids.len(),6);
        drop(cat);let cat=QualificationCatalog::open(&data).unwrap();assert_eq!(cat.list_normal_roles().unwrap(),normal);
        assert_eq!(cat.save(&scan(&root)).unwrap()["inserted"],0);
        let current=cat.list_normal_roles().unwrap();
        assert_eq!(current["items"].as_array().unwrap().iter().filter(|x|x.get("automatic_rust_role").is_some()).map(|x|x["provisional_id"].to_string()).collect::<std::collections::BTreeSet<_>>(),ids);
        let c=connection(&data,false).unwrap();assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep me");
        assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),11);
        println!("S6A_NORMAL_LIST={current}");
        // A selected physical package root is allowed without guessing its parent.
        let selected=scan(&root.join("Default"));
        assert!(selected.as_json()["automatic_rust_classification"]["groups"].as_array().unwrap().iter().any(|x|x["relative_root"]=="."&&x["category"]=="project"));
        let prior=current["items"].as_array().unwrap().iter().find(|x|x["relative_group_path"]=="Default").unwrap();
        let prior_id=prior["provisional_id"].clone();let basis=prior["automatic_rust_role"]["basis_report_digest"].clone();
        // A legacy name-only scan cannot re-validate Rust structure, but the
        // former proof remains available as explicitly historical evidence.
        let legacy=crate::shallow_project_preview::observe_shallow_report(&root).unwrap();
        cat.save(&legacy).unwrap();
        let historical=cat.list_normal_roles().unwrap();
        let previous=historical["items"].as_array().unwrap().iter().find(|x|x["relative_group_path"]=="Default").unwrap();
        assert_eq!(previous["provisional_id"],prior_id);assert_eq!(previous["automatic_rust_role"]["basis_report_digest"],basis);
        assert_ne!(previous["last_report_digest"],basis);
        // A fresh trusted structure scan that sees an invalid manifest must
        // withhold the previous automatic role while retaining the same row.
        fs::write(root.join("Default/Cargo.toml"),b"not a manifest").unwrap();
        cat.save(&scan(&root)).unwrap();let later=cat.list_normal_roles().unwrap();
        let old=later["items"].as_array().unwrap().iter().find(|x|x["relative_group_path"]=="Default").unwrap();
        assert_eq!(old["provisional_id"],prior_id);assert!(old.get("automatic_rust_role").is_none());
        assert_eq!(old["group_evidence"]["automatic_rust_classification"]["category"],"unclassified");
        assert!(later["reports"].as_array().unwrap().iter().any(|r|r["report_digest"]==basis));
    }
}

//! Minimal independent installed application subtype; no new candidate ID.
use serde_json::{json,Value};
use std::path::Path;
pub(crate) const POLICY:&str="installed_literal_app_paths_entry_v1";
fn words(s:&str)->Option<Vec<String>>{
    let s=s.trim();
    if s.is_empty()||s.chars().any(|c|c.is_control()||!(c.is_alphanumeric()||matches!(c,' '|'-'|'_'))){return None}
    let list:Vec<String>=s.split([' ','-','_']).filter(|s|!s.is_empty()).map(str::to_lowercase).collect();
    if list.is_empty()||list.iter().any(|s|matches!(s.as_str(),"runtime"|"redistributable"|"sdk"|"driver"|"service"|"helper"|"updater"|"update"|"bootstrapper"|"installer"|"uninstaller"|"setup"|"plugin"|"component"|"maintenance"|"daemon"|"broker")){return None}
    Some(list)
}
pub(crate) fn corresponding(product:&str,name:&str)->bool{
    let lower=name.to_lowercase();
    let Some(stem)=lower.strip_suffix(".exe")else{return false};
    if ["unins","uninstall","setup","update","repair","crash","bootstrapper","installer","service","helper","runtime"].iter().any(|p|stem.starts_with(p)){return false}
    words(product).zip(words(stem)).is_some_and(|(a,b)|a==b)
}
fn parent(s:&str)->&str{s.rsplit_once('/').map_or(".",|(a,_)|a)}
pub(crate) fn candidate<'a>(software:&'a Value,path:&str,product:&str)->Option<(&'a str,u64)>{
    let row=software["candidates"].as_array()?.iter().find(|r|r["relative_root"]==path)?;
    if row["direct_coverage"]!="completed"||row["observed_gap_in_subtree"]!=false{return None}
    let entries:Vec<_>=row["evidence"].as_array()?.iter().filter_map(|v|{
        if v["kind"]!="exe"||v["name_hint"]!="potential_executable_name"{return None}
        let p=v["relative_path"].as_str()?;let name=p.rsplit('/').next()?;
        (parent(p)==path&&corresponding(product,name)).then(||Some((name,v["size_bytes"].as_u64()?))).flatten()
    }).collect();
    if entries.len()!=1{return None;}entries.first().copied()
}
/// Alternate entry-name basis only for the independently corroborated MSI
/// location fallback. Never weaken the original literal-name policy.
fn named_position(proof:&Value)->bool{
    let Some(sources)=proof["registration_sources"].as_array()else{return false};
    let Some(digests)=proof["registration_digests"].as_array()else{return false};
    sources.len()==digests.len()&&sources.iter().zip(digests).all(|(s,d)|s["key_digest"]==*d)&&
        sources.iter().any(|s|s["kind"]=="msi_guid"&&s["position_source"]=="named_msi_product_key_path_version")
}
fn edition_name(product:&str,name:&str)->bool{
    let lower=name.to_lowercase();
    let Some(stem)=lower.strip_suffix(".exe")else{return false};
    if !corresponding(stem,name){return false}
    let Some(product_words)=words(product)else{return false};
    let Some(entry_words)=words(stem)else{return false};
    // An additional single edition word is allowed only when the MSI
    // corroborates the directory and the actual App Paths points to this EXE.
    product_words.len()==entry_words.len()+1&&product_words[..entry_words.len()]==entry_words
}
pub(crate) fn candidate_for_proof<'a>(software:&'a Value,path:&str,proof:&Value)->Option<(&'a str,u64)>{
    let product=proof["display_name"].as_str()?;
    if !named_position(proof)||!path.rsplit('/').next()?.eq_ignore_ascii_case(product){
        return candidate(software,path,product)
    }
    let row=software["candidates"].as_array()?.iter().find(|r|r["relative_root"]==path)?;
    if row["direct_coverage"]!="completed"||row["observed_gap_in_subtree"]!=false{return None}
    let mut entries=row["evidence"].as_array()?.iter().filter_map(|v|{
        if v["kind"]!="exe"||v["name_hint"]!="potential_executable_name"{return None}
        let p=v["relative_path"].as_str()?;let name=p.rsplit('/').next()?;
        (parent(p)==path&&(corresponding(product,name)||edition_name(product,name))).then(||Some((name,v["size_bytes"].as_u64()?))).flatten()
    });
    let one=entries.next()?;
    if entries.next().is_some(){return None}
    Some(one)
}
pub(crate) fn classify_with(
    root:&Path,instance:&str,report:&Value,installed:&mut Value,
    registry:impl FnMut(&Path,&str,&Value)->Option<Value>,
){
    classify_with_stop(root,instance,report,installed,None,registry)
}
pub(crate) fn classify_with_stop(
    root:&Path,instance:&str,report:&Value,installed:&mut Value,
    stop:Option<&crate::volume_project_preview::ScanCancellation>,
    mut registry:impl FnMut(&Path,&str,&Value)->Option<Value>,
){
    let root_id=&report["inventory"]["root_identity"];
    if installed["registry_complete"]!=true{return;}
    let Some(rows)=installed["groups"].as_array_mut()else{return};
    for row in rows{
        if crate::volume_project_preview::scan_requested(stop){break;}
        if row["category"]!="installed"||row["reason"]!=crate::provisional_library::INSTALLED_VERIFIED||
           crate::provisional_library::known_installed_component(&row["proof"]){continue}
        let Some(path)=row["relative_root"].as_str()else{continue};
        // Never claim a bundled application or its descendant tools as an
        // independent program from this limited registration inference.
        let inside=|key:&str|report[key]["items"].as_array().is_some_and(|items|items.iter().any(|item|{
            let Some(base)=item["relative_root"].as_str()else{return false};
            matches!(item["proof"]["status"].as_str(),Some("verified"|"pending"))&&(path==base||base=="."||path.strip_prefix(base).is_some_and(|x|x.starts_with('/')))
        }));
        if inside("bundle_collections")||inside("resource_collections"){continue}
        let proof=&row["proof"];
        let Some((name,size))=candidate_for_proof(&report["software_candidates"],path,proof)else{continue};
        let Some(entry)=pandian_scanner::shallow_independent_entry::observe(root,root_id,instance,path,&proof["directory_identity"],name,size)else{continue};
        let Some(reg)=registry(root,path,&entry)else{continue};
        let v=json!({"policy":POLICY,"entry":entry,"app_paths":reg,"execution_verified":false,"owner_verified":false});
        if valid(&v,proof,root_id){row["proof"]["independent_entry"]=v;}
    }
}
pub(crate) fn classify(root:&Path,instance:&str,report:&Value,installed:&mut Value){
    classify_with(root,instance,report,installed,pandian_scanner::shallow_independent_entry::app_paths)
}
pub(crate) fn classify_stoppable(root:&Path,instance:&str,report:&Value,installed:&mut Value,stop:Option<&crate::volume_project_preview::ScanCancellation>){
    classify_with_stop(root,instance,report,installed,stop,pandian_scanner::shallow_independent_entry::app_paths)
}
pub(crate) fn valid(v:&Value,installed:&Value,root:&Value)->bool{
    let e=&v["entry"];let d=&e["directory_identity"];let file=&e["file_identity"];
    let p=&e["pe"];let a=&v["app_paths"];
    let name=e["basename"].as_str().unwrap_or("");
    let flags=p["characteristics"].as_u64().unwrap_or(0);
    let size=e["size_bytes"].as_u64().unwrap_or(0);
    v["policy"]==POLICY&&v["execution_verified"]==false&&v["owner_verified"]==false&&e["execution_verified"]==false&&
    !name.contains(['/', '\\',':'])&&installed["display_name"].as_str().is_some_and(|product|
        corresponding(product,name)||named_position(installed)&&edition_name(product,name))&&
    d["volume_id"]==root["volume_id"]&&d["file_id"]==installed["directory_identity"]["file_id"]&&
    file["volume_id"]==root["volume_id"]&&file["file_id"].as_str().is_some_and(|f|!f.is_empty())&&file["file_id"]!=d["file_id"]&&
    e["metadata_stamp"]["identity"]==*file&&e["metadata_stamp"]["size"]==e["size_bytes"]&&size>=pandian_scanner::shallow_independent_entry::PE_BYTES_CHECKED&&
    p["bytes_checked"]==pandian_scanner::shallow_independent_entry::PE_BYTES_CHECKED&&matches!((p["machine"].as_u64(),p["optional_magic"].as_u64()),(Some(0x14c),Some(0x10b))|(Some(0x8664|0xaa64),Some(0x20b)))&&
    matches!(p["subsystem"].as_u64(),Some(2|3))&&flags&2!=0&&flags&(0x2000|0x1000)==0&&p["section_count"].as_u64().is_some_and(|n|(1..=96).contains(&n))&&
    a["policy"]=="literal_app_paths_four_views_v1"&&a["exact_target"]==true&&a["physical_match"]==true&&a["scope_conflict"]==false&&
    a["user_sources"].as_u64().zip(a["machine_sources"].as_u64()).is_some_and(|(u,m)|u<=2&&m<=2&&u+m>0)
}

#[cfg(all(test,target_os="linux"))]
mod tests{
    use super::*;
    use crate::{connection,provisional_library::QualificationCatalog};
    use std::{fs,os::fd::AsRawFd};
    fn pe(flags:u16,subsystem:u16)->Vec<u8>{
        // Inert synthetic PE structure, not a runnable program.
        let mut b=vec![0u8;512];b[..2].copy_from_slice(b"MZ");b[60..64].copy_from_slice(&64u32.to_le_bytes());
        b[64..68].copy_from_slice(b"PE\0\0");b[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        b[70..72].copy_from_slice(&1u16.to_le_bytes());b[84..86].copy_from_slice(&112u16.to_le_bytes());
        b[86..88].copy_from_slice(&flags.to_le_bytes());b[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        b[156..158].copy_from_slice(&subsystem.to_le_bytes());b
    }
    fn scan(root:&Path,id:&Value,instance:&str)->crate::shallow_project_preview::TrustedShallowReport{
        crate::shallow_project_preview::observe_expected_root_with_archives(root,id,instance,&mut |_,_|{}).unwrap()
    }
    fn installed(root:&Path,r:&Value)->Value{
        let instance="00000000-0000-0000-0000-000000000001";
        let groups=r["software_groups"]["groups"].as_array().unwrap().iter().enumerate().map(|(i,g)|{
            let path=g["relative_root"].as_str().unwrap();
            let mut id=pandian_scanner::observe_item_identity(&root.join(path)).unwrap();
            id["volume_instance"]=json!(instance);
            let product=match path{"Mismatch"=>"Different","Runtime"=>"App Runtime","OnlyHelper"=>"OnlyHelper","Bonjour"=>"Bonjour",other=>other};
            json!({"relative_root":path,"category":"installed","reason":crate::provisional_library::INSTALLED_VERIFIED,"proof":{
                "display_name":product,"publisher":if path=="Bonjour"{"Apple Inc."}else{"Synthetic Publisher"},"version":"1.2.3",
                "registration_digests":[format!("{i:064x}")],"directory_identity":id}})
        }).collect::<Vec<_>>();
        json!({"policy":crate::provisional_library::INSTALLED_POLICY,"root_volume_instance":instance,
            "registry_complete":true,"registry_fields_complete":true,"registry_counts":{},"scope_counts":{},"groups":groups})
    }
    #[test]
    fn s5a_exact_product_names_without_alias_or_runtime_guesses(){
        assert!(corresponding("Sample Editor","sample-editor.exe"));
        assert!(corresponding("Sample Editor","SAMPLE_EDITOR.EXE"));
        for (product,name) in [("Sample Editor 2","sample-editor.exe"),("Sample Editor","sampleeditor.exe"),("App Runtime","app-runtime.exe"),("Service","service.exe"),("setup","setup.exe"),("PDFsam Basic","pdfsam.exe")]{
            assert!(!corresponding(product,name),"{product} {name}");
        }
    }
    #[test]
    fn s5a_real_pe_and_pinned_root_with_synthetic_registry_persist_once(){
        let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
        fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
        for path in ["Solo","NoPaths","Conflict","Mismatch","Fake","Dll","SystemImage","Native","Outside","Runtime","Bonjour","Twins","Link","OnlyHelper"]{
            let dir=root.join(path);fs::create_dir(&dir).unwrap();
            let name=match path{"Runtime"=>"App Runtime.exe".into(),"OnlyHelper"=>"update.exe".into(),"Link"=>"Other.exe".into(),other=>format!("{other}.exe")};
            let bytes=match path{"Fake"=>b"not a PE".to_vec(),"Dll"=>pe(0x2002,2),"SystemImage"=>pe(0x1002,2),"Native"=>pe(0x22,1),_=>pe(0x22,2)};
            fs::write(dir.join(name),bytes).unwrap();
        }
        fs::write(root.join("Solo/Helper.exe"),pe(0x22,2)).unwrap();
        fs::write(root.join("Solo/update.exe"),pe(0x22,2)).unwrap();
        fs::write(root.join("Twins/TWINS.EXE"),pe(0x22,2)).unwrap();
        std::os::unix::fs::symlink(root.join("Solo/Solo.exe"),root.join("Link/Link.exe")).unwrap();
        fs::create_dir_all(root.join("Vault/.obsidian")).unwrap();fs::write(root.join("Vault/.obsidian/app.json"),b"fixture").unwrap();fs::write(root.join("Vault/note.md"),b"note").unwrap();
        let id=pandian_scanner::observe_item_identity(&root).unwrap();let h=fs::File::open(&root).unwrap();
        let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
        let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
        let mut observed=scan(&root,&id,&instance);
        let mut proof=installed(&root,observed.as_json());
        let before=proof.clone();
        // Even an otherwise qualifying real PE must not be promoted when
        // the same root belongs to a known or unresolved bundle collection.
        for status in ["verified","pending"]{
            let mut contextual=observed.as_json().clone();
            contextual["bundle_collections"]=json!({"items":[{"relative_root":"Solo","proof":{"status":status}}]});
            let mut blocked=before.clone();
            classify_with(&root,&instance,&contextual,&mut blocked,|_,path,_|{
                assert_ne!(path,"Solo","bundle context must prevent the App Paths probe");
                None
            });
            assert!(blocked["groups"].as_array().unwrap().iter().find(|r|r["relative_root"]=="Solo").unwrap()["proof"].get("independent_entry").is_none());
        }
        classify_with(&root,&instance,observed.as_json(),&mut proof,|_,path,entry|{
            // Inject only a registry result; actual PE bytes, file identity,
            // and root alignment above came from the real filesystem.
            assert_eq!(entry["file_identity"]["volume_id"],id["volume_id"]);
            if path=="NoPaths"{return None}
            Some(json!({"policy":"literal_app_paths_four_views_v1","exact_target":true,"physical_match":path!="Outside",
                "scope_conflict":path=="Conflict","user_sources":1,"machine_sources":0}))
        });
        let verified:Vec<_>=proof["groups"].as_array().unwrap().iter().filter(|r|r["proof"].get("independent_entry").is_some()).collect();
        assert_eq!(verified.len(),1,"{proof}");assert_eq!(verified[0]["relative_root"],"Solo");
        assert_eq!(verified[0]["proof"]["independent_entry"]["entry"]["basename"],"Solo.exe");
        let mut erase=proof.clone();for row in erase["groups"].as_array_mut().unwrap(){row["proof"].as_object_mut().unwrap().remove("independent_entry");}
        assert_eq!(erase,before,"old registration data must be identical");
        observed.attach_installed_classification(proof.clone());
        crate::initialize(&data).unwrap();
        let c=connection(&data,true).unwrap();
        c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','app','keep me','now','now')",[]).unwrap();drop(c);
        let cat=QualificationCatalog::open(&data).unwrap();let saved=cat.save(&observed).unwrap();assert_eq!(saved["inserted"],saved["candidates_observed"]);
        let normal=cat.list_normal_roles().unwrap();let rows=normal["items"].as_array().unwrap();
        let independent:Vec<_>=rows.iter().filter(|r|r.get("automatic_independent_role").is_some()).collect();
        assert_eq!(independent.len(),1);assert_eq!(independent[0]["relative_group_path"],"Solo");
        assert_eq!(rows.iter().filter(|r|r["relative_group_path"]=="Solo").count(),1);
        let stable=independent[0]["provisional_id"].clone();
        assert!(rows.iter().any(|r|r["relative_group_path"]=="Bonjour"&&r.get("automatic_component_role").is_some()));
        assert!(rows.iter().any(|r|r["relative_group_path"]=="NoPaths"&&r["group_evidence"]["automatic_installed_classification"]["category"]=="installed"&&r.get("automatic_independent_role").is_none()));
        assert!(rows.iter().any(|r|r["relative_group_path"]=="Vault"&&r["category"]=="resource"));
        assert_eq!(cat.list().unwrap()["items"].as_array().unwrap().iter().find(|r|r["relative_group_path"]=="Solo").unwrap()["provisional_id"],stable);
        drop(cat);let cat=QualificationCatalog::open(&data).unwrap();assert_eq!(cat.list_normal_roles().unwrap(),normal);
        let mut repeat=scan(&root,&id,&instance);repeat.attach_installed_classification(proof);
        assert_eq!(cat.save(&repeat).unwrap()["inserted"],0);
        let current=cat.list_normal_roles().unwrap();
        assert_eq!(current["items"].as_array().unwrap().iter().find(|r|r.get("automatic_independent_role").is_some()).unwrap()["provisional_id"],stable);
        let c=connection(&data,false).unwrap();
        assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep me");
        assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),11);
        println!("S5A_NORMAL_LIST={current}");
        // A fresh check no longer providing a trusted main entry leaves the
        // same physical registration candidate and old report, not a stale role.
        let mut no_entry=scan(&root,&id,&instance);no_entry.attach_installed_classification(before);
        cat.save(&no_entry).unwrap();
        let newer=cat.list_normal_roles().unwrap();let solo=newer["items"].as_array().unwrap().iter().find(|r|r["relative_group_path"]=="Solo").unwrap();
        assert_eq!(solo["provisional_id"],stable);assert!(solo.get("automatic_independent_role").is_none());
        assert_eq!(solo["group_evidence"]["automatic_installed_classification"]["category"],"installed");
    }
}

#[cfg(all(test,target_os="linux"))]
#[path="automatic_independent_entry_p1_tests.rs"]
mod named_location_p1_tests;

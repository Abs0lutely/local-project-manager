//! Additive physical-file observations. No formal asset, owner or entrypoint.
use super::{digest,invalid_report,required_text,R};
use rusqlite::{params,Transaction};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

fn valid_relative(s:&str)->bool{
    !s.is_empty()&&!s.contains(['\\',':','\0'])&&s.split('/').all(|p|!p.is_empty()&&p!="."&&p!="..")
}
pub(super) fn validated(report:&Value,root:&Value)->R<Option<(String,Vec<Value>)>>{
    let models=report.get("model_files");
    let Some(files)=report.get("archive_files")else{
        return if models.is_some() { Err(invalid_report()) } else { Ok(None) };
    };
    let instance=required_text(files,"volume_instance")?;
    let items=files["items"].as_array().ok_or_else(invalid_report)?;
    if files["policy"]!=crate::shallow_archive_files::POLICY||files["root_identity"]!=*root||
        ["name_candidates","withheld","unverified","rejected"].iter().any(|key|files[*key].as_u64().is_none()){return Err(invalid_report())}
    let model_items= match models {
        Some(model) if (model["policy"]==crate::shallow_archive_files::MODEL_POLICY && model.get("safetensors").is_none()
                || model["policy"]==crate::shallow_archive_files::MODEL_POLICY_V2 && model.get("safetensors").is_some())
            && model["root_identity"]==*root && model["volume_instance"]==instance =>
                model["items"].as_array().ok_or_else(invalid_report)?.as_slice(),
        Some(_) => return Err(invalid_report()),
        None => &[],
    };
    let mut identities=BTreeSet::new();
    let mut paths=BTreeSet::new();let mut aliases_seen=[0u64;4];
    for (item,model) in items.iter().map(|item|(item,false)).chain(model_items.iter().map(|item|(item,true))){
        let path=required_text(item,"relative_path")?;
        let proof=&item["proof"];
        let id=required_text(&proof["file_identity"],"file_id")?;
        let aliases=item["aliases"].as_array().ok_or_else(invalid_report)?;
        if (family(item)=="model_files")!=model||!identities.insert(id)||proof["file_identity"]["volume_id"]!=root["volume_id"]||id==root["file_id"]||
            !valid_format(proof)||
            proof["metadata_stamp"]["identity"]!=proof["file_identity"]||proof["metadata_stamp"]["size"]!=proof["size_bytes"]||
            proof["size_bytes"].as_u64().is_none()||
            proof["payload_verified"]!=false||proof["installer_verified"]!=false||aliases.is_empty()||
            aliases[0]["relative_path"]!=path{return Err(invalid_report())}
        for alias in aliases{
            let rel=required_text(alias,"relative_path")?;
            if !valid_relative(rel)||!paths.insert(rel)||crate::shallow_archive_files::extension_hint(rel).is_none_or(|h|alias["name_hint"]!=h){return Err(invalid_report())}
            let slot = crate::shallow_archive_files::slot(alias["name_hint"].as_str().expect("validated hint"));
            if proof["status"]=="verified" &&
                crate::shallow_archive_files::slot(proof["format"].as_str().expect("validated format"))!=slot {
                return Err(invalid_report());
            }
            if proof["status"]=="pending" && proof["reason"]!="content_unavailable" {
                let expected = match proof["reason"].as_str(){
                    Some("msi_database_unconfirmed"|"msi_metadata_budget")=>1,
                    Some("gguf_structure_unconfirmed"|"gguf_structure_unsupported"|"gguf_metadata_budget")=>2,
                    Some("safetensors_structure_unconfirmed"|"safetensors_structure_unsupported"|"safetensors_metadata_budget")=>3,
                    _=>0,
                };
                if slot!=expected {return Err(invalid_report())}
            }
            aliases_seen[slot]+=1;
        }
    }
    let observed_aliases = |counts:&Value| {
        counts["name_candidates"].as_u64()?
            .checked_sub(counts["withheld"].as_u64()?)?
            .checked_sub(counts["unverified"].as_u64()?)?
            .checked_sub(counts["rejected"].as_u64()?)
    };
    if Some(aliases_seen[0])!=observed_aliases(files)||
        files.get("msi").map_or(Some(0),observed_aliases)!=Some(aliases_seen[1])||
        models.map_or(Some(0),observed_aliases)!=Some(aliases_seen[2])||
        models.and_then(|m|m.get("safetensors")).map_or(Some(0),observed_aliases)!=Some(aliases_seen[3]) {return Err(invalid_report())}
    Ok(Some((instance.to_owned(),items.iter().chain(model_items).cloned().collect())))
}
fn valid_format(proof:&Value)->bool{
    if let Some(identity)=proof.get("gguf_identity"){
        if proof["status"]!="verified"||proof["format"]!="gguf"||
            !pandian_scanner::shallow_gguf_format::valid_identity(identity){return false;}
    }
    match proof["status"].as_str(){
        Some("verified")=>{
            let cap = match (proof["format"].as_str(),proof["reason"].as_str()){
                (Some("zip"),Some("zip_header_and_directory_bounds_v1"))=>4168,
                (Some("msi"),Some("msi_installer_database_structure_v1"))=>pandian_scanner::shallow_msi_format::MAX_BYTES_CHECKED,
                (Some("gguf"),Some("gguf_model_structure_v1"))=>pandian_scanner::shallow_gguf_format::MAX_BYTES_CHECKED,
                (Some("safetensors"),Some("safetensors_model_header_v1"))=>pandian_scanner::shallow_safetensors_format::MAX_BYTES_CHECKED,
                _=>return false,
            };
            proof["bytes_checked"].as_u64().is_some_and(|n|n>0&&n<=cap)
        },
        Some("pending")=>proof["format"]=="unknown"&&proof["bytes_checked"].is_null()&&
            matches!(proof["reason"].as_str(),Some("content_unavailable"|"zip_structure_unconfirmed"|"zip_structure_unsupported"|"msi_database_unconfirmed"|"msi_metadata_budget"|"gguf_structure_unconfirmed"|"gguf_structure_unsupported"|"gguf_metadata_budget"|"safetensors_structure_unconfirmed"|"safetensors_structure_unsupported"|"safetensors_metadata_budget")),
        _=>false
    }
}
fn family(item:&Value)->&'static str{
    if matches!(item["aliases"][0]["name_hint"].as_str(),Some("gguf"|"safetensors")){"model_files"}else{"archive_files"}
}

fn stable_id(volume:&str,root_file:&str,instance:&str,file_id:&str)->String{
    // Keep the v11 physical ID key domain for both families. A change of file
    // evidence updates one physical row, preserving its first seen and history.
    digest(json!([volume,root_file,instance,"archive_files",file_id]).to_string().as_bytes())
}
pub(super) fn persist(tx:&Transaction<'_>,root:&Value,records:&Option<(String,Vec<Value>)>,report_digest:&str,seen:&str,revision:i64)->R<(usize,usize)>{
    let Some((instance,items))=records else{return Ok((0,0))};
    let volume=required_text(root,"volume_id")?;
    let root_file=required_text(root,"file_id")?;
    let mut inserted=0;let mut revisited=0;
    for item in items{
        let file_id=required_text(&item["proof"]["file_identity"],"file_id")?;
        let path=required_text(item,"relative_path")?;
        let id=stable_id(volume,root_file,instance,file_id);
        let raw=item.to_string();
        let n=tx.execute("INSERT INTO provisional_shallow_file_candidates(
            provisional_id,root_volume_id,root_file_id,volume_instance,file_id,source_family,relative_file_path,file_evidence_json,last_report_digest,first_seen,last_seen,last_seen_revision)
            VALUES(?1,?2,?3,?4,?5,?11,?6,?7,?8,?9,?9,?10)
            ON CONFLICT(provisional_id) DO NOTHING",
            params![id,volume,root_file,instance,file_id,path,raw,report_digest,seen,revision,family(item)])?;
        if n==1{inserted+=1}
        else {
            let updated=tx.execute("UPDATE provisional_shallow_file_candidates SET relative_file_path=?1,file_evidence_json=?2,last_report_digest=?3,last_seen=?4,last_seen_revision=?5,source_family=?11
                WHERE provisional_id=?6 AND root_volume_id=?7 AND root_file_id=?8 AND volume_instance=?9 AND file_id=?10 AND source_family IN ('archive_files','model_files')",
                params![path,raw,report_digest,seen,revision,id,volume,root_file,instance,file_id,family(item)])?;
            if updated!=1{return Err(invalid_report())}
            revisited+=1;
        }
    }
    Ok((inserted,revisited))
}
pub(super) type Basis=BTreeMap<(String,String),(Value,String,Value)>;
pub(super) fn collect_basis(out:&mut Basis,key:&str,text:&str,report:&Value,root:&Value)->R<()>{
    let Some((instance,items))=validated(report,root)?else{return Ok(())};
    if digest(text.as_bytes())!=key{return Err(invalid_report())}
    for i in items{
        let id=i["proof"]["file_identity"]["file_id"].as_str().expect("validated").to_owned();
        out.insert((key.to_owned(),id),(root.clone(),instance.clone(),i));
    }
    Ok(())
}
pub(super) fn list(tx:&Transaction<'_>,basis:&Basis)->R<Vec<Value>>{
    let mut q=tx.prepare("SELECT provisional_id,root_volume_id,root_file_id,volume_instance,file_id,relative_file_path,file_evidence_json,last_report_digest,first_seen,last_seen,last_seen_revision,source_family
        FROM provisional_shallow_file_candidates WHERE source_family IN ('archive_files','model_files') ORDER BY root_volume_id,root_file_id,relative_file_path,provisional_id")?;
    let mut rows=q.query([])?;let mut result=Vec::new();
    while let Some(r)=rows.next()?{
        let id:String=r.get(0)?;let volume:String=r.get(1)?;let root_file:String=r.get(2)?;
        let instance:String=r.get(3)?;let file_id:String=r.get(4)?;let path:String=r.get(5)?;let key:String=r.get(7)?;
        let evidence=super::decode(&r.get::<_,String>(6)?)?;
        let root=json!({"volume_id":volume,"file_id":root_file});
        let (expected_root,expected_instance,expected)=basis.get(&(key.clone(),file_id.clone())).ok_or_else(invalid_report)?;
        let stored_family:String=r.get(11)?;
        if stored_family!=family(&evidence)||*expected_root!=root||expected_instance!=&instance||expected!=&evidence||evidence["relative_path"]!=path||
           stable_id(&volume,&root_file,&instance,&file_id)!=id{return Err(invalid_report())}
        let mut row=json!({"provisional_id":id,"root_identity":root,"source_family":stored_family,
            "relative_file_path":path,"category":if evidence["proof"]["status"]=="verified"{
                if stored_family=="model_files"{"model"}else{"archive"}
            }else{"unclassified"},"file_evidence":evidence,"last_report_digest":key,
            "first_seen":r.get::<_,String>(8)?,"last_seen":r.get::<_,String>(9)?,"last_seen_revision":r.get::<_,i64>(10)?});
        if row["file_evidence"]["proof"].get("gguf_identity").is_some(){row["model_variant_scope"]=json!(instance);}
        result.push(row);
    }
    Ok(result)
}

#[cfg(all(test,target_os="linux"))]
mod tests{
    use super::super::{connection,QualificationCatalog};
    use std::{fs,os::fd::AsRawFd,path::Path};

    fn zip() -> Vec<u8> {
        // Valid nonempty STORE ZIP containing one inert a.txt. Standard zipfile fixture.
        let hex="504b03041400000000000000215cee40e505070000000700000005000000612e74787466697874757265504b010214031400000000000000215cee40e5050700000007000000050000000000000000000000800100000000612e747874504b05060000000001000100330000002a0000000000";
        (0..hex.len()).step_by(2).map(|i|u8::from_str_radix(&hex[i..i+2],16).unwrap()).collect()
    }
    fn report(root:&Path)->crate::shallow_project_preview::TrustedShallowReport{
        let id=pandian_scanner::observe_item_identity(root).unwrap();
        let h=fs::File::open(root).unwrap();
        let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
        let mount=info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim();
        crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&format!("mount-{mount}"),&mut |_,_|{}).unwrap()
    }
    #[test]
    fn s1_real_shallow_zip_persist_reopen_repeat_partial_ordinary_only(){
        let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
        fs::create_dir_all(root.join("a/b/c/d")).unwrap();fs::create_dir_all(root.join("node_modules")).unwrap();fs::create_dir(&data).unwrap();
        for name in ["real.zip","a/b/c/boundary.msix","a/b/c/d/deep.zip","node_modules/hidden.zip"]{
            fs::write(root.join(name),zip()).unwrap();
        }
        fs::hard_link(root.join("real.zip"),root.join("alias.zip")).unwrap();
        fs::write(root.join("fake.zip"),b"not zip").unwrap();
        let mut truncated=zip();truncated.truncate(40);fs::write(root.join("truncated.zip"),truncated).unwrap();
        fs::write(root.join("installer.exe"),zip()).unwrap();
        fs::write(root.join("name.msi"),zip()).unwrap();
        std::os::unix::fs::symlink(root.join("real.zip"),root.join("linked.zip")).unwrap();
        crate::initialize(&data).unwrap();
        let c=connection(&data,true).unwrap();
        c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','app','keep me','now','now')",[]).unwrap();
        drop(c);
        let before=report(&root);let a=&before.as_json()["archive_files"];
        assert_eq!(a["items"].as_array().unwrap().len(),3);
        assert_eq!(a["name_candidates"],5);assert_eq!(a["unverified"],0);assert_eq!(a["rejected"],1);assert_eq!(a["withheld"],0);
        let catalog=QualificationCatalog::open(&data).unwrap();
        let saved=catalog.save(&before).unwrap();assert_eq!(saved["inserted"],saved["candidates_observed"]);
        let list=catalog.list_normal_roles().unwrap();
        let ids:Vec<_>=list["items"].as_array().unwrap().iter().filter(|i|i["source_family"]=="archive_files").collect();
        assert_eq!(ids.len(),3);assert!(ids.iter().any(|i|i["category"]=="unclassified"&&i["relative_file_path"]=="truncated.zip"));assert!(ids.iter().any(|i|i["file_evidence"]["aliases"].as_array().unwrap().len()==2));
        assert!(ids.iter().any(|i|i["relative_file_path"]=="a/b/c/boundary.msix"));
        assert!(catalog.list().unwrap()["items"].as_array().unwrap().iter().all(|i|i["source_family"]!="archive_files"));
        drop(catalog);
        let catalog=QualificationCatalog::open(&data).unwrap();assert_eq!(catalog.list_normal_roles().unwrap(),list);
        assert_eq!(catalog.save(&report(&root)).unwrap()["inserted"],0);
        // Keep the old physical row when a different regular file takes its path.
        fs::remove_file(root.join("real.zip")).unwrap();fs::write(root.join("real.zip"),zip()).unwrap();
        let later=catalog.save(&report(&root)).unwrap();assert_eq!(later["inserted"],1);
        let current=catalog.list_normal_roles().unwrap();
        assert_eq!(current["items"].as_array().unwrap().iter().filter(|i|i["source_family"]=="archive_files").count(),4);
        // A local permission gap does not erase the old boundary file.
        use std::os::unix::fs::PermissionsExt;
        let restricted=root.join("a/b/c");
        fs::set_permissions(&restricted,fs::Permissions::from_mode(0o000)).unwrap();
        let partial=report(&root);
        fs::set_permissions(&restricted,fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(partial.as_json()["inventory"]["scope_complete"],false);
        catalog.save(&partial).unwrap();
        assert_eq!(catalog.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().filter(|i|i["source_family"]=="archive_files").count(),4);
        // A re-observation without ZIP files is not deletion evidence.
        for name in ["real.zip","alias.zip","a/b/c/boundary.msix"]{fs::remove_file(root.join(name)).unwrap();}
        catalog.save(&report(&root)).unwrap();
        assert_eq!(catalog.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().filter(|i|i["source_family"]=="archive_files").count(),4);
        let c=connection(&data,false).unwrap();
        assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep me");
        assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        println!("S1_NORMAL_LIST={current}");
    }
    #[test]
    fn s1_every_shallow_zip_and_reliable_pending_file_remains_queryable(){
        let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
        fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
        for n in 0..520{fs::write(root.join(format!("valid-{n:04}.zip")),zip()).unwrap();}
        fs::write(root.join("plain.zip"),b"not a ZIP").unwrap();
        fs::write(root.join("truncated.zip"),b"PK\x03\x04").unwrap();
        let mut split=zip();let at=split.len()-22;split[at+4]=1;fs::write(root.join("split.zip"),split).unwrap();
        fs::write(root.join("denied.zip"),zip()).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.join("denied.zip"),fs::Permissions::from_mode(0o000)).unwrap();
        assert!(fs::File::open(root.join("denied.zip")).is_err(),"fixture must deny ordinary content read");
        let observed=report(&root);
        let a=&observed.as_json()["archive_files"];
        assert_eq!(a["name_candidates"],524);
        assert_eq!(a["rejected"],1);assert_eq!(a["withheld"],0);assert_eq!(a["unverified"],0);
        assert_eq!(a["items"].as_array().unwrap().len(),523);
        crate::initialize(&data).unwrap();
        let cat=QualificationCatalog::open(&data).unwrap();cat.save(&observed).unwrap();
        let list=cat.list_normal_roles().unwrap();
        let rows=list["items"].as_array().unwrap();
        assert_eq!(rows.iter().filter(|i|i["category"]=="archive").count(),520);
        assert_eq!(rows.iter().filter(|i|i["category"]=="unclassified").count(),3);
        for (path,reason) in [("truncated.zip","zip_structure_unconfirmed"),("split.zip","zip_structure_unsupported"),("denied.zip","content_unavailable")]{
            let row=rows.iter().find(|i|i["relative_file_path"]==path).unwrap();
            assert_eq!(row["category"],"unclassified");
            assert_eq!(row["file_evidence"]["proof"]["reason"],reason);
        }
        assert!(rows.iter().all(|i|i["relative_file_path"]!="plain.zip"));
        assert_eq!(cat.save(&report(&root)).unwrap()["inserted"],0);
        drop(cat);
        let reopened=QualificationCatalog::open(&data).unwrap();
        assert_eq!(reopened.list_normal_roles().unwrap()["items"].as_array().unwrap().len(),523);
        fs::set_permissions(root.join("denied.zip"),fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(reopened.save(&report(&root)).unwrap()["inserted"],0);
        let latest=reopened.list_normal_roles().unwrap();
        let row=latest["items"].as_array().unwrap().iter().find(|i|i["relative_file_path"]=="denied.zip").unwrap();
        assert_eq!(row["category"],"archive");
        assert_eq!(row["provisional_id"],rows.iter().find(|i|i["relative_file_path"]=="denied.zip").unwrap()["provisional_id"]);
        println!("S1_PENDING_FIXTURE={}",serde_json::json!({"items":rows.iter().filter(|i|i["category"]=="unclassified"||i["relative_file_path"]=="valid-0519.zip").collect::<Vec<_>>(),"reports":list["reports"],"global_revision":list["global_revision"]}));
    }
    #[test]
    fn s1_file_write_failure_rolls_back_report_revision_and_group(){
        let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
        fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();fs::write(root.join("real.zip"),zip()).unwrap();
        crate::initialize(&data).unwrap();
        let c=connection(&data,true).unwrap();c.execute_batch("CREATE TRIGGER fixture_abort_file BEFORE INSERT ON provisional_shallow_file_candidates BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();drop(c);
        let cat=QualificationCatalog::open(&data).unwrap();assert!(cat.save(&report(&root)).is_err());
        let c=connection(&data,false).unwrap();
        for t in ["provisional_shallow_reports","provisional_shallow_candidates","provisional_shallow_file_candidates"]{
            assert_eq!(c.query_row(&format!("SELECT count(*) FROM {t}"),[],|r|r.get::<_,i64>(0)).unwrap(),0);
        }
        assert_eq!(c.query_row("SELECT global_revision FROM catalog_meta",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod msi_tests;

#[cfg(all(test, target_os = "linux"))]
mod model_tests;

#[cfg(all(test, target_os = "linux"))]
mod safetensors_tests;

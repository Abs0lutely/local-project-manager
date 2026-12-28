//! Directory collections recorded in the existing v11 physical candidate table.
//! No formal asset or deletion of a raw group is implied.
use super::{digest,invalid_report,required_text,R};
use rusqlite::{params,Transaction};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

pub(super) fn relative(s:&str)->bool {
    s=="."||(!s.is_empty()&&!s.contains(['\\',':','\0'])&&s.split('/').all(|p|!p.is_empty()&&p!="."&&p!=".."))
}
pub(super) fn local_id(v:&Value,root:&Value)->bool{
    v["volume_id"]==root["volume_id"]&&required_text(v,"file_id").is_ok()
}
pub(super) fn validated(report:&Value,root:&Value)->R<Option<(String,Vec<Value>)>>{
    let Some(collections)=report.get("resource_collections")else{return Ok(None)};
    let instance=required_text(collections,"volume_instance")?;
    let items=collections["items"].as_array().ok_or_else(invalid_report)?;
    if collections["policy"]!=crate::shallow_obsidian::POLICY||collections["root_identity"]!=*root||
        collections["name_candidates"].as_u64().and_then(|n|n.checked_sub(collections["withheld"].as_u64()?))!=Some(items.len() as u64) {
        return Err(invalid_report());
    }
    let mut paths=BTreeSet::new();let mut ids=BTreeSet::new();
    for item in items{
        let path=required_text(item,"relative_root")?;let proof=&item["proof"];
        let id=required_text(&proof["directory_identity"],"file_id")?;
        let marker=local_id(&proof["marker_identity"],root);
        let config=local_id(&proof["config_identity"],root)&&matches!(proof["config_name"].as_str(),Some("app.json"|"appearance.json"|"core-plugins.json"|"workspace.json"));
        let note=local_id(&proof["note_identity"],root);
        let status_ok=match (proof["status"].as_str(),proof["reason"].as_str()) {
            (Some("verified"),Some("obsidian_vault_structure_v1"))=>marker&&config&&note,
            (Some("pending"),Some("obsidian_marker_unconfirmed"))=>!marker&&!config&&!note,
            (Some("pending"),Some("obsidian_config_unconfirmed"))=>marker&&!config,
            (Some("pending"),Some("obsidian_note_unconfirmed"))=>marker&&config&&!note,
            _=>false,
        };
        if !relative(path)||!paths.insert(path)||!ids.insert(id)||!local_id(&proof["directory_identity"],root)||
            (path==".")!=(proof["directory_identity"]==*root)||
            proof["directory_stamp"]["identity"]!=proof["directory_identity"]||
            !proof["marker_name"].as_str().is_some_and(|n|n.eq_ignore_ascii_case(".obsidian"))||
            !status_ok||proof["contents_read"]!=false{return Err(invalid_report())}
    }
    Ok(Some((instance.to_owned(),items.clone())))
}
fn stable_id(volume:&str,root:&str,instance:&str,dir:&str,family:&str)->String{
    digest(json!([volume,root,instance,family,dir]).to_string().as_bytes())
}
pub(super) fn persist(tx:&Transaction<'_>,root:&Value,records:&Option<(String,Vec<Value>)>,key:&str,seen:&str,revision:i64)->R<(usize,usize)>{
    persist_family(tx,root,records,key,seen,revision,"resource_collections")
}
pub(super) fn persist_family(tx:&Transaction<'_>,root:&Value,records:&Option<(String,Vec<Value>)>,key:&str,seen:&str,revision:i64,family:&str)->R<(usize,usize)>{
    let Some((instance,items))=records else{return Ok((0,0))};
    let volume=required_text(root,"volume_id")?;let root_file=required_text(root,"file_id")?;
    let mut inserted=0;let mut revisited=0;
    for item in items{
        let file_id=required_text(&item["proof"]["directory_identity"],"file_id")?;
        let path=required_text(item,"relative_root")?;let id=stable_id(volume,root_file,instance,file_id,family);let raw=item.to_string();
        let n=tx.execute("INSERT INTO provisional_shallow_file_candidates(
            provisional_id,root_volume_id,root_file_id,volume_instance,file_id,source_family,relative_file_path,file_evidence_json,last_report_digest,first_seen,last_seen,last_seen_revision)
            VALUES(?1,?2,?3,?4,?5,?11,?6,?7,?8,?9,?9,?10) ON CONFLICT(provisional_id) DO NOTHING",
            params![id,volume,root_file,instance,file_id,path,raw,key,seen,revision,family])?;
        if n==1{inserted+=1}else{
            let updated=tx.execute("UPDATE provisional_shallow_file_candidates SET relative_file_path=?1,file_evidence_json=?2,last_report_digest=?3,last_seen=?4,last_seen_revision=?5
                WHERE provisional_id=?6 AND root_volume_id=?7 AND root_file_id=?8 AND volume_instance=?9 AND file_id=?10 AND source_family=?11",
                params![path,raw,key,seen,revision,id,volume,root_file,instance,file_id,family])?;
            if updated!=1{return Err(invalid_report())}revisited+=1;
        }
    }
    Ok((inserted,revisited))
}
pub(super) type Basis=BTreeMap<(String,String),(Value,String,Value)>;
pub(super) fn collect_basis(out:&mut Basis,key:&str,text:&str,report:&Value,root:&Value)->R<()>{
    let Some((instance,items))=validated(report,root)?else{return Ok(())};
    collect_family(out,key,text,root,instance,items)
}
pub(super) fn collect_family(out:&mut Basis,key:&str,text:&str,root:&Value,instance:String,items:Vec<Value>)->R<()>{
    if digest(text.as_bytes())!=key{return Err(invalid_report())}
    for item in items{
        let id=required_text(&item["proof"]["directory_identity"],"file_id")?.to_owned();
        out.insert((key.to_owned(),id),(root.clone(),instance.clone(),item));
    }
    Ok(())
}
pub(super) fn list(tx:&Transaction<'_>,basis:&Basis)->R<Vec<Value>>{
    list_family(tx,basis,"resource_collections","resource","resource_evidence")
}
pub(super) fn list_family(tx:&Transaction<'_>,basis:&Basis,family:&str,category:&str,evidence_field:&str)->R<Vec<Value>>{
    let mut q=tx.prepare("SELECT provisional_id,root_volume_id,root_file_id,volume_instance,file_id,relative_file_path,file_evidence_json,last_report_digest,first_seen,last_seen,last_seen_revision
        FROM provisional_shallow_file_candidates WHERE source_family=?1 ORDER BY root_volume_id,root_file_id,relative_file_path,provisional_id")?;
    let mut rows=q.query([family])?;let mut result=Vec::new();
    while let Some(r)=rows.next()?{
        let id:String=r.get(0)?;let volume:String=r.get(1)?;let root_file:String=r.get(2)?;
        let instance:String=r.get(3)?;let file_id:String=r.get(4)?;let path:String=r.get(5)?;let key:String=r.get(7)?;
        let evidence=super::decode(&r.get::<_,String>(6)?)?;
        let root=json!({"volume_id":volume,"file_id":root_file});
        let (expected_root,expected_instance,expected)=basis.get(&(key.clone(),file_id.clone())).ok_or_else(invalid_report)?;
        if *expected_root!=root||expected_instance!=&instance||expected!=&evidence||evidence["relative_root"]!=path||
            stable_id(&volume,&root_file,&instance,&file_id,family)!=id{return Err(invalid_report())}
        let mut row=json!({"provisional_id":id,"root_identity":root,"source_family":family,"relative_group_path":path,
            "category":if evidence["proof"]["status"]=="verified"{category}else{"unclassified"},
            "last_report_digest":key,"first_seen":r.get::<_,String>(8)?,
            "last_seen":r.get::<_,String>(9)?,"last_seen_revision":r.get::<_,i64>(10)?});
        row[evidence_field]=evidence;result.push(row);
    }
    Ok(result)
}
/// Display one verified logical collection, not its same-root heuristic names.
/// Reliable installed registrations and formal assets are intentionally separate.
/// Raw rows and original reports remain unchanged and queryable.
pub(super) fn project(items:&mut Vec<Value>,collections:Vec<Value>){
    items.retain(|row| {
        if !matches!(row["source_family"].as_str(),Some("project_names"|"software_names"))||
            row["group_evidence"]["automatic_installed_classification"]["category"]=="installed"||
            row.get("automatic_component_role").is_some(){return true;}
        !collections.iter().any(|collection|collection["category"]=="resource"&&collection["root_identity"]==row["root_identity"]&&
            collection["relative_group_path"]==row["relative_group_path"]&&
            // A proven physical project identity from a previous occupant of
            // this pathname is not the same directory collection.
            (!row["group_evidence"]["automatic_classification"]["proof"]["directory_identity"].is_object()||
             row["group_evidence"]["automatic_classification"]["proof"]["directory_identity"]==collection["resource_evidence"]["proof"]["directory_identity"])&&
            (!row["group_evidence"]["automatic_rust_classification"]["proof"]["directory_identity"].is_object()||
             row["group_evidence"]["automatic_rust_classification"]["proof"]["directory_identity"]==collection["resource_evidence"]["proof"]["directory_identity"])&&
            (!row["group_evidence"]["automatic_node_classification"]["proof"]["directory_identity"].is_object()||
             row["group_evidence"]["automatic_node_classification"]["proof"]["directory_identity"]==collection["resource_evidence"]["proof"]["directory_identity"])&&
            row["last_seen_revision"].as_i64().zip(collection["last_seen_revision"].as_i64()).is_some_and(|(a,b)|a<=b))
    });
    items.extend(collections);
}

#[cfg(all(test,target_os="linux"))]
mod tests{
    use super::super::{connection,QualificationCatalog};
    use std::{fs,os::{fd::AsRawFd,unix::fs::{symlink,PermissionsExt}},path::Path};
    fn scan(root:&Path)->crate::shallow_project_preview::TrustedShallowReport{
        let id=pandian_scanner::observe_item_identity(root).unwrap();
        let h=fs::File::open(root).unwrap();
        let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
        let mount=info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim();
        crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&format!("mount-{mount}"),&mut |_,_|{}).unwrap()
    }
    fn vault(root:&Path,with_note:bool){
        fs::create_dir_all(root.join(".obsidian")).unwrap();
        fs::write(root.join(".obsidian/app.json"),b"configuration text never read").unwrap();
        if with_note {
            fs::write(root.join("not-a-readme.md"),b"PRIVATE_NOTE_MUST_NOT_ENTER_REPORT").unwrap();
            fs::set_permissions(root.join("not-a-readme.md"),fs::Permissions::from_mode(0)).unwrap();
        }
        fs::set_permissions(root.join(".obsidian/app.json"),fs::Permissions::from_mode(0)).unwrap();
    }
    #[test]
    fn s3a_real_vault_and_pending_only_reopen_preserve_raw_groups(){
        let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
        fs::create_dir_all(&root).unwrap();fs::create_dir(&data).unwrap();
        vault(&root.join("Library"),true);
        fs::create_dir(root.join("Library/.git")).unwrap();
        fs::write(root.join("Library/README.md"),b"readme").unwrap();
        fs::write(root.join("Library/package.json"),b"{}").unwrap();
        fs::write(root.join("Library/photo.png"),b"fixture").unwrap();
        vault(&root.join("a/b/Boundary"),true);
        vault(&root.join("Pending"),false);
        fs::write(root.join("Pending/README.md"),b"not a note").unwrap();
        fs::create_dir_all(root.join("EmptyConfig/.obsidian")).unwrap();
        fs::write(root.join("EmptyConfig/note.md"),b"note").unwrap();
        fs::create_dir_all(root.join("Plain")).unwrap();
        fs::write(root.join("Plain/README.md"),b"readme").unwrap();
        fs::write(root.join("Plain/note.md"),b"ordinary markdown").unwrap();
        fs::write(root.join("Plain/.obsidian"),b"not a directory").unwrap();
        fs::create_dir(root.join("Link")).unwrap();symlink(root.join("Library/.obsidian"),root.join("Link/.obsidian")).unwrap();
        vault(&root.join("node_modules/Hidden"),true);
        vault(&root.join("a/b/c/d/TooDeep"),true);
        fs::create_dir(root.join("Independent")).unwrap();
        fs::write(root.join("Independent/package.json"),b"{}").unwrap();
        crate::initialize(&data).unwrap();
        let c=connection(&data,true).unwrap();
        c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','app','keep me','now','now')",[]).unwrap();
        drop(c);
        let cat=QualificationCatalog::open(&data).unwrap();let observed=scan(&root);
        let a=&observed.as_json()["resource_collections"];let rows=a["items"].as_array().unwrap();
        assert_eq!(rows.len(),4,"{a}");
        for path in ["Library","a/b/Boundary"]{assert!(rows.iter().any(|r|r["relative_root"]==path&&r["proof"]["status"]=="verified"),"{rows:?}");}
        for (path,reason) in [("Pending","obsidian_note_unconfirmed"),("EmptyConfig","obsidian_config_unconfirmed")]{
            assert!(rows.iter().any(|r|r["relative_root"]==path&&r["proof"]["status"]=="pending"&&r["proof"]["reason"]==reason));
        }
        assert!(!a.to_string().contains("PRIVATE_NOTE"));assert!(!a.to_string().contains("not-a-readme.md"));assert!(rows.iter().all(|r|r["proof"]["contents_read"]==false));
        let saved=cat.save(&observed).unwrap();assert_eq!(saved["inserted"],saved["candidates_observed"]);
        let normal=cat.list_normal_roles().unwrap();let ordinary=normal["items"].as_array().unwrap();
        let raw=cat.list().unwrap();let raw_rows=raw["items"].as_array().unwrap();
        assert!(raw_rows.iter().any(|r|r["source_family"]=="project_names"&&r["relative_group_path"]=="Library"),"{raw}");
        assert_eq!(ordinary.iter().filter(|r|r["relative_group_path"]=="Library").count(),1);
        assert!(ordinary.iter().any(|r|r["relative_group_path"]=="Independent"&&r["source_family"]=="project_names"));
        assert_eq!(ordinary.iter().filter(|r|r["category"]=="resource").count(),2);
        assert_eq!(ordinary.iter().filter(|r|r["source_family"]=="resource_collections"&&r["category"]=="unclassified").count(),2);
        let ids:std::collections::BTreeSet<_>=ordinary.iter().filter(|r|r["source_family"]=="resource_collections").map(|r|r["provisional_id"].to_string()).collect();
        drop(cat);let cat=QualificationCatalog::open(&data).unwrap();assert_eq!(cat.list_normal_roles().unwrap(),normal);
        assert_eq!(cat.save(&scan(&root)).unwrap()["inserted"],0);
        let repeat=cat.list_normal_roles().unwrap();
        assert_eq!(repeat["items"].as_array().unwrap().iter().filter(|r|r["source_family"]=="resource_collections").map(|r|r["provisional_id"].to_string()).collect::<std::collections::BTreeSet<_>>(),ids);
        assert_eq!(cat.list().unwrap()["items"].as_array().unwrap().iter().filter(|r|r["relative_group_path"]=="Library"&&r["source_family"]=="project_names").count(),1);
        let c=connection(&data,false).unwrap();
        assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep me");
        assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),11);
        println!("S3A_NORMAL_LIST={repeat}");
    }
    #[test]
    fn s3a_projection_keeps_reliable_installed_and_newer_rows(){
        let root=serde_json::json!({"volume_id":"v","file_id":"r"});
        let base=serde_json::json!({"root_identity":root,"relative_group_path":"Vault","last_seen_revision":4,"source_family":"project_names"});
        let mut installed=base.clone();installed["source_family"]=serde_json::json!("software_names");
        installed["group_evidence"]=serde_json::json!({"automatic_installed_classification":{"category":"installed"}});
        let mut newer=base.clone();newer["last_seen_revision"]=serde_json::json!(6);
        let mut different=base.clone();
        different["group_evidence"]=serde_json::json!({"automatic_classification":{"proof":{"directory_identity":{"volume_id":"v","file_id":"old"} } }});
        let mut items=vec![base,installed.clone(),newer.clone(),different.clone()];
        let collection=serde_json::json!({"root_identity":root,"relative_group_path":"Vault","last_seen_revision":5,"source_family":"resource_collections","category":"resource","resource_evidence":{"proof":{"directory_identity":{"volume_id":"v","file_id":"new"}}}});
        super::project(&mut items,vec![collection.clone()]);assert_eq!(items,vec![installed,newer,different,collection]);
    }
}

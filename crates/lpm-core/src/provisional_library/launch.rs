//! Start only a current ordinary EXE, with configuration resolved from the catalog.
use super::{current_catalog,list_snapshot,report_snapshot,verified_installation_proof,known_installed_component,INSTALLED_POLICY,INSTALLED_VERIFIED,QualificationCatalog,R};
use super::open_location::{self,Location,stable_id,unique};
use crate::{automatic_independent_entry as independent,err,migration,CoreError};
use pandian_m1_scopes::{normalize,Identity};
use serde_json::{json,Value};
#[cfg(windows)] use std::path::Path;

fn unavailable()->CoreError{err("ERR_LAUNCH_UNAVAILABLE","没有当前已核对的唯一启动入口。请重新盘点或选择其他对象。")}
fn changed()->CoreError{err("ERR_STALE_REVISION","启动入口已变化或无法核对，未启动。请重新盘点后重试。")}

#[derive(Debug)]
pub(super) struct Target{pub(super) directory:Location,exe:String,relative:String,root_json:Value,registration:Value,entry:Value,identity:Identity}

fn resolve(row:&Value,summary:&Value,report:&Value,id:&str)->R<Target>{
    let key=row["last_report_digest"].as_str().filter(|s|stable_id(s)).ok_or_else(unavailable)?;
    let role=&row["automatic_independent_role"];
    let a=&row["group_evidence"]["automatic_installed_classification"];
    let proof=&a["proof"];let witness=&proof["independent_entry"];let entry=&witness["entry"];
    let root=&row["root_identity"];
    if row["source_family"]!="software_names" || row["category"]!="unclassified"
        || row["normal_observation"]["state"]!="observed" || row["manual_ignored"]==true
        || (!row["manual_category"].is_null()&&row["manual_category"]!="independent")
        || !row["manual_category_current_collection"].is_null()
        || !row["automatic_component_role"].is_null()
        || role["policy"]!=independent::POLICY||role["basis_report_digest"]!=key
        || role["owner_verified"]!=false||role["execution_verified"]!=false
        || a["basis_report_digest"]!=key||a["policy"]!=INSTALLED_POLICY||a["category"]!="installed"
        || a["reason"]!=INSTALLED_VERIFIED||a["relative_root"]!=row["relative_group_path"]
        || summary["report_digest"]!=key||role["entry_basename"]!=entry["basename"]
        || role["entry_identity"]!=entry["file_identity"]
        || known_installed_component(proof)||!verified_installation_proof(proof,root)||!independent::valid(witness,proof,root)
    {return Err(unavailable())}
    let relative=row["relative_group_path"].as_str().ok_or_else(unavailable)?;
    let block=&report["automatic_installed_classification"];
    if block["policy"]!=INSTALLED_POLICY||block["registry_complete"]!=true{return Err(unavailable())}
    let current=unique(&block["groups"],"relative_root",relative)?;
    if current["category"]!="installed"||current["reason"]!=INSTALLED_VERIFIED||current["proof"]!=*proof{return Err(unavailable())}
    let name=entry["basename"].as_str().ok_or_else(unavailable)?;
    let size=entry["size_bytes"].as_u64().ok_or_else(unavailable)?;
    let prod=proof["display_name"].as_str().ok_or_else(unavailable)?;
    if independent::candidate(&report["software_candidates"],relative,prod)!=Some((name,size)){return Err(unavailable())}
    let directory=open_location::resolve(row,summary,report,id)?;
    if directory.file||relative=="."{return Err(unavailable())}
    let instance=directory.target_id.volume_instance.clone().ok_or_else(unavailable)?;
    if open_location::saved_instance(proof["directory_identity"]["volume_instance"].as_str().ok_or_else(unavailable)?)?!=instance{return Err(unavailable())}
    let exe=normalize(&format!("{}\\{}",directory.path.trim_end_matches('\\'),name)).map_err(|_|unavailable())?;
    let identity=Identity{volume_id:entry["file_identity"]["volume_id"].as_str().ok_or_else(unavailable)?.into(),
        file_id:entry["file_identity"]["file_id"].as_str().ok_or_else(unavailable)?.into(),volume_instance:Some(instance)};
    Ok(Target{directory,exe,relative:relative.into(),root_json:root.clone(),registration:proof.clone(),entry:entry.clone(),identity})
}
impl Target {
    pub(super) fn dto(&self,id:&str)->R<Value>{
        let key=super::manual_entry::entry_id(id,&super::manual_entry::owner_key(&self.directory),
            &self.identity.volume_id,self.identity.volume_instance.as_deref().ok_or_else(changed)?,&self.identity.file_id);
        Ok(json!({"entry_id":key,"source":"automatic","path":self.exe,"cwd":self.directory.path}))
    }
}

pub(super) fn current_target(row:&Value,reports:&Value,report:&Value,id:&str)->R<Target>{
    let key=row["last_report_digest"].as_str().filter(|s|stable_id(s)).ok_or_else(unavailable)?;
    resolve(row,unique(reports,"report_digest",key)?,report,id)
}

pub(super) struct Prepared {
    pub(super) location: Location,
    pub(super) default_cwd: String,
    #[cfg(windows)]
    pub(super) lease: pandian_m1_scopes::RootLease,
    #[cfg(windows)]
    pub(super) exe: String,
    #[cfg(windows)]
    pub(super) console: bool,
}

impl Prepared {
    pub(super) fn recheck(&self)->R<()> {
        #[cfg(windows)]
        self.lease.recheck_volume().map_err(|_|changed())?;
        Ok(())
    }
}

pub(super) fn prepare_choice(tx:&rusqlite::Transaction<'_>,listing:&Value,row:&Value,id:&str,selected:&Value)->R<Prepared>{
    let entry=selected["entry_id"].as_str().ok_or_else(changed)?;
    if selected["source"]=="manual" {
        let live=super::manual_entry::prepare_launch(tx,listing,id,entry)?.ok_or_else(changed)?;
        return super::manual_entry::prepare_selected(live);
    }
    let key=row["last_report_digest"].as_str().ok_or_else(changed)?;
    let report=report_snapshot(tx,key)?;
    let target=current_target(row,&listing["reports"],&report,id)?;
    let current=target.dto(id)?;
    if ["entry_id","source","path","cwd"].iter().any(|field|current[*field]!=selected[*field]) {
        return Err(changed());
    }
    prepare_automatic(&target)
}

impl QualificationCatalog {
    pub fn launch_candidate(&self,id:&str)->R<Value>{
        self.launch_candidate_impl(id,None)
    }

    pub fn launch_candidate_entry(&self,id:&str,entry:&str,revision:i64)->R<Value>{
        if !stable_id(entry)||revision<=0{return Err(err("ERR_VALIDATION","入口标识或版本无效。"))}
        self.launch_candidate_impl(id,Some((entry,revision)))
    }

    fn launch_candidate_impl(&self,id:&str,selection:Option<(&str,i64)>)->R<Value>{
        if !stable_id(id){return Err(err("ERR_VALIDATION","候选标识无效。"))}
        self.ensure_current()?;
        let mut connection=current_catalog(&self.data,false)?;
        let tx=connection.transaction()?;
        let listing=list_snapshot(&tx,true)?;
        migration::verify_path(&self.data,&self.guard)?;
        let row=unique(&listing["items"],"provisional_id",id).map_err(|_|unavailable())?;
        if row["exclusive_component"]["state"]=="active"{return Err(unavailable())}
        let choices=row["launch_choices"].as_array().filter(|list|!list.is_empty()).ok_or_else(unavailable)?;
        let selected=match selection {
            Some((entry,revision))=>{
                if listing["global_revision"].as_i64()!=Some(revision){return Err(changed())}
                unique(&row["launch_choices"],"entry_id",entry).map_err(|_|changed())?
            }
            None if choices.len()==1=>&choices[0],
            None=>return Err(err("ERR_LAUNCH_UNAVAILABLE","此对象有多个入口，请先明确选择要启动的一项。")),
        };
        let entry=selected["entry_id"].as_str().ok_or_else(changed)?;
        let target=prepare_choice(&tx,&listing,row,id,selected)?;
        let binding=super::launch_cwd::Binding::new(id,&target.location,entry);
        let configured=super::launch_cwd::read(&tx,&binding)?;
        tx.commit()?;
        migration::verify_path(&self.data,&self.guard)?;
        let pid=super::launch_cwd::start(&target,configured.as_ref())?;
        eprintln!("ordinary_launch_created candidate_id={id} pid={pid}");
        Ok(json!({"started":true,"pid":pid}))
    }
}

#[cfg(windows)]
fn prepare_automatic(target:&Target)->R<Prepared>{
    let (lease,leaf)=pandian_m1_scopes::lease_for_browse(&target.exe,true).map_err(|_|changed())?;
    if !leaf.path.eq_ignore_ascii_case(&target.exe)||leaf.identity!=target.identity
        ||!lease.directories.iter().any(|d|d.path.eq_ignore_ascii_case(&target.directory.root)&&d.identity==target.directory.root_id)
        ||!lease.directories.last().is_some_and(|d|d.path.eq_ignore_ascii_case(&target.directory.path)&&d.identity==target.directory.target_id)
    {return Err(changed())}
    let bare=target.identity.volume_instance.as_deref().ok_or_else(changed)?;
    let instance=format!(r"\\?\Volume{{{}}}\",open_location::saved_instance(bare)?);
    let name=target.entry["basename"].as_str().ok_or_else(changed)?;
    let size=target.entry["size_bytes"].as_u64().ok_or_else(changed)?;
    let live=pandian_scanner::shallow_independent_entry::observe(Path::new(&target.directory.root),&target.root_json,&instance,
        &target.relative,&target.registration["directory_identity"],name,size).ok_or_else(changed)?;
    if live!=target.entry||pandian_scanner::shallow_independent_entry::app_paths(Path::new(&target.directory.root),&target.relative,&live).is_none()
    {return Err(changed())}
    lease.recheck_volume().map_err(|_|changed())?;
    Ok(Prepared{lease,location:target.directory.clone(),exe:leaf.path,
        default_cwd:target.directory.path.clone(),console:target.entry["pe"]["subsystem"]==3})
}
#[cfg(windows)]
pub(super) fn spawn_direct(exe:&str,cwd:&str,console:bool)->R<u32>{
    use std::os::windows::process::CommandExt;
    let mut command=std::process::Command::new(exe);
    command.current_dir(cwd);
    if console{command.creation_flags(0x00000010);}
    let child=command.spawn().map_err(|e|err("ERR_LAUNCH_UNAVAILABLE",&format!("未能启动程序：{e}")))?;
    Ok(child.id())
}
#[cfg(not(windows))]
fn prepare_automatic(_: &Target)->R<Prepared>{Err(unavailable())}

#[cfg(all(windows,test))]
fn start(target:&Target)->R<u32>{
    super::launch_cwd::start(&prepare_automatic(target)?,None)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::provisional_library::digest;
    fn sample()->(Value,Value,Value,String){
        let root=json!({"volume_id":"win-01234567","file_id":"0000000000000001"});
        let guid="11111111-2222-3333-4444-555555555555";
        let directory=json!({"volume_id":"win-01234567","file_id":"0000000000000002"});
        let file=json!({"volume_id":"win-01234567","file_id":"0000000000000003"});
        let key="a".repeat(64);let rel="Tools/Sample";
        let entry=json!({"basename":"Sample.exe","directory_identity":directory,"file_identity":file,
          "execution_verified":false,"size_bytes":512,"metadata_stamp":{"identity":file,"size":512,"changed":1,"modified":1,"mode":32},
          "pe":{"bytes_checked":158,"characteristics":34,"machine":34404,"optional_magic":523,"section_count":1,"subsystem":2}});
        let mut dir=directory.clone();dir["volume_instance"]=json!(guid);
        let proof=json!({"display_name":"Sample","publisher":"Fixture","version":"1","directory_identity":dir,
          "registration_digests":["b".repeat(64)],"independent_entry":{"policy":independent::POLICY,"entry":entry,
          "app_paths":{"policy":"literal_app_paths_four_views_v1","exact_target":true,"physical_match":true,"scope_conflict":false,"user_sources":1,"machine_sources":0},
          "execution_verified":false,"owner_verified":false}});
        let observed=json!({"relative_root":rel,"category":"installed","reason":INSTALLED_VERIFIED,"proof":proof});
        let mut bound=observed.clone();bound["policy"]=json!(INSTALLED_POLICY);bound["basis_report_digest"]=json!(key);
        let report=json!({"root_path":"D:\\","inventory":{"root_identity":root},"software_groups":{"groups":[{"relative_root":rel}]},
          "software_candidates":{"candidates":[{"relative_root":rel,"direct_coverage":"completed","observed_gap_in_subtree":false,
            "evidence":[{"kind":"exe","name_hint":"potential_executable_name","relative_path":format!("{rel}/Sample.exe"),"size_bytes":512}]}]},
          "automatic_installed_classification":{"policy":INSTALLED_POLICY,"registry_complete":true,"root_volume_instance":guid,"groups":[observed]}});
        let summary=json!({"report_digest":key,"root_identity":root,"root_path":"D:\\"});
        let id=digest(json!([root["volume_id"],root["file_id"],"software_names",rel]).to_string().as_bytes());
        let row=json!({"provisional_id":id,"root_identity":root,"category":"unclassified","source_family":"software_names",
          "relative_group_path":rel,"last_report_digest":key,"normal_observation":{"state":"observed"},
          "group_evidence":{"automatic_installed_classification":bound},
          "automatic_independent_role":{"policy":independent::POLICY,"basis_report_digest":key,"entry_basename":"Sample.exe","entry_identity":file,
          "owner_verified":false,"execution_verified":false}});
        (row,summary,report,id)
    }
    #[test]
    fn only_current_ordinary_single_entry_resolves_and_exact_identity_is_required(){
        let (row,summary,report,id)=sample();
        let t=resolve(&row,&summary,&report,&id).unwrap();
        assert_eq!(t.exe,r"D:\Tools\Sample\Sample.exe");assert_eq!(t.directory.path,r"D:\Tools\Sample");
        assert_eq!(t.identity.file_id,"0000000000000003");
        for (field,value) in [("source_family",json!("manual_items")),("manual_ignored",json!(true)),("manual_category",json!("model")),
           ("normal_observation",json!({"state":"partial"})),("automatic_component_role",json!({"role":"helper"})),
           ("manual_category_current_collection",json!({"category":"bundle"})),("automatic_independent_role",Value::Null),
           ("last_report_digest",json!("c".repeat(64)))]{
          let mut invalid=row.clone();invalid[field]=value;assert!(resolve(&invalid,&summary,&report,&id).is_err(),"{field}");
        }
        assert!(resolve(&row,&summary,&report,&"0".repeat(64)).is_err());
        for mutation in 0..5{
         let mut r=report.clone();
         match mutation{
          0=>r["automatic_installed_classification"]["registry_complete"]=json!(false),
          1=>r["automatic_installed_classification"]["groups"][0]["proof"]["independent_entry"]["entry"]["file_identity"]["file_id"]=json!("different"),
          2=>{let v=r["software_candidates"]["candidates"][0]["evidence"][0].clone();r["software_candidates"]["candidates"][0]["evidence"].as_array_mut().unwrap().push(v);}
          3=>r["software_candidates"]["candidates"][0]["direct_coverage"]=json!("partial"),
          _=>r["software_candidates"]["candidates"][0]["evidence"][0]["relative_path"]=json!("Tools/Sample/setup.exe"),
         }
         assert!(resolve(&row,&summary,&r,&id).is_err(),"{mutation}");
        }
    }
    #[cfg(windows)]
    #[test]
    fn live_missing_replaced_or_modified_entry_is_rejected_before_execution(){
        let tmp=tempfile::tempdir().unwrap();let root=tmp.path().join("root");let dir=root.join("Sample");
        std::fs::create_dir_all(&dir).unwrap();let path=dir.join("Sample.exe");
        // Inert header fixture, never run. Native path and stamps are real.
        let mut bytes=vec![0u8;512];bytes[..2].copy_from_slice(b"MZ");bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..68].copy_from_slice(b"PE\0\0");bytes[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[70..72].copy_from_slice(&1u16.to_le_bytes());bytes[84..86].copy_from_slice(&112u16.to_le_bytes());
        bytes[86..88].copy_from_slice(&0x22u16.to_le_bytes());bytes[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        bytes[156..158].copy_from_slice(&2u16.to_le_bytes());std::fs::write(&path,&bytes).unwrap();
        let (root_lease,root_dir)=pandian_m1_scopes::lease_for_browse(root.to_str().unwrap(),false).unwrap();drop(root_lease);
        let (dir_lease,dir_id)=pandian_m1_scopes::lease_for_browse(dir.to_str().unwrap(),false).unwrap();drop(dir_lease);
        let (file_lease,file)=pandian_m1_scopes::lease_for_browse(path.to_str().unwrap(),true).unwrap();drop(file_lease);
        let root_json=json!({"volume_id":root_dir.identity.volume_id,"file_id":root_dir.identity.file_id});
        let d=json!({"volume_id":dir_id.identity.volume_id,"file_id":dir_id.identity.file_id});
        let instance=format!(r"\\?\Volume{{{}}}\",file.identity.volume_instance.as_deref().unwrap());
        let saved=pandian_scanner::shallow_independent_entry::observe(&root,&root_json,&instance,"Sample",&d,"Sample.exe",512).unwrap();
        let target=Target{directory:Location{root:root_dir.path,path:dir_id.path,root_id:root_dir.identity,target_id:dir_id.identity,file:false},
           exe:file.path,identity:file.identity,relative:"Sample".into(),root_json,registration:json!({"directory_identity":d}),entry:saved};
        bytes[511]=1;std::fs::write(&path,&bytes).unwrap();
        assert_eq!(start(&target).unwrap_err().code,"ERR_STALE_REVISION");
        std::fs::rename(&path,dir.join("old.exe")).unwrap();assert_eq!(start(&target).unwrap_err().code,"ERR_STALE_REVISION");
        std::fs::write(&path,&bytes).unwrap();assert_eq!(start(&target).unwrap_err().code,"ERR_STALE_REVISION");
    }
    #[test]
    fn automatic_target_coexists_without_counting_the_same_confirmed_exe_twice() {
        use rusqlite::params;
        let tmp=tempfile::tempdir().unwrap();
        crate::initialize(tmp.path()).unwrap();
        let mut c=current_catalog(tmp.path(),true).unwrap();
        let tx=c.transaction().unwrap();
        let (mut row,mut summary,report,id)=sample();
        let raw=report.to_string();
        let key=digest(raw.as_bytes());
        row["last_report_digest"]=json!(key);
        row["automatic_independent_role"]["basis_report_digest"]=json!(key);
        row["group_evidence"]["automatic_installed_classification"]["basis_report_digest"]=json!(key);
        summary["report_digest"]=json!(key);
        tx.execute("INSERT INTO provisional_shallow_reports VALUES(?1,?2,?3,?4,?5,'t','t',1)",
            params![key,summary["root_identity"]["volume_id"].as_str().unwrap(),summary["root_identity"]["file_id"].as_str().unwrap(),
                summary["root_path"].as_str().unwrap(),raw]).unwrap();
        let reports=json!([summary]);
        let auto=current_target(&row,&reports,&report,&id).unwrap();
        let expected=auto.dto(&id).unwrap();
        let projection=|row:&Value|{
            let mut items=[row.clone()];
            super::super::manual_entry::project(&tx,&mut items,&reports).unwrap();
            items[0]["launch_choices"].clone()
        };
        assert_eq!(projection(&row),json!([expected]));
        let install_key=super::super::manual_entry::owner_key(&auto.directory);
        let add=|rev,filename:&str,file_id:&str,preferred|{
            let proof=json!({"volume_instance":auto.identity.volume_instance,
                "stamp":{"file_identity":{"volume_id":auto.identity.volume_id,"file_id":file_id}}});
            tx.execute("INSERT INTO provisional_manual_entrypoints VALUES(?1,?2,?3,?4,?5,?6,'t')",
                params![rev,id,install_key,auto.directory.path,filename,proof.to_string()]).unwrap();
            tx.execute("INSERT INTO provisional_active_launch_entries VALUES(?1,?2)",params![rev,preferred]).unwrap();
        };
        add(2,r"D:\Tools\Sample\Alternate.exe","0000000000000004",true);
        let mixed=projection(&row);
        assert_eq!(mixed.as_array().unwrap().len(),2);
        assert_eq!(mixed[0]["source"],"manual");
        assert_eq!(mixed[1],expected);
        add(3,&auto.exe,&auto.identity.file_id,false);
        let deduped=projection(&row);
        assert_eq!(deduped.as_array().unwrap().len(),2);
        assert_eq!(deduped[0],mixed[0]);
        assert_eq!(deduped[1]["entry_id"],expected["entry_id"]);
        assert_eq!(deduped[1]["source"],"manual");
        tx.execute("DELETE FROM provisional_active_launch_entries WHERE confirmation_revision=3",[]).unwrap();
        add(4,&auto.exe,"0000000000000005",false);
        let replacement=projection(&row);
        assert_eq!(replacement.as_array().unwrap().len(),2);
        assert_ne!(replacement[1]["entry_id"],expected["entry_id"]);
        assert_eq!(replacement[1]["path"],expected["path"]);
        assert_eq!(row["group_evidence"]["automatic_installed_classification"]["proof"],report["automatic_installed_classification"]["groups"][0]["proof"]);
        row["normal_observation"]["state"]=json!("partial");
        assert!(projection(&row).is_null());
    }

}

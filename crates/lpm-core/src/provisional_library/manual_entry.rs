//! Explicit, one-entry local executable selection. Separate from scanner proof and formal assets.
use super::{current_catalog,digest,list_snapshot,report_snapshot,manual_category,manual_items,open_location,QualificationCatalog,R,INSTALLED_POLICY,INSTALLED_VERIFIED,verified_installation_proof,known_installed_component};
use crate::{err,migration,CoreError};
use pandian_m1_scopes::{normalize,Identity};
use rusqlite::{params,OptionalExtension,Transaction,TransactionBehavior};
use serde_json::{json,Value};
use std::collections::BTreeMap;
#[cfg(windows)] use std::path::Path;
fn unavailable()->CoreError{err("ERR_LAUNCH_UNAVAILABLE","没有当前可核对的可运行对象或合法入口。请选择本对象内的普通 EXE。")}
fn changed()->CoreError{err("ERR_STALE_REVISION","对象或入口已变化，未执行。请重新选择并确认。")}
#[derive(Debug)]
struct Owner{location:open_location::Location,key:String}
fn owner(row:&Value,reports:&Value,original:Option<&Value>)->R<Owner>{
 if row["manual_ignored"]==true||!row["automatic_component_role"].is_null(){return Err(unavailable())}
 let id=row["provisional_id"].as_str().filter(|s|open_location::stable_id(s)).ok_or_else(unavailable)?;
 let chosen=row["manual_category"].as_str();
 let allowed=|c:&str|matches!(c,"independent"|"project"|"bundle");
 let location=if row["source_family"]=="manual_items"{
   if !chosen.is_some_and(allowed){return Err(unavailable())}
   manual_items::resolve_location(row,id)?
 }else{
   if row["normal_observation"]["state"]!="observed"||!row["manual_category_current_collection"].is_null(){return Err(unavailable())}
   let report=original.ok_or_else(unavailable)?;
   let key=row["last_report_digest"].as_str().ok_or_else(unavailable)?;
   let summary=open_location::unique(reports,"report_digest",key)?;
   if summary["root_path"]!=report["root_path"]||summary["root_identity"]!=row["root_identity"]{return Err(unavailable())}
   let family=row["source_family"].as_str().ok_or_else(unavailable)?;
   let rel=row["relative_group_path"].as_str().ok_or_else(unavailable)?;
   let root=&row["root_identity"];
   let installed=&report["automatic_installed_classification"];
   let installation=open_location::unique(&installed["groups"],"relative_root",rel).ok().filter(|i|i["category"]=="installed"&&i["reason"]==INSTALLED_VERIFIED
    &&installed["registry_complete"]==true&&installed["policy"]==INSTALLED_POLICY&&verified_installation_proof(&i["proof"],root));
   if installation.is_some_and(|i|known_installed_component(&i["proof"])){return Err(unavailable())}
   let automatic=match family{
    "software_names"=>installation.is_some(),
    "project_names"=>open_location::group_proof(report,family,rel,root).is_ok(),
    "bundle_collections"=>row["bundle_evidence"]["proof"]["status"]=="verified",
    _=>false,
   };
   if !chosen.map(allowed).unwrap_or(automatic){return Err(unavailable())}
   let physical=manual_category::physical_key(row,report).ok_or_else(unavailable)?;
   let vol=physical[0].as_str().ok_or_else(unavailable)?.to_owned();
   let root_file=physical[1].as_str().ok_or_else(unavailable)?.to_owned();
   let instance=physical[2].as_str().ok_or_else(unavailable)?.to_owned();
   let target=physical[3].as_str().ok_or_else(unavailable)?.to_owned();
   let (root,path)=open_location::absolute(summary["root_path"].as_str().ok_or_else(unavailable)?,rel,false)?;
   if path.eq_ignore_ascii_case(&root){return Err(unavailable())} // selecting whole drive is not a resource
   open_location::Location{root,path,root_id:Identity{volume_id:vol.clone(),file_id:root_file,volume_instance:Some(instance.clone())},
     target_id:Identity{volume_id:vol,file_id:target,volume_instance:Some(instance)},file:false}
 };
 if location.file{
   // The bounded PE observer needs a proper parent below its validated root.
   // A loose drive-root EXE cannot be configured by this narrow first release.
   let parent=location.path.rsplit_once('\\').map(|(parent,_)|parent).ok_or_else(unavailable)?;
   if parent.trim_end_matches('\\').eq_ignore_ascii_case(location.root.trim_end_matches('\\')){return Err(err("ERR_LAUNCH_UNAVAILABLE","当前暂不支持直接位于盘符根目录的单文件入口。"))}
 }
 let scope=digest(json!([location.target_id.volume_id,location.target_id.volume_instance,location.target_id.file_id,location.file]).to_string().as_bytes());
 Ok(Owner{location,key:scope})
}
fn owner_snapshot(tx:&Transaction<'_>,listing:&Value,id:&str)->R<Owner>{
 let row=open_location::unique(&listing["items"],"provisional_id",id).map_err(|_|unavailable())?;
 let report=if row["source_family"]=="manual_items"{None}else{Some(report_snapshot(tx,row["last_report_digest"].as_str().ok_or_else(unavailable)?)?)};
 owner(row,&listing["reports"],report.as_ref())
}
fn may_exe(name:&str)->bool{
 let lower=name.to_ascii_lowercase();let Some(stem)=lower.strip_suffix(".exe")else{return false};
 if stem.is_empty()||name.contains(['\\','/',':']){return false}
 let maintenance=["setup","install","installer","unins","uninstall","uninstaller","update","updater","repair","crash","crashreporter","bootstrapper","service","helper","runtime","driver","maintenance","vcredist","vc_redist","patch"];
 !maintenance.iter().any(|term|stem.starts_with(term)||stem.ends_with(term)||stem.split(|c:char|!c.is_alphanumeric()).any(|word|word==*term))
}
#[cfg(windows)]
pub(super) struct Live{lease:pandian_m1_scopes::RootLease,path:String,cwd:String,proof:Value}
#[cfg(windows)]
fn observe(owner:&Owner,path:&str)->R<Live>{
 let location=&owner.location;
 let path=normalize(path).map_err(|_|unavailable())?;
 let (lease,leaf)=pandian_m1_scopes::lease_for_browse(&path,true).map_err(|_|changed())?;
 if !leaf.path.eq_ignore_ascii_case(&path)||!lease.directories.iter().any(|d|d.path.eq_ignore_ascii_case(&location.root)&&d.identity==location.root_id)
    || leaf.identity.volume_instance!=location.target_id.volume_instance{return Err(changed())}
 let within=if location.file{leaf.path.eq_ignore_ascii_case(&location.path)&&leaf.identity==location.target_id}
    else{lease.directories.iter().any(|d|d.path.eq_ignore_ascii_case(&location.path)&&d.identity==location.target_id)};
 if !within{return Err(unavailable())}
 let parent=lease.directories.last().ok_or_else(unavailable)?;
 let name=Path::new(&leaf.path).file_name().and_then(|n|n.to_str()).filter(|n|may_exe(n)).ok_or_else(unavailable)?;
 let root=location.root.trim_end_matches('\\');
 if parent.path.len()<=root.len()||!parent.path.get(..root.len()).is_some_and(|s|s.eq_ignore_ascii_case(root))||parent.path.as_bytes().get(root.len())!=Some(&b'\\'){return Err(unavailable())}
 let rel=parent.path[root.len()+1..].replace('\\',"/");
 let bare=leaf.identity.volume_instance.as_deref().ok_or_else(changed)?;
 let instance=format!(r"\\?\Volume{{{}}}\",open_location::saved_instance(bare)?);
 let root_json=json!({"volume_id":location.root_id.volume_id,"file_id":location.root_id.file_id});
 let parent_json=json!({"volume_id":parent.identity.volume_id,"file_id":parent.identity.file_id});
 let size=std::fs::metadata(&leaf.path).map_err(|_|changed())?.len();
 let proof=pandian_scanner::shallow_independent_entry::observe(Path::new(&location.root),&root_json,&instance,&rel,&parent_json,name,size).ok_or_else(changed)?;
 if proof["file_identity"]["volume_id"]!=leaf.identity.volume_id||proof["file_identity"]["file_id"]!=leaf.identity.file_id{return Err(changed())}
 lease.recheck_volume().map_err(|_|changed())?;
 Ok(Live{path:leaf.path,cwd:parent.path.clone(),proof:json!({"stamp":proof,"volume_instance":bare}),lease})
}
#[cfg(not(windows))]
pub(super) struct Live{path:String,cwd:String,proof:Value}
#[cfg(not(windows))]
fn observe(_: &Owner,_:&str)->R<Live>{Err(unavailable())}
fn chosen(tx:&Transaction<'_>,id:&str,owner:&Owner)->R<Option<Value>>{
 let row:Option<(String,String,String)>=tx.query_row("SELECT owner_path,entry_path,entry_json FROM provisional_manual_entrypoints WHERE candidate_id=?1 AND object_key=?2 ORDER BY revision DESC LIMIT 1",params![id,owner.key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
 row.map(|(old,path,encoded)|->R<Value>{
  let proof:Value=serde_json::from_str(&encoded).map_err(|_|changed())?;
  let (cwd,_)=path.rsplit_once('\\').ok_or_else(changed)?;
  Ok(json!({"owner_path":old,"path":path,"cwd":cwd,"proof":proof}))
 }).transpose()
}
pub(super) fn project(tx:&Transaction<'_>,items:&mut [Value],reports:&Value)->R<()>{
 let mut cache=BTreeMap::<String,Value>::new();
 for row in items{
  if !matches!(row["source_family"].as_str(),Some("manual_items"|"project_names"|"software_names"|"bundle_collections"|"resource_collections")){continue}
  let id=row["provisional_id"].as_str().unwrap_or("").to_owned();
  let report=if row["source_family"]=="manual_items"{None}else{
   let Some(key)=row["last_report_digest"].as_str()else{continue};
   if !cache.contains_key(key){cache.insert(key.into(),report_snapshot(tx,key)?);}
   cache.get(key)
  };
  let Ok(o)=owner(row,reports,report)else{continue};
  row["manual_launch_available"]=json!(true);
  if let Some(saved)=chosen(tx,&id,&o)?{row["manual_launch_entry"]=json!({"path":saved["path"],"cwd":saved["cwd"]});}
 }
 Ok(())
}
fn selection(id:&str,owner:&Owner,live:&Live,rev:i64)->String{
 digest(json!([id,owner.key,owner.location.path,live.path,live.proof,rev]).to_string().as_bytes())
}
impl QualificationCatalog{
 pub fn preview_manual_entry(&self,id:&str,path:&str)->R<Value>{
  self.ensure_current()?;
  let mut c=current_catalog(&self.data,false)?;let tx=c.transaction()?;let listing=list_snapshot(&tx,true)?;
  let owner=owner_snapshot(&tx,&listing,id)?;let live=observe(&owner,path)?;
  let revision=listing["global_revision"].as_i64().ok_or_else(changed)?;
  let token=selection(id,&owner,&live,revision);
  tx.commit()?;migration::verify_path(&self.data,&self.guard)?;
  Ok(json!({"status":"ready","candidate_id":id,"selection_token":token,"path":live.path,"cwd":live.cwd,"expected_revision":revision}))
 }
 pub fn confirm_manual_entry(&self,id:&str,path:&str,token:&str,expected:i64)->R<Value>{
  self.ensure_current()?;
  let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
  migration::verify_path(&self.data,&self.guard)?;
  let listing=list_snapshot(&tx,true)?;
  if listing["global_revision"].as_i64()!=Some(expected){return Err(changed())}
  let owner=owner_snapshot(&tx,&listing,id)?;let live=observe(&owner,path)?;
  if selection(id,&owner,&live,expected)!=token{return Err(changed())}
  let next=expected.checked_add(1).ok_or_else(changed)?;
  if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,expected])?!=1{return Err(changed())}
  tx.execute("INSERT INTO provisional_manual_entrypoints VALUES(?1,?2,?3,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",params![next,id,owner.key,owner.location.path,live.path,live.proof.to_string()])?;
  #[cfg(windows)] live.lease.recheck_volume().map_err(|_|changed())?;
  migration::verify_path(&self.data,&self.guard)?;
  tx.commit()?;
  Ok(json!({"saved":true,"path":live.path,"cwd":live.cwd,"global_revision":next}))
 }
}
/// Prefer the user's confirmed entry only for the exact same currently eligible object.
/// Invalid saved entries intentionally fail, not silently fall back.
pub(super) fn prepare_launch(tx:&Transaction<'_>,listing:&Value,id:&str)->R<Option<Live>>{
 let Ok(o)=owner_snapshot(tx,listing,id)else{return Ok(None)};
 let Some(saved)=chosen(tx,id,&o)?else{return Ok(None)};
 if !saved["owner_path"].as_str().is_some_and(|p|p.eq_ignore_ascii_case(&o.location.path)){return Err(changed())}
 let valid=observe(&o,saved["path"].as_str().ok_or_else(changed)?)?;
 if valid.proof!=saved["proof"]{return Err(changed())}
 Ok(Some(valid))
}
pub(super) fn start_selected(valid:&Live)->R<u32>{
 #[cfg(windows)]{
   valid.lease.recheck_volume().map_err(|_|changed())?;
   return super::launch::spawn_direct(&valid.path,&valid.cwd,valid.proof["stamp"]["pe"]["subsystem"]==3)
 }
 #[cfg(not(windows))]{Err(unavailable())}
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn daily_exe_names_reject_explicit_maintenance_and_suffixes(){
  for name in ["Demo.exe","AppLauncher.exe","My Tool.exe","app32.EXE"]{assert!(may_exe(name),"{name}");}
  for name in ["setup.exe","ToolUninstall.exe","BandizipUpdater.exe","App-setup.exe","App-helper-x64.exe","VC_redist.exe","driver.exe","x-runtime.exe","a.dll","a.bat","xx/ok.exe","C:ok.exe"]{assert!(!may_exe(name),"{name}");}
 }

    #[cfg(windows)]
    #[test] fn selection_is_bound_to_real_owner_and_file_stamp_and_never_executes_on_save(){
      let tmp=tempfile::tempdir().unwrap();let data=tmp.path().join("catalog");let dir=tmp.path().join("LocalApp");let outside=tmp.path().join("OtherApp");
      std::fs::create_dir(&data).unwrap();std::fs::create_dir(&dir).unwrap();std::fs::create_dir(&outside).unwrap();
      crate::initialize(&data).unwrap();
      let mut bytes=vec![0u8;512];bytes[..2].copy_from_slice(b"MZ");bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
      bytes[64..68].copy_from_slice(b"PE\0\0");bytes[68..70].copy_from_slice(&0x8664u16.to_le_bytes());bytes[70..72].copy_from_slice(&1u16.to_le_bytes());
      bytes[84..86].copy_from_slice(&112u16.to_le_bytes());bytes[86..88].copy_from_slice(&0x22u16.to_le_bytes());bytes[88..90].copy_from_slice(&0x20bu16.to_le_bytes());bytes[156..158].copy_from_slice(&2u16.to_le_bytes());
      let exe=dir.join("Demo.exe");let different=outside.join("Other.exe");let helper=dir.join("ToolUninstall.exe");
      for path in [&exe,&different,&helper]{std::fs::write(path,&bytes).unwrap();}
      let false_exe=dir.join("False.exe");std::fs::write(&false_exe,b"not executable").unwrap();
      let cat=QualificationCatalog::open(&data).unwrap();let p=cat.preview_manual_item(dir.to_str().unwrap(),false).unwrap();
      let added=cat.add_manual_item(p["path"].as_str().unwrap(),false,p["selection_token"].as_str().unwrap(),"Fixture","independent",p["expected_revision"].as_i64().unwrap()).unwrap();
      let id=added["candidate_id"].as_str().unwrap();let rev=added["global_revision"].as_i64().unwrap();
      let before=std::fs::read(data.join("catalog.sqlite3")).unwrap();
      for invalid in [&different,&helper,&false_exe]{assert!(cat.preview_manual_entry(id,invalid.to_str().unwrap()).is_err());}
      assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),before);
      let preview=cat.preview_manual_entry(id,exe.to_str().unwrap()).unwrap();let token=preview["selection_token"].as_str().unwrap();
      assert!(cat.confirm_manual_entry(id,exe.to_str().unwrap(),token,rev+1).is_err());
      bytes[511]=1;std::fs::write(&exe,&bytes).unwrap();
      assert!(cat.confirm_manual_entry(id,exe.to_str().unwrap(),token,rev).is_err());
      assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),before);
      let next=cat.preview_manual_entry(id,exe.to_str().unwrap()).unwrap();
      let saved=cat.confirm_manual_entry(id,exe.to_str().unwrap(),next["selection_token"].as_str().unwrap(),rev).unwrap();
      assert_eq!(saved["global_revision"],rev+1);assert_eq!(saved["saved"],true);
      let after=std::fs::read(data.join("catalog.sqlite3")).unwrap();
      assert!(cat.confirm_manual_entry(id,exe.to_str().unwrap(),next["selection_token"].as_str().unwrap(),rev).is_err());
      assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),after);
      std::fs::rename(&exe,dir.join("old.exe")).unwrap();
      assert!(cat.launch_candidate(id).is_err()); // missing, no fallback or execution
      assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),after);
    }

}

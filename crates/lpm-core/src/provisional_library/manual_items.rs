//! User-attested local objects, separate from scanner reports and formal assets.
use super::{current_catalog,digest,list_snapshot,manual_category,open_location,report_snapshot,QualificationCatalog};
use crate::{err,migration,R};
use pandian_m1_scopes::{normalize,Identity};
use rusqlite::{params,OptionalExtension,Transaction,TransactionBehavior};
use serde_json::{json,Value};
use std::collections::BTreeMap;

fn unavailable()->crate::CoreError{err("ERR_LOCATION_UNAVAILABLE","无法核对已存在的本机普通文件或目录。")}
fn stale()->crate::CoreError{err("ERR_STALE_REVISION","项目库或所选对象已有变动，请重新选择。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","人工补录对象记录无法核验。")}
fn valid_name(name:&str)->bool{!name.is_empty()&&name.trim()==name&&name.chars().count()<=120&&!name.chars().any(char::is_control)}
fn object_key(volume:&str,instance:&str,file_id:&str,is_file:bool)->Value{json!([volume,instance,file_id,is_file])}
fn manual_id(key:&Value)->String{digest(json!(["manual-item-v1",key]).to_string().as_bytes())}
pub(super) fn manual_key(row:&Value)->Option<Value>{
    let v=row["manual_volume_id"].as_str()?;
    let instance=open_location::saved_instance(row["manual_volume_instance"].as_str()?).ok()?;
    let file=row["manual_file_id"].as_str()?;
    Some(object_key(v,&instance,file,row["manual_is_file"].as_bool()?))
}
fn manual_path(row:&Value)->Option<String>{normalize(row["manual_path"].as_str()?).ok()}
pub(super) fn candidate_key(tx:&Transaction<'_>,row:&Value,reports:&[Value],cache:&mut BTreeMap<String,Value>)->R<Option<Value>>{
    if row["source_family"]=="manual_items"{return Ok(manual_key(row))}
    let Some(key)=row["last_report_digest"].as_str()else{return Ok(None)};
    let Some(report)=reports.iter().find(|r|r["report_digest"]==key)else{return Ok(None)};
    if !cache.contains_key(key){cache.insert(key.to_owned(),report_snapshot(tx,key)?);}
    let original=&cache[key];
    if report["root_path"]!=original["root_path"]||report["root_identity"]!=row["root_identity"]{return Ok(None)}
    let Some(physical)=manual_category::physical_key(row,original)else{return Ok(None)};
    let (Some(v),Some(instance),Some(file_id))=(physical[0].as_str(),physical[2].as_str(),physical[3].as_str())else{return Ok(None)};
    let file=matches!(row["source_family"].as_str(),Some("archive_files"|"model_files"));
    Ok(Some(object_key(v,instance,file_id,file)))
}
pub(super) fn candidate_path(row:&Value,reports:&[Value])->Option<String>{
    if row["source_family"]=="manual_items"{return manual_path(row)}
    let key=row["last_report_digest"].as_str()?;
    let report=reports.iter().find(|r|r["report_digest"]==key)?;
    let root=normalize(report["root_path"].as_str()?).ok()?;
    let relative=row["relative_group_path"].as_str().or_else(||row["relative_file_path"].as_str())?;
    if !super::resource_collections::relative(relative){return None}
    if relative=="."{return Some(root)}
    normalize(&format!("{}\\{}",root.trim_end_matches('\\'),relative)).ok()
}
fn chosen_category(row:&Value)->&str{
    row["manual_category"].as_str()
        .or_else(||row["normal_effective_collection_category"].as_str())
        .or_else(||row["category"].as_str()).unwrap_or("unclassified")
}
fn duplicate(tx:&Transaction<'_>,listing:&Value,key:&Value,path:&str)->R<Option<Value>>{
    let reports=listing["reports"].as_array().ok_or_else(corrupt)?;
    let mut cache=BTreeMap::new();let mut exact=Vec::new();let mut uncertain=Vec::new();
    for row in listing["items"].as_array().ok_or_else(corrupt)?{
        let identity=candidate_key(tx,row,reports,&mut cache)?;
        let saved_path=candidate_path(row,reports);
        if identity.as_ref()==Some(key){
            exact.push(json!({"existing_id":row["provisional_id"],"existing_path":saved_path,
              "existing_category":chosen_category(row),"existing_ignored":row["manual_ignored"]==true}));
        }else if identity.is_none()&&saved_path.as_deref().is_some_and(|saved|saved.eq_ignore_ascii_case(path)){
            uncertain.push(json!({"existing_id":row["provisional_id"],"existing_path":saved_path,
              "existing_category":chosen_category(row),"existing_ignored":row["manual_ignored"]==true}));
        }
    }
    if exact.len()==1{let mut r=exact.remove(0);r["status"]=json!("existing");return Ok(Some(r))}
    if !exact.is_empty(){return Ok(Some(json!({"status":"ambiguous","matches":exact})))}
    if !uncertain.is_empty(){return Ok(Some(json!({"status":"uncertain","matches":uncertain})))}
    // An undone manual addition remains historical; avoid the UNIQUE error
    // or silently resurrecting old category/visibility decisions.
    let withdrawn:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM provisional_manual_items m JOIN provisional_undo_events u ON u.target_revision=m.created_revision AND u.target_kind='manual_add' AND u.candidate_id=m.manual_id AND u.object_key=m.manual_id WHERE m.manual_id=?1)",[manual_id(key)],|r|r.get(0))?;
    if withdrawn{return Ok(Some(json!({"status":"withdrawn"})))}
    Ok(None)
}
fn latest(tx:&Transaction<'_>,id:&str,action:&str)->R<Option<String>>{
    Ok(tx.query_row("SELECT value FROM provisional_manual_item_decisions WHERE manual_id=?1 AND action=?2 AND NOT EXISTS (SELECT 1 FROM provisional_undo_events u WHERE u.target_revision=provisional_manual_item_decisions.revision AND u.target_kind=CASE ?2 WHEN 'category' THEN 'manual_category' ELSE 'manual_visibility' END AND u.candidate_id=provisional_manual_item_decisions.manual_id AND u.object_key=provisional_manual_item_decisions.manual_id) ORDER BY revision DESC LIMIT 1",
    params![id,action],|r|r.get(0)).optional()?)
}
fn stored_rows(tx:&Transaction<'_>)->R<Vec<Value>>{
    let mut q=tx.prepare("SELECT manual_id,volume_id,volume_instance,file_id,root_path,root_file_id,object_path,is_file,display_name,initial_category,created_revision,created_at FROM provisional_manual_items WHERE NOT EXISTS(SELECT 1 FROM provisional_undo_events u WHERE u.target_revision=provisional_manual_items.created_revision AND u.target_kind='manual_add' AND u.candidate_id=provisional_manual_items.manual_id AND u.object_key=provisional_manual_items.manual_id) ORDER BY created_revision")?;
    let mut rs=q.query([])?;let mut rows=Vec::new();
    while let Some(r)=rs.next()?{
        let id:String=r.get(0)?;let volume:String=r.get(1)?;let instance:String=r.get(2)?;let file_id:String=r.get(3)?;
        let root:String=r.get(4)?;let root_file:String=r.get(5)?;let path:String=r.get(6)?;let is_file:bool=r.get(7)?;
        let name:String=r.get(8)?;let initial:String=r.get(9)?;let revision:i64=r.get(10)?;let time:String=r.get(11)?;
        let key=object_key(&volume,&instance,&file_id,is_file);
        if manual_id(&key)!=id||!valid_name(&name)||!QualificationCatalog::valid_manual_category(&initial)
            ||normalize(&path).as_deref()!=Ok(path.as_str())||normalize(&root).as_deref()!=Ok(root.as_str())
            ||open_location::saved_instance(&instance).ok().as_deref()!=Some(instance.as_str()){return Err(corrupt())}
        let category=latest(tx,&id,"category")?.unwrap_or(initial);
        let ignored=latest(tx,&id,"visibility")?;
        let mut row=json!({"provisional_id":id,"source_family":"manual_items","category":"unclassified",
          "manual_category":category,"manual_category_available":true,"manual_name":name,"manual_path":path,
          "manual_is_file":is_file,"manual_volume_id":volume,"manual_volume_instance":instance,"manual_file_id":file_id,
          "manual_root_path":root,"manual_root_file_id":root_file,"manual_created_revision":revision,"manual_created_at":time});
        if let Some(ignored)=ignored{row["manual_ignored"]=json!(ignored=="1")}
        rows.push(row);
    }
    Ok(rows)
}
/// Replace only exact physically matched automatic presentation rows. Their
/// original scanner receipts remain intact and are attached as observed clues.
pub(super) fn project(tx:&Transaction<'_>,items:&mut Vec<Value>,reports:&[Value])->R<()>{
    let mut manual=stored_rows(tx)?;if manual.is_empty(){return Ok(())}
    let mut cache=BTreeMap::new();let original=std::mem::take(items);
    for row in original{
        let key=candidate_key(tx,&row,reports,&mut cache)?;
        let matched=key.as_ref().and_then(|key|manual.iter_mut().find(|r|manual_key(r).as_ref()==Some(key)));
        if let Some(m)=matched{
            if m.get("manual_automatic_matches").is_none(){m["manual_automatic_matches"]=json!([])}
            m["manual_automatic_matches"].as_array_mut().ok_or_else(corrupt)?.push(row);
        }else{items.push(row)}
    }
    items.extend(manual);Ok(())
}

pub(super) fn resolve_location(row:&Value,id:&str)->R<open_location::Location>{
    let key=manual_key(row).ok_or_else(corrupt)?;
    if manual_id(&key)!=id{return Err(corrupt())}
    let root=normalize(row["manual_root_path"].as_str().ok_or_else(corrupt)?).map_err(|_|corrupt())?;
    let path=manual_path(row).ok_or_else(corrupt)?;
    let instance=key[1].as_str().ok_or_else(corrupt)?.to_owned();
    let volume=key[0].as_str().ok_or_else(corrupt)?.to_owned();
    let file_id=key[2].as_str().ok_or_else(corrupt)?.to_owned();
    let root_file_id=row["manual_root_file_id"].as_str().ok_or_else(corrupt)?.to_owned();
    Ok(open_location::Location{root,path,root_id:Identity{volume_id:volume.clone(),file_id:root_file_id,volume_instance:Some(instance.clone())},
       target_id:Identity{volume_id:volume,file_id,volume_instance:Some(instance)},file:key[3].as_bool().ok_or_else(corrupt)?})
}
fn bump(tx:&Transaction<'_>,revision:i64)->R<i64>{
    let next=revision.checked_add(1).ok_or_else(corrupt)?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,revision])?!=1{return Err(stale())}
    Ok(next)
}
pub(super) fn edit(tx:&Transaction<'_>,id:&str,action:&str,value:&str,revision:i64)->R<Value>{
    let initial:String=tx.query_row("SELECT initial_category FROM provisional_manual_items WHERE manual_id=?1",[id],|r|r.get(0))?;
    let previous=latest(tx,id,action)?;
    let effective=match action{
      "category" if QualificationCatalog::valid_manual_category(value)=>previous.as_deref().unwrap_or(&initial),
      "visibility" if matches!(value,"0"|"1")=>previous.as_deref().unwrap_or("0"),
      _=>return Err(err("ERR_VALIDATION","人工补录决定无效。"))
    };
    let next=if effective==value{revision}else{
       let next=bump(tx,revision)?;
       tx.execute("INSERT INTO provisional_manual_item_decisions VALUES(?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",params![next,id,action,value,effective])?;
       next
    };
    Ok(if action=="category"{json!({"manual_category":value,"global_revision":next})}else{json!({"manual_ignored":value=="1","global_revision":next})})
}

#[cfg(windows)]
struct Observed{key:Value,root:String,root_file:String,path:String,default_name:String}
#[cfg(windows)]
fn observe(path:&str,file:bool)->R<(pandian_m1_scopes::RootLease,Observed)>{
    let normalized=normalize(path).map_err(|_|unavailable())?;
    let (lease,leaf)=pandian_m1_scopes::lease_for_browse(&normalized,file).map_err(|_|unavailable())?;
    let root=lease.directories.first().ok_or_else(unavailable)?;
    let instance=open_location::saved_instance(leaf.identity.volume_instance.as_deref().ok_or_else(unavailable)?)?;
    if leaf.identity.volume_id!=root.identity.volume_id||root.identity.volume_instance!=leaf.identity.volume_instance{return Err(unavailable())}
    let name=std::path::Path::new(&leaf.path).file_name().and_then(|v|v.to_str()).unwrap_or(&leaf.path).to_owned();
    let key=object_key(&leaf.identity.volume_id,&instance,&leaf.identity.file_id,file);
    let observed=Observed{key,root:root.path.clone(),root_file:root.identity.file_id.clone(),path:leaf.path,default_name:name};
    Ok((lease,observed))
}
#[cfg(windows)]
fn token(o:&Observed,revision:i64)->String{digest(json!(["manual-selection-v1",o.key,o.path,o.root,o.root_file,revision]).to_string().as_bytes())}
impl QualificationCatalog{
    #[cfg(windows)]
    pub fn preview_manual_item(&self,path:&str,file:bool)->R<Value>{
        self.ensure_current()?;
        let (lease,observed)=observe(path,file)?;
        let mut c=current_catalog(&self.data,false)?;let tx=c.transaction()?;
        let listing=list_snapshot(&tx,true)?;
        let revision=listing["global_revision"].as_i64().ok_or_else(corrupt)?;
        let existing=duplicate(&tx,&listing,&observed.key,&observed.path)?;
        tx.commit()?;migration::verify_path(&self.data,&self.guard)?;lease.recheck_volume().map_err(|_|stale())?;
        if let Some(result)=existing{return Ok(result)}
        Ok(json!({"status":"ready","selection_token":token(&observed,revision),"path":observed.path,
          "default_name":observed.default_name,"is_file":file,"expected_revision":revision}))
    }
    #[cfg(not(windows))]
    pub fn preview_manual_item(&self,_path:&str,_file:bool)->R<Value>{Err(unavailable())}

    #[cfg(windows)]
    pub fn add_manual_item(&self,path:&str,file:bool,selection:&str,name:&str,category:&str,expected_revision:i64)->R<Value>{
        if !valid_name(name)||!QualificationCatalog::valid_manual_category(category)||!open_location::stable_id(selection)||expected_revision<1{
            return Err(err("ERR_VALIDATION","人工补录名称或类别无效。"))
        }
        self.ensure_current()?;
        let (lease,observed)=observe(path,file)?;
        if token(&observed,expected_revision)!=selection{return Err(stale())}
        let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        let listing=list_snapshot(&tx,true)?;
        let revision=listing["global_revision"].as_i64().ok_or_else(corrupt)?;
        if revision!=expected_revision{return Err(stale())}
        if let Some(result)=duplicate(&tx,&listing,&observed.key,&observed.path)?{return Ok(result)}
        let id=manual_id(&observed.key);let next=bump(&tx,revision)?;
        tx.execute("INSERT INTO provisional_manual_items VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
           params![id,observed.key[0].as_str().ok_or_else(corrupt)?,observed.key[1].as_str().ok_or_else(corrupt)?,
            observed.key[2].as_str().ok_or_else(corrupt)?,observed.root,observed.root_file,observed.path,file,name,category,next])?;
        lease.recheck_volume().map_err(|_|stale())?;migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
        Ok(json!({"status":"added","candidate_id":id,"global_revision":next,"category":category}))
    }
    #[cfg(not(windows))]
    pub fn add_manual_item(&self,_path:&str,_file:bool,_selection:&str,_name:&str,_category:&str,_expected_revision:i64)->R<Value>{Err(unavailable())}
}

#[cfg(all(test,windows))]
mod tests{
 use super::*;use std::{fs,path::Path};
 fn setup()->(tempfile::TempDir,std::path::PathBuf,std::path::PathBuf){
    let t=tempfile::tempdir().unwrap();let root=t.path().join("scan");let db=t.path().join("catalog");fs::create_dir(&root).unwrap();fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();(t,root,db)
 }
 fn preview(c:&QualificationCatalog,p:&Path,file:bool)->Value{c.preview_manual_item(p.to_str().unwrap(),file).unwrap()}
 fn add(c:&QualificationCatalog,p:&Path,file:bool,name:&str,category:&str)->Value{
   let v=preview(c,p,file);assert_eq!(v["status"],"ready");
   c.add_manual_item(p.to_str().unwrap(),file,v["selection_token"].as_str().unwrap(),name,category,v["expected_revision"].as_i64().unwrap()).unwrap()
 }
 fn rev(v:&Value)->i64{v["global_revision"].as_i64().unwrap()}
 fn find<'a>(v:&'a Value,id:&str)->&'a Value{open_location::unique(&v["items"],"provisional_id",id).unwrap()}
 fn save(c:&QualificationCatalog,root:&Path){
    let id=pandian_scanner::observe_item_identity(root).unwrap();let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
    let output=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();assert!(output.status.success());
    let instance=String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();c.save(&report).unwrap();
 }
 #[test]
 fn manual_file_folder_duplicate_alias_same_name_and_previous_decisions(){
    let (_t,root,db)=setup();let c=QualificationCatalog::open(&db).unwrap();
    let a=root.join("a");let b=root.join("b");fs::create_dir(&a).unwrap();fs::create_dir(&b).unwrap();
    let one=a.join("Same.txt");let two=b.join("Same.txt");fs::write(&one,b"one").unwrap();fs::write(&two,b"two").unwrap();
    let token=preview(&c,&one,true);assert_eq!(token["status"],"ready");
    assert!(c.add_manual_item(one.to_str().unwrap(),true,token["selection_token"].as_str().unwrap(),"","resource",token["expected_revision"].as_i64().unwrap()).is_err());
    let m=add(&c,&one,true,"Same","resource");let id=m["candidate_id"].as_str().unwrap();
    let alias=a.join("hardlink.txt");fs::hard_link(&one,&alias).unwrap();assert_eq!(preview(&c,&alias,true)["existing_id"],id);
    let n=add(&c,&two,true,"Same","unclassified");assert_ne!(n["candidate_id"],id);
    let d=add(&c,&a,false,"Folder","project");assert_ne!(d["candidate_id"],id);
    assert!(c.add_manual_item(one.to_str().unwrap(),true,token["selection_token"].as_str().unwrap(),"Same","resource",token["expected_revision"].as_i64().unwrap()).is_err());
    assert!(c.preview_manual_item(r"\\server\share\missing",true).is_err());
    assert!(c.preview_manual_item(root.join("missing").to_str().unwrap(),true).is_err());
    let list=c.list_normal_roles().unwrap();let m=c.change_candidate_category(id,"model",rev(&list)).unwrap();
    let v=c.set_candidate_ignored(id,true,rev(&m)).unwrap();
    assert!(preview(&c,&one,true)["existing_ignored"]==true);
    c.set_candidate_ignored(id,false,rev(&v)).unwrap();drop(c);let c=QualificationCatalog::open(&db).unwrap();
    let list=c.list_normal_roles().unwrap();assert_eq!(find(&list,id)["manual_category"],"model");assert_eq!(find(&list,id)["manual_ignored"],false);
    assert_eq!(list["items"].as_array().unwrap().len(),3);
    let conn=current_catalog(&db,false).unwrap();assert_eq!(conn.query_row("SELECT count(*) FROM provisional_shallow_reports",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(conn.query_row("SELECT count(*) FROM provisional_manual_item_decisions",[],|r|r.get::<_,i64>(0)).unwrap(),3);
 }
 #[test]
 fn manual_missing_object_later_auto_recognition_dedup_and_replacement(){
    let (t,root,db)=setup();let c=QualificationCatalog::open(&db).unwrap();let vault=root.join("Vault");
    fs::create_dir(&vault).unwrap();let item=add(&c,&vault,false,"My Vault","resource");let id=item["candidate_id"].as_str().unwrap();
    fs::create_dir(vault.join(".obsidian")).unwrap();fs::write(vault.join(".obsidian/app.json"),b"{}").unwrap();fs::write(vault.join("note.md"),b"controlled").unwrap();
    save(&c,&root);let list=c.list_normal_roles().unwrap();let row=find(&list,id);
    assert_eq!(row["manual_category"],"resource");assert_eq!(row["manual_automatic_matches"][0]["category"],"resource");
    assert_eq!(list["items"].as_array().unwrap().len(),1);assert_eq!(preview(&c,&vault,false)["existing_id"],id);
    fs::rename(&vault,t.path().join("old")).unwrap();fs::create_dir(&vault).unwrap();
    let new=add(&c,&vault,false,"New Vault","unclassified");assert_ne!(new["candidate_id"],id);
    let list=c.list_normal_roles().unwrap();assert!(find(&list,new["candidate_id"].as_str().unwrap()).get("manual_automatic_matches").is_none());
    assert_eq!(find(&list,id)["manual_category"],"resource");
 }
 #[test]
 fn manually_adding_an_already_scanned_physical_file_refuses_duplicate(){
    let (_t,root,db)=setup();let c=QualificationCatalog::open(&db).unwrap();let file=root.join("m.gguf");
    fs::write(&file,include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf"))).unwrap();save(&c,&root);
    let list=c.list_normal_roles().unwrap();let row=&list["items"][0];assert_eq!(row["category"],"model");
    let p=preview(&c,&file,true);assert_eq!(p["status"],"existing");assert_eq!(p["existing_id"],row["provisional_id"]);
    let conn=current_catalog(&db,false).unwrap();assert_eq!(conn.query_row("SELECT count(*) FROM provisional_manual_items",[],|r|r.get::<_,i64>(0)).unwrap(),0);
 }
}

//! Undo one latest effective ordinary manual action without mutating its original event.
use super::{current_catalog,list_snapshot,manual_category,manual_items,open_location,report_snapshot,QualificationCatalog};
use crate::{err,migration,R};
use rusqlite::{params,Transaction,TransactionBehavior,OptionalExtension};
use serde_json::{json,Value};
#[cfg(windows)]
use pandian_m1_scopes::{normalize,Identity,RootLease};

#[derive(Debug)]
pub(super) struct Action { pub(super) revision:i64,pub(super) kind:String,pub(super) id:String,pub(super) key:String,pub(super) before:Option<String>,pub(super) after:String }

fn stale()->crate::CoreError{err("ERR_STALE_REVISION","最近的人工操作或项目库已变更，请重新查看后再撤销。")}
fn unavailable()->crate::CoreError{err("ERR_LOCATION_UNAVAILABLE","原对象的位置或物理身份已改变、离线或无法核对；不能撤销到其他对象。")}
fn invalid()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","撤销历史无法核对，未改变原记录。")}

fn latest(tx:&Transaction<'_>)->R<Option<Action>>{
    let mut q=tx.prepare(
        "WITH events(rev,kind,id,object_key,before_value,after_value) AS (
         SELECT revision,'category',candidate_id,object_key,previous_manual_category,category FROM provisional_category_decisions
         UNION ALL SELECT revision,'visibility',candidate_id,object_key,CAST(previous_ignored AS TEXT),CAST(ignored AS TEXT) FROM provisional_visibility_decisions
         UNION ALL SELECT created_revision,'manual_add',manual_id,manual_id,NULL,initial_category FROM provisional_manual_items
         UNION ALL SELECT revision,CASE action WHEN 'category' THEN 'manual_category' ELSE 'manual_visibility' END,manual_id,manual_id,previous_value,value FROM provisional_manual_item_decisions)
         SELECT rev,kind,id,object_key,before_value,after_value FROM events e
         WHERE NOT EXISTS(SELECT 1 FROM provisional_undo_events u WHERE u.target_revision=e.rev AND u.target_kind=e.kind AND u.candidate_id=e.id AND u.object_key=e.object_key)
         ORDER BY rev DESC LIMIT 2")?;
    let a=q.query_map([],|r|Ok(Action{revision:r.get(0)?,kind:r.get(1)?,id:r.get(2)?,key:r.get(3)?,before:r.get(4)?,after:r.get(5)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if a.len()>1&&a[0].revision==a[1].revision{return Err(invalid())}
    let Some(action)=a.into_iter().next()else{return Ok(None)};
    if action.revision<1||!open_location::stable_id(&action.id)||!open_location::stable_id(&action.key){return Err(invalid())}
    if super::batch_category::contains_active_event(tx,action.revision)?{return Err(err("ERR_STALE_REVISION","最近类别变更属于整批操作。请使用撤销最近批量改类别，不能拆开撤销。"))}
    if super::batch_visibility::contains_active_event(tx,action.revision)?{return Err(err("ERR_STALE_REVISION","最近忽略或恢复属于整批操作。请使用撤销最近批量忽略或恢复，不能拆开撤销。"))}
    Ok(Some(action))
}

fn last_undo(tx:&Transaction<'_>)->R<Value>{
    let result=tx.query_row("SELECT u.revision,u.target_revision,u.target_kind,u.candidate_id,m.display_name
       FROM provisional_undo_events u LEFT JOIN provisional_manual_items m ON m.manual_id=u.candidate_id
       WHERE NOT EXISTS(SELECT 1 FROM review_batches b WHERE json_extract(b.undo_payload_json,'$.operation') IN ('ordinary_batch_category_v1','ordinary_batch_visibility_v1') AND u.target_revision>b.before_global_revision AND u.target_revision<=b.after_global_revision)
       ORDER BY u.revision DESC LIMIT 1",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?))).optional()?;
    Ok(match result{None=>Value::Null,Some((revision,target,kind,id,name))=>json!({"revision":revision,"target_revision":target,"kind":kind,"candidate_id":id,"name":name})})
}

fn current<'a>(tx:&Transaction<'_>,a:&Action,listing:&'a Value)->R<(&'a Value,Value)>{
    let row=open_location::unique(&listing["items"],"provisional_id",&a.id).map_err(|_|unavailable())?;
    let manual=row["source_family"]=="manual_items";
    if manual!=a.kind.starts_with("manual_"){return Err(unavailable())}
    if a.kind=="manual_add"&&row["independent_pins"].as_array().is_some_and(|p|!p.is_empty()){
        return Err(err("ERR_LOCATION_UNAVAILABLE","请先解除保持独立的设置，再撤销该人工添加记录。"))
    }
    let physical=if manual{
        if a.key!=a.id||manual_items::manual_key(row).is_none(){return Err(unavailable())}
        manual_items::manual_key(row).ok_or_else(unavailable)?
    }else{
        let report=row["last_report_digest"].as_str().ok_or_else(unavailable)?;
        let original=report_snapshot(tx,report)?;
        let summaries=listing["reports"].as_array().ok_or_else(invalid)?;
        if manual_category::current(row,summaries,&original).as_deref()!=Some(a.key.as_str()){return Err(unavailable())}
        manual_category::physical_key(row,&original).ok_or_else(unavailable)?
    };
    let matches=match a.kind.as_str(){
        "category"|"manual_category"=>row["manual_category"].as_str()==Some(a.after.as_str()),
        "visibility"|"manual_visibility"=>row["manual_ignored"].as_bool()==Some(a.after=="1"),
        "manual_add"=>row["manual_category"].as_str()==Some(a.after.as_str())&&row["manual_ignored"]!=true&&row["manual_created_revision"].as_i64()==Some(a.revision),
        _=>false
    };
    if !matches{return Err(stale())}
    Ok((row,physical))
}

#[cfg(windows)]
pub(super) fn bound_location(a:&Action,row:&Value,physical:&Value,listing:&Value)->R<open_location::Location>{
    if row["source_family"]=="manual_items"{return manual_items::resolve_location(row,&a.id)}
    let reports=listing["reports"].as_array().ok_or_else(invalid)?;
    let report=reports.iter().find(|r|r["report_digest"]==row["last_report_digest"]).ok_or_else(unavailable)?;
    let path=manual_items::candidate_path(row,reports).ok_or_else(unavailable)?;
    let root=normalize(report["root_path"].as_str().ok_or_else(unavailable)?).map_err(|_|unavailable())?;
    let get=|index:usize|physical[index].as_str().map(str::to_owned).ok_or_else(unavailable);
    let volume=get(0)?;let instance=get(2)?;
    let root_id=Identity{volume_id:volume.clone(),file_id:get(1)?,volume_instance:Some(instance.clone())};
    let target_id=Identity{volume_id:volume,file_id:get(3)?,volume_instance:Some(instance)};
    let file=matches!(row["source_family"].as_str(),Some("archive_files"|"model_files"));
    Ok(open_location::Location{root,path,root_id,target_id,file})
}

#[cfg(windows)]
pub(super) fn verify_live(location:&open_location::Location)->R<RootLease>{
    let (lease,leaf)=pandian_m1_scopes::lease_for_browse(&location.path,location.file).map_err(|_|unavailable())?;
    if !leaf.path.eq_ignore_ascii_case(&location.path)||leaf.identity!=location.target_id
       ||!lease.directories.iter().any(|r|r.path.eq_ignore_ascii_case(&location.root)&&r.identity==location.root_id){
        return Err(unavailable());
    }
    Ok(lease)
}

fn description(tx:&Transaction<'_>,a:&Action,listing:&Value,revision:i64)->R<Value>{
    let (row,_)=current(tx,a,listing)?;
    let path=manual_items::candidate_path(row,listing["reports"].as_array().ok_or_else(invalid)?).ok_or_else(unavailable)?;
    let name=row["manual_name"].as_str().map(str::to_owned).unwrap_or_else(||path.trim_end_matches(['\\','/']).rsplit(['\\','/']).next().unwrap_or(&path).to_owned());
    let automatic=row["normal_effective_collection_category"].as_str().or_else(||row["category"].as_str());
    Ok(json!({"available":true,"candidate_id":a.id,"target_revision":a.revision,"expected_revision":revision,
       "kind":a.kind,"name":name,"path":path,"before":a.before,"after":a.after,"automatic_category":automatic,"last_undo":last_undo(tx)?}))
}

impl QualificationCatalog{
    pub fn preview_recent_undo(&self)->R<Value>{
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,false)?;let tx=c.transaction()?;
        let listing=list_snapshot(&tx,true)?;let revision=listing["global_revision"].as_i64().ok_or_else(invalid)?;
        let recent=match latest(&tx){Ok(v)=>v,Err(e) if e.code=="ERR_STALE_REVISION"=>{let v=json!({"available":false,"reason":e.message,"last_undo":last_undo(&tx)?});tx.commit()?;migration::verify_path(&self.data,&self.guard)?;return Ok(v)},Err(e)=>return Err(e)};
        let value=match recent{
            None=>json!({"available":false,"reason":"没有可以撤销的人工操作。","last_undo":last_undo(&tx)?}),
            Some(a)=>match description(&tx,&a,&listing,revision){
                Ok(v)=>v,Err(e) if e.code=="ERR_LOCATION_UNAVAILABLE"||e.code=="ERR_STALE_REVISION"=>json!({"available":false,"reason":e.message,"last_undo":last_undo(&tx)?}),
                Err(e)=>return Err(e)
            }
        };
        tx.commit()?;migration::verify_path(&self.data,&self.guard)?;Ok(value)
    }

    #[cfg(windows)]
    pub fn undo_recent_action(&self,id:&str,target_revision:i64,expected_revision:i64)->R<Value>{
        if !open_location::stable_id(id)||target_revision<1||expected_revision<target_revision{
            return Err(err("ERR_VALIDATION","撤销参数无效。"))
        }
        self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        let listing=list_snapshot(&tx,true)?;
        let revision=listing["global_revision"].as_i64().ok_or_else(invalid)?;
        if revision!=expected_revision{return Err(stale())}
        let a=latest(&tx)?.ok_or_else(stale)?;
        if a.revision!=target_revision||a.id!=id||a.revision>revision{return Err(stale())}
        let (row,physical)=current(&tx,&a,&listing)?;
        let location=bound_location(&a,row,&physical,&listing)?;
        let lease=verify_live(&location)?;
        let next=revision.checked_add(1).ok_or_else(invalid)?;
        tx.execute("INSERT INTO provisional_undo_events VALUES(?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",params![next,a.revision,a.kind,a.id,a.key])?;
        if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,revision])?!=1{return Err(stale())}
        // Re-read the projected state inside the transaction; if the target's
        // remaining effective decision cannot be represented, rollback.
        let revised=list_snapshot(&tx,true)?;
        if a.kind=="manual_add"{
            if revised["items"].as_array().ok_or_else(invalid)?.iter().any(|r|r["provisional_id"]==id){return Err(invalid())}
        }else{
            let changed=open_location::unique(&revised["items"],"provisional_id",id).map_err(|_|unavailable())?;
            let restored=match a.kind.as_str(){
                "category"|"manual_category"=>changed["manual_category"].as_str()==a.before.as_deref(),
                "visibility"=>changed["manual_ignored"].as_bool()==a.before.as_ref().map(|v|v=="1"),
                "manual_visibility"=>changed["manual_ignored"].as_bool().unwrap_or(false)==(a.before.as_deref()==Some("1")),
                _=>false
            };
            if !restored {return Err(invalid())}
        }
        lease.recheck_volume().map_err(|_|unavailable())?;
        // Revalidate the exact object (not simply the volume) immediately
        // before commit. The first lease remains alive across the transaction.
        let _again=verify_live(&location)?;
        migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
        Ok(json!({"undone":true,"candidate_id":id,"target_revision":target_revision,"global_revision":next,"kind":a.kind}))
    }

    #[cfg(not(windows))]
    pub fn undo_recent_action(&self,_id:&str,_target_revision:i64,_expected_revision:i64)->R<Value>{Err(unavailable())}
}

#[cfg(all(test,windows))]
mod tests{
 use super::*;use std::{fs,path::{Path,PathBuf}};
 fn setup()->(tempfile::TempDir,PathBuf,PathBuf){
    let t=tempfile::tempdir().unwrap();let root=t.path().join("scan");let db=t.path().join("catalog");
    fs::create_dir(&root).unwrap();fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();(t,root,db)
 }
 fn save(c:&QualificationCatalog,root:&Path){
    let id=pandian_scanner::observe_item_identity(root).unwrap();
    let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
    let out=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();
    assert!(out.status.success());let instance=String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();c.save(&report).unwrap();
 }
 fn rev(c:&QualificationCatalog)->i64{c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap()}
 fn row(c:&QualificationCatalog,id:&str)->Value{open_location::unique(&c.list_normal_roles().unwrap()["items"],"provisional_id",id).unwrap().clone()}
 fn undo(c:&QualificationCatalog)->Value{let p=c.preview_recent_undo().unwrap();assert_eq!(p["available"],true,"{p}");c.undo_recent_action(p["candidate_id"].as_str().unwrap(),p["target_revision"].as_i64().unwrap(),p["expected_revision"].as_i64().unwrap()).unwrap()}
 fn add(c:&QualificationCatalog,p:&Path,file:bool,category:&str)->Value{
    let path=p.to_str().unwrap();let pre=c.preview_manual_item(path,file).unwrap();assert_eq!(pre["status"],"ready");
    c.add_manual_item(path,file,pre["selection_token"].as_str().unwrap(),"Manual",category,pre["expected_revision"].as_i64().unwrap()).unwrap()
 }
 fn count(c:&rusqlite::Connection,table:&str)->i64{c.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0)).unwrap()}
 #[test]
 fn automatic_category_visibility_undo_and_conflicts(){
    let (_t,root,db)=setup();
    for name in ["a/Same","b/Same"]{fs::create_dir_all(root.join(name)).unwrap();fs::write(root.join(name).join("package.json"),b"name only observation").unwrap()}
    let c=QualificationCatalog::open(&db).unwrap();save(&c,&root);
    let view=c.list_normal_roles().unwrap();
    let a=open_location::unique(&view["items"],"relative_group_path","a/Same").unwrap()["provisional_id"].as_str().unwrap().to_owned();
    let b=open_location::unique(&view["items"],"relative_group_path","b/Same").unwrap()["provisional_id"].as_str().unwrap().to_owned();
    assert_eq!(row(&c,&a)["category"],"unclassified");assert_eq!(c.preview_recent_undo().unwrap()["available"],false);
    c.change_candidate_category(&a,"model",rev(&c)).unwrap();
    let first=c.preview_recent_undo().unwrap();let oldrev=first["expected_revision"].as_i64().unwrap();
    assert_eq!(first["before"],Value::Null);assert_eq!(first["after"],"model");
    c.change_candidate_category(&a,"project",rev(&c)).unwrap();
    let second=c.preview_recent_undo().unwrap();assert_eq!(second["before"],"model");
    let snapshot=fs::read(db.join("catalog.sqlite3")).unwrap();
    assert_eq!(c.undo_recent_action(&a,first["target_revision"].as_i64().unwrap(),oldrev).unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(c.undo_recent_action(&b,second["target_revision"].as_i64().unwrap(),rev(&c)).unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(c.undo_recent_action(&a,first["target_revision"].as_i64().unwrap(),rev(&c)).unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(fs::read(db.join("catalog.sqlite3")).unwrap(),snapshot);
    undo(&c);assert_eq!(row(&c,&a)["manual_category"],"model");undo(&c);
    assert!(row(&c,&a).get("manual_category").is_none());assert_eq!(row(&c,&a)["category"],"unclassified");
    c.set_candidate_ignored(&a,true,rev(&c)).unwrap();c.set_candidate_ignored(&a,false,rev(&c)).unwrap();
    undo(&c);assert_eq!(row(&c,&a)["manual_ignored"],true);undo(&c);assert!(row(&c,&a).get("manual_ignored").is_none());
    assert_eq!(row(&c,&b)["category"],"unclassified");assert!(row(&c,&b).get("manual_category").is_none());
    let before=rev(&c);assert_eq!(c.preview_recent_undo().unwrap()["available"],false);assert_eq!(rev(&c),before);
    save(&c,&root);drop(c);let c=QualificationCatalog::open(&db).unwrap();assert!(row(&c,&a).get("manual_category").is_none());
    assert!(row(&c,&a).get("manual_ignored").is_none());assert!(c.preview_recent_undo().unwrap()["last_undo"].is_object());
    let sql=current_catalog(&db,false).unwrap();assert_eq!(count(&sql,"provisional_category_decisions"),2);assert_eq!(count(&sql,"provisional_visibility_decisions"),2);assert_eq!(count(&sql,"provisional_undo_events"),4);
    assert!(root.join("a/Same/package.json").exists());
 }
 #[test]
 fn manual_item_undo_preserves_history_and_releases_later_automatic_evidence(){
    let (_t,root,db)=setup();let c=QualificationCatalog::open(&db).unwrap();
    let file=root.join("missed.txt");fs::write(&file,b"not a probe").unwrap();
    let item=add(&c,&file,true,"resource");let id=item["candidate_id"].as_str().unwrap();
    c.change_candidate_category(id,"model",rev(&c)).unwrap();c.set_candidate_ignored(id,true,rev(&c)).unwrap();c.set_candidate_ignored(id,false,rev(&c)).unwrap();
    undo(&c);assert_eq!(row(&c,id)["manual_ignored"],true);undo(&c);assert_ne!(row(&c,id)["manual_ignored"],true);
    undo(&c);assert_eq!(row(&c,id)["manual_category"],"resource");undo(&c);
    assert!(c.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().all(|r|r["provisional_id"]!=id));assert!(file.exists());
    let before=rev(&c);assert_eq!(c.preview_manual_item(file.to_str().unwrap(),true).unwrap()["status"],"withdrawn");assert_eq!(rev(&c),before);
    let vault=root.join("Vault");fs::create_dir(&vault).unwrap();let added=add(&c,&vault,false,"resource");let manual_id=added["candidate_id"].as_str().unwrap();
    fs::create_dir(vault.join(".obsidian")).unwrap();fs::write(vault.join(".obsidian/app.json"),b"{}").unwrap();fs::write(vault.join("note.md"),b"controlled").unwrap();
    save(&c,&root);let active=row(&c,manual_id);let auto=active["manual_automatic_matches"][0].clone();let auto_id=auto["provisional_id"].as_str().unwrap();
    assert_eq!(auto["category"],"resource");let sql=current_catalog(&db,false).unwrap();let old_reports=count(&sql,"provisional_shallow_reports");drop(sql);
    undo(&c);assert_eq!(row(&c,auto_id)["category"],"resource");assert!(c.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().all(|r|r["provisional_id"]!=manual_id));
    assert_eq!(c.preview_manual_item(vault.to_str().unwrap(),false).unwrap()["existing_id"],auto_id);assert!(vault.join("note.md").exists());
    drop(c);let c=QualificationCatalog::open(&db).unwrap();assert_eq!(row(&c,auto_id)["category"],"resource");
    let sql=current_catalog(&db,false).unwrap();assert_eq!(count(&sql,"provisional_manual_items"),2);assert_eq!(count(&sql,"provisional_manual_item_decisions"),3);assert_eq!(count(&sql,"provisional_undo_events"),5);assert_eq!(count(&sql,"provisional_shallow_reports"),old_reports);
 }
 #[test]
 fn undo_refuses_live_same_path_replacement_and_prior_action_after_other_edit(){
    let (t,root,db)=setup();let c=QualificationCatalog::open(&db).unwrap();let one=root.join("one.txt");let two=root.join("two.txt");
    fs::write(&one,b"one").unwrap();fs::write(&two,b"two").unwrap();
    let a=add(&c,&one,true,"resource");let id=a["candidate_id"].as_str().unwrap();let preview=c.preview_recent_undo().unwrap();
    let b=add(&c,&two,true,"resource");let other=b["candidate_id"].as_str().unwrap();
    assert_eq!(c.undo_recent_action(id,preview["target_revision"].as_i64().unwrap(),rev(&c)).unwrap_err().code,"ERR_STALE_REVISION");
    undo(&c);assert!(row(&c,id)["manual_category"]=="resource");assert!(c.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().all(|r|r["provisional_id"]!=other));
    fs::rename(&one,t.path().join("old.txt")).unwrap();fs::write(&one,b"replacement").unwrap();
    let preview=c.preview_recent_undo().unwrap();let before=fs::read(db.join("catalog.sqlite3")).unwrap();
    assert_eq!(c.undo_recent_action(id,preview["target_revision"].as_i64().unwrap(),preview["expected_revision"].as_i64().unwrap()).unwrap_err().code,"ERR_LOCATION_UNAVAILABLE");
    assert_eq!(fs::read(db.join("catalog.sqlite3")).unwrap(),before);assert_eq!(fs::read(&one).unwrap(),b"replacement");assert_eq!(fs::read(t.path().join("old.txt")).unwrap(),b"one");
 }
}

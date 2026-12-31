//! Ordinary library visibility only. Bind decisions to saved object identity,
//! not a live disk path: an offline saved row may be hidden/restored, and a
//! replacement observed at the same path cannot inherit the old decision.
use super::{current_catalog,digest,list_snapshot,manual_category,manual_items,manual_visibility,manual_undo::Action,open_location,report_snapshot,QualificationCatalog};
use crate::{err,migration,R};
use rusqlite::{params,OptionalExtension,Transaction,TransactionBehavior};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

pub(super) const FORM:&str="ordinary_batch_visibility_v1";
const MAX_IDS:usize=500;
fn invalid()->crate::CoreError{err("ERR_VALIDATION","请明确勾选 1–500 个不同的项目库条目。")}
fn stale()->crate::CoreError{err("ERR_STALE_REVISION","项目库或选择已变化，请重新预览。旧批次不会覆盖后来的编辑。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","批量显示记录无法核对，未修改原记录。")}
fn unavailable()->crate::CoreError{err("ERR_LOCATION_UNAVAILABLE","保存的对象身份不足，暂不能修改显示决定。")}
fn ids_checked(ids:&[String],expected:i64)->R<Vec<String>>{
    if ids.is_empty()||ids.len()>MAX_IDS||expected<1||ids.iter().any(|x|!open_location::stable_id(x)){return Err(invalid())}
    let ids_set:BTreeSet<_>=ids.iter().cloned().collect();
    if ids_set.len()!=ids.len(){return Err(invalid())}
    Ok(ids_set.into_iter().collect())
}
fn revision(t:&Transaction<'_>)->R<i64>{Ok(t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn bind(t:&Transaction<'_>,listing:&Value,row:&Value,id:&str,cache:&mut BTreeMap<String,Value>)->R<(String,String,Option<bool>)>{
    if row["source_family"]=="manual_items"{
        if manual_items::manual_key(row).is_none(){return Err(unavailable())}
        return Ok(("manual_visibility".into(),id.into(),row["manual_ignored"].as_bool()))
    }
    let report=row["last_report_digest"].as_str().ok_or_else(unavailable)?;
    if !cache.contains_key(report){cache.insert(report.into(),report_snapshot(t,report)?);}
    let summaries=listing["reports"].as_array().ok_or_else(corrupt)?;
    let key=manual_category::current(row,summaries,cache.get(report).ok_or_else(corrupt)?).ok_or_else(unavailable)?;
    let prev=manual_visibility::latest(t,id,&key)?;
    if row["manual_ignored"].as_bool()!=prev{return Err(corrupt())}
    Ok(("visibility".into(),key,prev))
}
fn label(row:&Value,id:&str)->String{
    row["manual_name"].as_str().or_else(||row["relative_group_path"].as_str()).or_else(||row["relative_file_path"].as_str()).unwrap_or(id).to_owned()
}
fn plan(t:&Transaction<'_>,listing:&Value,ids:&[String],ignored:bool,expected:i64)->R<Value>{
    if revision(t)?!=expected{return Err(stale())}
    let mut cache=BTreeMap::new();let mut eligible=vec![];let mut skipped=vec![];let mut failed=vec![];
    for id in ids{
        let row=open_location::unique(&listing["items"],"provisional_id",id).map_err(|_|invalid())?;
        let name=label(row,id);
        match bind(t,listing,row,id,&mut cache){
            Ok((kind,key,prev))=>{
                if prev.unwrap_or(false)==ignored {skipped.push(json!({"id":id,"name":name}));}
                else {eligible.push(json!({"id":id,"name":name,"kind":kind,"key":key,"before":prev,"report":row["last_report_digest"]}));}
            },
            Err(e) if e.code=="ERR_LOCATION_UNAVAILABLE"=>failed.push(json!({"id":id,"name":name,"error_code":e.code,"message":e.message})),
            Err(e)=>return Err(e)
        }
    }
    Ok(json!({"candidate_ids":ids,"ignored":ignored,"expected_revision":expected,"eligible":eligible,"skipped":skipped,"failed":failed}))
}
fn digest_plan(data:&std::path::Path,p:&Value)->R<String>{
    let key=pandian_scanner::observe_regular_identity(&data.join("catalog.sqlite3")).ok_or_else(stale)?;
    Ok(digest(json!([FORM,key,p]).to_string().as_bytes()))
}
fn action(t:&Transaction<'_>,rev:i64,kind:&str)->R<Action>{
    let sql=match kind{
        "visibility"=>"SELECT candidate_id,object_key,CAST(previous_ignored AS TEXT),CAST(ignored AS TEXT) FROM provisional_visibility_decisions WHERE revision=?1",
        "manual_visibility"=>"SELECT manual_id,manual_id,previous_value,value FROM provisional_manual_item_decisions WHERE revision=?1 AND action='visibility'",
        _=>return Err(corrupt())
    };
    Ok(t.query_row(sql,[rev],|r|Ok(Action{revision:rev,kind:kind.into(),id:r.get(0)?,key:r.get(1)?,before:r.get(2)?,after:r.get(3)?}))?)
}
fn record(a:&Action)->Value{json!({"revision":a.revision,"kind":a.kind,"id":a.id,"key":a.key,"before":a.before,"after":a.after})}
fn rendered_matches(t:&Transaction<'_>,listing:&Value,a:&Action,expected:Option<bool>,cache:&mut BTreeMap<String,Value>)->R<()>{
    let row=open_location::unique(&listing["items"],"provisional_id",&a.id)?;
    let (kind,key,current)=bind(t,listing,row,&a.id,cache)?;
    if kind!=a.kind||key!=a.key{return Err(stale())}
    // Manual history records effective "0" even when first decision; the
    // unmodified projection of no visibility decision may be absent.
    if (kind=="manual_visibility"&&current.unwrap_or(false)!=expected.unwrap_or(false))||
       (kind=="visibility"&&current!=expected){return Err(corrupt())}
    Ok(())
}
pub(super) fn contains_active_event(t:&Transaction<'_>,rev:i64)->R<bool>{
    Ok(t.query_row("SELECT EXISTS(SELECT 1 FROM review_batches WHERE is_undone=0 AND json_extract(undo_payload_json,'$.operation')=?1 AND before_global_revision<?2 AND after_global_revision>=?2)",params![FORM,rev],|r|r.get(0))?)
}

impl QualificationCatalog{
    pub fn preview_batch_visibility(&self,ids:&[String],ignored:bool,expected:i64)->R<Value>{
        let ids=ids_checked(ids,expected)?;self.ensure_current()?;
        let mut c=current_catalog(&self.data,false)?;let t=c.transaction()?;
        let mut p=plan(&t,&list_snapshot(&t,true)?,&ids,ignored,expected)?;
        p["digest"]=json!(digest_plan(&self.data,&p)?);
        for v in p["eligible"].as_array_mut().ok_or_else(corrupt)?{
            for k in ["kind","key","before","report"]{v.as_object_mut().ok_or_else(corrupt)?.remove(k);}
        }
        t.commit()?;migration::verify_path(&self.data,&self.guard)?;Ok(p)
    }
    pub fn apply_batch_visibility(&self,ids:&[String],ignored:bool,expected:i64,confirmation:&str)->R<Value>{
        let ids=ids_checked(ids,expected)?;
        if !open_location::stable_id(confirmation){return Err(invalid())}
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,false)?;let t=c.transaction()?;
        let p=plan(&t,&list_snapshot(&t,true)?,&ids,ignored,expected)?;
        if digest_plan(&self.data,&p)?!=confirmation{return Err(stale())}
        let any=!p["eligible"].as_array().ok_or_else(corrupt)?.is_empty();
        t.commit()?;migration::verify_path(&self.data,&self.guard)?;drop(c);
        if !any{return Ok(json!({"ignored":ignored,"batch_id":null,"global_revision":expected,"succeeded":[],"skipped":p["skipped"],"failed":p["failed"],"restore_point_id":null}))}
        let restore=crate::restore_point(&self.data)?;
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        let listing=list_snapshot(&t,true)?;
        let p=plan(&t,&listing,&ids,ignored,expected)?;
        if digest_plan(&self.data,&p)?!=confirmation{return Err(stale())}
        let mut now=expected;let mut succeeded=vec![];let mut changes=vec![];
        for item in p["eligible"].as_array().ok_or_else(corrupt)?{
            let id=item["id"].as_str().ok_or_else(corrupt)?;let kind=item["kind"].as_str().ok_or_else(corrupt)?;
            let key=item["key"].as_str().ok_or_else(corrupt)?;let before=item["before"].as_bool();
            let next=now.checked_add(1).ok_or_else(corrupt)?;
            if kind=="manual_visibility" {
                let result=manual_items::edit(&t,id,"visibility",if ignored{"1"}else{"0"},now)?;
                if result["global_revision"]!=next||result["manual_ignored"]!=ignored{return Err(corrupt())}
            } else if kind=="visibility" {
                let report=item["report"].as_str().ok_or_else(corrupt)?;
                t.execute("INSERT INTO provisional_visibility_decisions (revision,candidate_id,object_key,report_digest,ignored,previous_ignored,decided_at) VALUES(?1,?2,?3,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",params![next,id,key,report,ignored,before])?;
                if t.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,now])?!=1{return Err(stale())}
            }else{return Err(corrupt())}
            let a=action(&t,next,kind)?;
            let expected_before=if kind=="manual_visibility"{Some(if before.unwrap_or(false){"1"}else{"0"})}else{before.map(|b|if b{"1"}else{"0"})};
            if a.id!=id||a.key!=key||a.before.as_deref()!=expected_before||a.after!=if ignored{"1"}else{"0"}{return Err(corrupt())}
            now=next;changes.push(a);succeeded.push(json!({"id":id,"name":item["name"],"revision":next}));
        }
        let updated=list_snapshot(&t,true)?;let mut cache=BTreeMap::new();
        for a in &changes{rendered_matches(&t,&updated,a,Some(ignored),&mut cache)?;}
        let records:Vec<_>=changes.iter().map(record).collect();
        let batch=migration::fresh_id()?;
        t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,expected,now,json!({"operation":FORM,"ignored":ignored,"changes":records,"restore_point_id":restore}).to_string()])?;
        t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'ordinary.batch_visibility',?,1,'completed',?,datetime('now'),datetime('now'))",params![batch,restore,json!({"count":succeeded.len(),"skipped":p["skipped"].as_array().ok_or_else(corrupt)?.len(),"failed":p["failed"].as_array().ok_or_else(corrupt)?.len()}).to_string()])?;
        migration::verify_path(&self.data,&self.guard)?;t.commit()?;
        Ok(json!({"ignored":ignored,"batch_id":batch,"global_revision":now,"succeeded":succeeded,"skipped":p["skipped"],"failed":p["failed"],"restore_point_id":restore}))
    }
    pub fn preview_batch_visibility_undo(&self)->R<Value>{
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,false)?;let t=c.transaction()?;
        let rev=revision(&t)?;
        let item:Option<(String,i64,String)>=t.query_row("SELECT id,after_global_revision,undo_payload_json FROM review_batches WHERE is_undone=0 AND json_extract(undo_payload_json,'$.operation')=? ORDER BY after_global_revision DESC LIMIT 1",[FORM],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let out=match item{
            None=>json!({"available":false,"reason":"没有可撤销的批量忽略或恢复。"}),
            Some((_,after,_)) if after!=rev=>json!({"available":false,"reason":"批次后项目库已有变化，不能覆盖后来的记录。"}),
            Some((id,_,raw))=>{let p:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
                let changes=p["changes"].as_array().ok_or_else(corrupt)?;
                json!({"available":true,"batch_id":id,"expected_revision":rev,"ignored":p["ignored"],"count":changes.len()})}
        };
        t.commit()?;migration::verify_path(&self.data,&self.guard)?;Ok(out)
    }
    pub fn undo_batch_visibility(&self,batch:&str,expected:i64)->R<Value>{
        if batch.len()!=32||!batch.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))||expected<1{return Err(invalid())}
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        if revision(&t)?!=expected{return Err(stale())}
        let (before,raw):(i64,String)=t.query_row("SELECT before_global_revision,undo_payload_json FROM review_batches WHERE id=?1 AND after_global_revision=?2 AND is_undone=0 AND json_extract(undo_payload_json,'$.operation')=?3 AND (SELECT count(*) FROM review_batches WHERE after_global_revision>=?2 AND is_undone=0)=1",params![batch,expected,FORM],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
        let p:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        let changes=p["changes"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_IDS).ok_or_else(corrupt)?;
        let ignored=p["ignored"].as_bool().ok_or_else(corrupt)?;
        if expected.checked_sub(before)!=Some(changes.len() as i64){return Err(corrupt())}
        let listing=list_snapshot(&t,true)?;let mut ids=BTreeSet::new();let mut cache=BTreeMap::new();let mut actions=vec![];
        for (i,v) in changes.iter().enumerate(){
            let rev=before.checked_add(i as i64+1).ok_or_else(corrupt)?;
            let a=action(&t,rev,v["kind"].as_str().ok_or_else(corrupt)?)?;
            if record(&a)!=*v||!ids.insert(a.id.clone())||a.after!=if ignored{"1"}else{"0"}{return Err(corrupt())}
            rendered_matches(&t,&listing,&a,Some(ignored),&mut cache)?;
            actions.push(a);
        }
        let mut next=expected;
        for a in &actions{
            next=next.checked_add(1).ok_or_else(corrupt)?;
            t.execute("INSERT INTO provisional_undo_events VALUES(?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",params![next,a.revision,a.kind,a.id,a.key])?;
        }
        if t.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,expected])?!=1||
           t.execute("UPDATE review_batches SET is_undone=1 WHERE id=? AND is_undone=0",[batch])?!=1{return Err(stale())}
        let updated=list_snapshot(&t,true)?;let mut cache=BTreeMap::new();
        for a in &actions{
            rendered_matches(&t,&updated,a,a.before.as_ref().map(|v|v=="1"),&mut cache)?;
        }
        t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'ordinary.undo_batch_visibility',1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,json!({"batch_id":batch,"count":actions.len()}).to_string()])?;
        migration::verify_path(&self.data,&self.guard)?;t.commit()?;
        Ok(json!({"undone_batch":batch,"restored_count":actions.len(),"global_revision":next}))
    }
}

#[cfg(all(test,any(target_os="linux",windows)))]
mod tests {
 use super::*;use std::{fs,path::Path};
 fn save(c:&QualificationCatalog,root:&Path){
    let id=pandian_scanner::observe_item_identity(root).unwrap();
    #[cfg(target_os="linux")]
    let instance={use std::os::fd::AsRawFd;let f=fs::File::open(root).unwrap();let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",f.as_raw_fd())).unwrap();format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim())};
    #[cfg(windows)]
    let instance={let drive=root.components().next().unwrap().as_os_str().to_string_lossy();let out=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();assert!(out.status.success());String::from_utf8_lossy(&out.stdout).trim().to_owned()};
    let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();c.save(&report).unwrap();
 }
 fn fixture(root:&Path,db:&Path)->QualificationCatalog {
    fs::create_dir(db).unwrap();
    for name in ["a/Same","b/Same","c/Other"]{
       fs::create_dir_all(root.join(name)).unwrap();fs::write(root.join(name).join("package.json"),b"name-only observation").unwrap();
    }
    crate::initialize(db).unwrap();let c=QualificationCatalog::open(db).unwrap();save(&c,root);c
 }
 fn row<'a>(v:&'a Value,id:&str)->&'a Value{open_location::unique(&v["items"],"provisional_id",id).unwrap()}
 fn id(v:&Value,path:&str)->String{open_location::unique(&v["items"],"relative_group_path",path).unwrap()["provisional_id"].as_str().unwrap().to_owned()}
 fn rev(c:&QualificationCatalog)->i64{c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap()}
 fn physical(root:&Path)->Vec<Value>{["a/Same","b/Same","c/Other"].map(|name|{
    let p=root.join(name).join("package.json");json!([pandian_scanner::observe_regular_identity(&p).unwrap(),fs::read(&p).unwrap()])
 }).to_vec()}
 fn apply(c:&QualificationCatalog,ids:&[String],ignored:bool)->Value{
    let r=rev(c);let p=c.preview_batch_visibility(ids,ignored,r).unwrap();
    c.apply_batch_visibility(ids,ignored,r,p["digest"].as_str().unwrap()).unwrap()
 }
 fn counts(db:&Path)->Vec<i64>{
    let c=current_catalog(db,false).unwrap();
    ["provisional_visibility_decisions","provisional_manual_item_decisions","review_batches","restore_points","operation_journal","provisional_undo_events","assets"].iter().map(|t|c.query_row(&format!("SELECT count(*) FROM {t}"),[],|r|r.get(0)).unwrap()).collect()
 }
 // The Linux host cannot invoke the Windows picker. Seed one explicit
 // synthetic recorded manual row, with the same schema/identity digest. It
 // exercises the real mixed transaction, not proof of native file picking.
 fn manual(c:&QualificationCatalog,db:&Path)->String{
    let before=rev(c);
    let volume="synthetic-volume";let instance="12345678-1234-1234-1234-123456789abc";let file="synthetic-file";
    let id=digest(json!(["manual-item-v1",[volume,instance,file,true]]).to_string().as_bytes());
    let mut conn=current_catalog(db,true).unwrap();let t=conn.transaction().unwrap();
    t.execute("INSERT INTO provisional_manual_items VALUES(?1,?2,?3,?4,?5,'synthetic-root',?6,1,'ManualOnly','unclassified',?7,datetime('now'))",params![id,volume,instance,file,r"C:\",r"C:\ManualOnly.txt",before+1]).unwrap();
    t.execute("UPDATE catalog_meta SET global_revision=?",[before+1]).unwrap();t.commit().unwrap();id
 }
 #[test]
 fn ordinary_batch_visibility_mixed_confirm_reopen_undo_and_noop(){
    let temp=tempfile::tempdir().unwrap();let tree=temp.path().join("tree");let db=temp.path().join("db");
    let c=fixture(&tree,&db);let start=c.list_normal_roles().unwrap();let a=id(&start,"a/Same");let b=id(&start,"b/Same");let other=id(&start,"c/Other");
    c.change_candidate_category(&a,"resource",rev(&c)).unwrap();
    let manual=manual(&c,&db);
    let physical_before=physical(&tree);let base=rev(&c);let counts_before=counts(&db);
    let ids=vec![manual.clone(),a.clone()];
    for bad in [vec![],vec![a.clone(),a.clone()],vec!["bad".into()],vec!["0".repeat(64)],(0..501).map(|i|format!("{i:064x}")).collect()]{
        assert!(c.preview_batch_visibility(&bad,true,base).is_err());assert_eq!(rev(&c),base);assert_eq!(counts(&db),counts_before);
    }
    let p=c.preview_batch_visibility(&ids,true,base).unwrap();assert_eq!(p["eligible"].as_array().unwrap().len(),2);
    // Cancel is discarding the preview; no mutation before confirmation.
    assert_eq!(rev(&c),base);assert_eq!(counts(&db),counts_before);
    assert_eq!(c.apply_batch_visibility(&ids,false,base,p["digest"].as_str().unwrap()).unwrap_err().code,"ERR_STALE_REVISION");assert_eq!(counts(&db),counts_before);
    let r=c.apply_batch_visibility(&ids,true,base,p["digest"].as_str().unwrap()).unwrap();
    assert_eq!(r["global_revision"],base+2);assert_eq!(r["succeeded"].as_array().unwrap().len(),2);
    assert_eq!(r["batch_id"].as_str().unwrap().len(),32);assert!(r["restore_point_id"].as_str().is_some());
    assert_eq!(c.apply_batch_visibility(&ids,true,base,p["digest"].as_str().unwrap()).unwrap_err().code,"ERR_STALE_REVISION");
    let after_counts=counts(&db);let same=apply(&c,&ids,true);
    assert!(same["batch_id"].is_null()&&same["restore_point_id"].is_null());assert_eq!(same["global_revision"],base+2);assert_eq!(same["skipped"].as_array().unwrap().len(),2);assert_eq!(counts(&db),after_counts);
    drop(c);let c=QualificationCatalog::open(&db).unwrap();let saved=c.list_normal_roles().unwrap();
    assert_eq!(row(&saved,&a)["manual_ignored"],true);assert_eq!(row(&saved,&a)["manual_category"],"resource");
    assert_eq!(row(&saved,&manual)["manual_ignored"],true);assert!(row(&saved,&b)["manual_ignored"].is_null());assert!(row(&saved,&other)["manual_ignored"].is_null());
    assert_eq!(c.preview_recent_undo().unwrap()["available"],false);
    let batch=r["batch_id"].as_str().unwrap();
    let e=crate::review::undo(&db,&json!({"batch_id":batch,"expected_revision":base+2,"confirm":true})).unwrap_err();assert_eq!(e.code,"ERR_DB_INCOMPATIBLE");
    let u=c.preview_batch_visibility_undo().unwrap();assert_eq!(u["count"],2);assert_eq!(u["batch_id"],batch);
    let result=c.undo_batch_visibility(batch,base+2).unwrap();assert_eq!(result["restored_count"],2);assert_eq!(result["global_revision"],base+4);
    assert!(c.undo_batch_visibility(batch,base+4).is_err());
    drop(c);let c=QualificationCatalog::open(&db).unwrap();let next=c.list_normal_roles().unwrap();
    assert_ne!(row(&next,&a)["manual_ignored"],true);assert_ne!(row(&next,&manual)["manual_ignored"],true);assert_eq!(row(&next,&a)["manual_category"],"resource");
    // Same-value mixed: change only manual row, then restore it together with a no-op.
    c.set_candidate_ignored(&a,true,rev(&c)).unwrap();let m=apply(&c,&ids,true);
    assert_eq!(m["succeeded"].as_array().unwrap().len(),1);assert_eq!(m["succeeded"][0]["id"],manual);assert_eq!(m["skipped"][0]["id"],a);
    let restored=apply(&c,&ids,false);assert_eq!(restored["succeeded"].as_array().unwrap().len(),2);
    // New ordinary category edit fences the older batch.
    c.change_candidate_category(&other,"project",rev(&c)).unwrap();
    assert_eq!(c.undo_batch_visibility(restored["batch_id"].as_str().unwrap(),rev(&c)).unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(c.preview_batch_visibility_undo().unwrap()["available"],false);
    assert_eq!(physical(&tree),physical_before);assert_eq!(counts(&db)[6],0);
 }
 #[test]
 fn ordinary_batch_visibility_is_ledger_only_and_replacement_not_inherited(){
    let temp=tempfile::tempdir().unwrap();let tree=temp.path().join("tree");let db=temp.path().join("db");
    let c=fixture(&tree,&db);let start=c.list_normal_roles().unwrap();let a=id(&start,"a/Same");let b=id(&start,"b/Same");
    let ids=vec![a.clone(),b.clone()];
    let p=c.preview_batch_visibility(&ids,true,rev(&c)).unwrap();
    // Remove the path during preview interval. Metadata-only visibility is
    // bound to the saved observation, not the availability of that drive.
    fs::rename(tree.join("a/Same"),temp.path().join("retired")).unwrap();
    let applied=c.apply_batch_visibility(&ids,true,rev(&c),p["digest"].as_str().unwrap()).unwrap();
    assert_eq!(applied["succeeded"].as_array().unwrap().len(),2);
    let undo=c.undo_batch_visibility(applied["batch_id"].as_str().unwrap(),rev(&c)).unwrap();assert_eq!(undo["restored_count"],2);
    fs::rename(temp.path().join("retired"),tree.join("a/Same")).unwrap();
    apply(&c,&ids,true);save(&c,&tree);let unchanged=c.list_normal_roles().unwrap();
    assert_eq!(row(&unchanged,&a)["manual_ignored"],true);assert_eq!(row(&unchanged,&b)["manual_ignored"],true);
    fs::rename(tree.join("a/Same"),temp.path().join("old-physical")).unwrap();fs::create_dir(tree.join("a/Same")).unwrap();fs::write(tree.join("a/Same/package.json"),b"replacement").unwrap();
    save(&c,&tree);let replaced=c.list_normal_roles().unwrap();
    assert!(row(&replaced,&a)["manual_ignored"].is_null());assert_eq!(row(&replaced,&b)["manual_ignored"],true);
    assert_eq!(fs::read(tree.join("a/Same/package.json")).unwrap(),b"replacement");
 }
 #[test]
 #[ignore="explicit disposable browser fixture; synthetic manual row, not native picker"]
 fn ordinary_batch_visibility_renderer_fixture(){
    let dir=std::path::PathBuf::from(std::env::var_os("PANDIAN_C3_VISIBILITY_FIXTURE").expect("new fixture directory"));
    assert!(dir.is_absolute()&&!dir.exists());fs::create_dir(&dir).unwrap();let db=dir.join("ledger");let tree=dir.join("tree");
    let c=fixture(&tree,&db);let m=manual(&c,&db);
    fs::write(dir.join("initial-list.json"),serde_json::to_vec_pretty(&c.list_normal_roles().unwrap()).unwrap()).unwrap();
    fs::write(dir.join("manual-id.txt"),m).unwrap();
 }
}

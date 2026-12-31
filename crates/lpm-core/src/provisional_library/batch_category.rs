//! One ordinary-library batch: explicit unclassified IDs, one category, one
//! atomic transaction and one durable undo receipt. No discovery rows, formal
//! assets, recognition rules, or disk files are rewritten.
use super::{current_catalog,digest,list_snapshot,manual_category,manual_items,manual_undo::Action,open_location,report_snapshot,QualificationCatalog};
#[cfg(windows)]
use super::manual_undo;
use crate::{err,migration,R};
use rusqlite::{params,OptionalExtension,Transaction,TransactionBehavior};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

pub(super) const FORM:&str="ordinary_batch_category_v1";
const MAX_IDS:usize=500;
fn bad()->crate::CoreError{err("ERR_VALIDATION","请明确选择 1–500 个不同的未分类条目及一个目标类别。")}
fn stale()->crate::CoreError{err("ERR_STALE_REVISION","项目库或选择已变化，请重新预览。旧批次不会覆盖后来的编辑。")}
fn unavailable()->crate::CoreError{err("ERR_LOCATION_UNAVAILABLE","未能核对本机对象的身份或当前位置。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","批量记录无法核对，未修改原记录。")}
fn checked_ids(ids:&[String],category:&str)->R<Vec<String>>{
    if ids.is_empty()||ids.len()>MAX_IDS||category=="unclassified"||!QualificationCatalog::valid_manual_category(category)||
       ids.iter().any(|id|!open_location::stable_id(id)){return Err(bad())}
    let unique:BTreeSet<_>=ids.iter().cloned().collect();
    if unique.len()!=ids.len(){return Err(bad())}
    Ok(unique.into_iter().collect())
}
fn revision(t:&Transaction<'_>)->R<i64>{Ok(t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn name(row:&Value,id:&str)->String{
    row["manual_name"].as_str().or_else(||row["relative_group_path"].as_str()).or_else(||row["relative_file_path"].as_str()).filter(|s|!s.is_empty()).unwrap_or(id).to_owned()
}
fn failure(id:&str,label:&str,e:crate::CoreError)->Value{json!({"id":id,"name":label,"error_code":e.code,"message":e.message})}
fn is_unclassified(row:&Value)->bool{
    let effective=row["manual_category"].as_str().or_else(||row["normal_effective_collection_category"].as_str()).or_else(||row["category"].as_str());
    effective==Some("unclassified")&&row["manual_ignored"]!=true&&row["exclusive_component"]["state"]!="active"
      &&!row["independent_pins"].as_array().is_some_and(|a|a.iter().any(|r|r["state"]=="active"))
      &&!row["project_deliveries"].as_array().is_some_and(|a|a.iter().any(|r|r["state"]=="active"))
      &&!row["software_merges"].as_array().is_some_and(|a|a.iter().any(|r|r["state"]=="active"))
}
fn identity_for(t:&Transaction<'_>,row:&Value,listing:&Value,id:&str,cache:&mut BTreeMap<String,Value>)->R<(String,Value,String)>{
    if row["source_family"]=="manual_items"{
        return Ok((id.to_owned(),manual_items::manual_key(row).ok_or_else(unavailable)?,"manual_category".into()))
    }
    let report_id=row["last_report_digest"].as_str().ok_or_else(unavailable)?;
    if !cache.contains_key(report_id){cache.insert(report_id.to_owned(),report_snapshot(t,report_id)?);}
    let report=cache.get(report_id).ok_or_else(corrupt)?;
    let summaries=listing["reports"].as_array().ok_or_else(corrupt)?;
    Ok((manual_category::current(row,summaries,report).ok_or_else(unavailable)?,
        manual_category::physical_key(row,report).ok_or_else(unavailable)?,"category".into()))
}
fn plan(t:&Transaction<'_>,listing:&Value,ids:&[String],category:&str,expected:i64)->R<Value>{
    if revision(t)?!=expected{return Err(stale())}
    let mut eligible=vec![];let mut failed=vec![];let mut cache=BTreeMap::new();
    for id in ids{
        let row=match open_location::unique(&listing["items"],"provisional_id",id){Ok(r)=>r,Err(e)=>{failed.push(failure(id,id,e));continue}};
        let label=name(row,id);
        if !is_unclassified(row){failed.push(failure(id,&label,err("ERR_VALIDATION","该条目已不在未分类可编辑范围内。")));continue}
        if row["manual_category_available"]!=true{
            failed.push(failure(id,&label,unavailable()));continue
        }
        match identity_for(t,row,listing,id,&mut cache){
            Ok((key,physical,kind))=>eligible.push(json!({"id":id,"name":label,"key":key,"physical":physical,"kind":kind,"before":row["manual_category"]})),
            Err(e) if e.code=="ERR_LOCATION_UNAVAILABLE"=>failed.push(failure(id,&label,e)),
            Err(e)=>return Err(e)
        }
    }
    Ok(json!({"candidate_ids":ids,"category":category,"expected_revision":expected,"eligible":eligible,"failed":failed}))
}
fn matched<'a>(t:&Transaction<'_>,listing:&'a Value,a:&Action,cache:&mut BTreeMap<String,Value>)->R<(&'a Value,Value)>{
    let row=open_location::unique(&listing["items"],"provisional_id",&a.id)?;
    let (key,physical,kind)=identity_for(t,row,listing,&a.id,cache)?;
    if key!=a.key||kind!=a.kind||row["manual_category"].as_str()!=Some(a.after.as_str()){return Err(stale())}
    Ok((row,physical))
}
fn digest_plan(data:&std::path::Path,plan:&Value)->R<String>{
    let key=pandian_scanner::observe_regular_identity(&data.join("catalog.sqlite3")).ok_or_else(stale)?;
    Ok(digest(json!([FORM,key,plan]).to_string().as_bytes()))
}
/// Exclude a grouped decision from the legacy single-object undo path.
pub(super) fn contains_active_event(t:&Transaction<'_>,rev:i64)->R<bool>{
    Ok(t.query_row("SELECT EXISTS(SELECT 1 FROM review_batches WHERE is_undone=0 AND json_extract(undo_payload_json,'$.operation')=?1 AND before_global_revision<?2 AND after_global_revision>=?2)",params![FORM,rev],|r|r.get(0))?)
}
fn random_id()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","无法生成批次标识。"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn valid_batch_id(id:&str)->bool{id.len()==32&&id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn event(t:&Transaction<'_>,rev:i64,kind:&str)->R<Action>{
    let sql=match kind{
      "category"=>"SELECT candidate_id,object_key,previous_manual_category,category FROM provisional_category_decisions WHERE revision=?1",
      "manual_category"=>"SELECT manual_id,manual_id,previous_value,value FROM provisional_manual_item_decisions WHERE revision=?1 AND action='category'",
      _=>return Err(corrupt())
    };
    Ok(t.query_row(sql,[rev],|r|Ok(Action{revision:rev,kind:kind.into(),id:r.get(0)?,key:r.get(1)?,before:r.get(2)?,after:r.get(3)?}))?)
}
fn record(a:&Action)->Value{json!({"revision":a.revision,"kind":a.kind,"id":a.id,"key":a.key,"before":a.before,"after":a.after})}

#[cfg(windows)]
type Live=pandian_m1_scopes::RootLease;
#[cfg(not(windows))]
type Live=();
#[cfg(windows)]
fn verify_live(a:&Action,row:&Value,physical:&Value,listing:&Value)->R<Live>{
    let location=manual_undo::bound_location(a,row,physical,listing)?;
    manual_undo::verify_live(&location)
}
#[cfg(target_os="linux")]
fn verify_live(_a:&Action,row:&Value,physical:&Value,listing:&Value)->R<Live>{
    // Linux is the development fixture host. The product Windows path above
    // holds exact root/object leases; here independently reobserve identities.
    if row["source_family"]=="manual_items"{return Err(unavailable())}
    let report=listing["reports"].as_array().ok_or_else(corrupt)?.iter().find(|r|r["report_digest"]==row["last_report_digest"]).ok_or_else(unavailable)?;
    let root=std::path::PathBuf::from(report["root_path"].as_str().ok_or_else(unavailable)?);
    let relative=row["relative_group_path"].as_str().or_else(||row["relative_file_path"].as_str()).ok_or_else(unavailable)?;
    if !super::resource_collections::relative(relative){return Err(unavailable())}
    let path=if relative=="."{root.clone()}else{root.join(relative.replace('\\',"/"))};
    let own=pandian_scanner::observe_item_identity(&root).ok_or_else(unavailable)?;
    let observed=pandian_scanner::observe_item_identity(&path).ok_or_else(unavailable)?;
    if own["volume_id"]!=physical[0]||own["file_id"]!=physical[1]||observed["volume_id"]!=physical[0]||observed["file_id"]!=physical[3]{return Err(unavailable())}
    Ok(())
}
#[cfg(not(any(windows,target_os="linux")))]
fn verify_live(_a:&Action,_r:&Value,_p:&Value,_l:&Value)->R<Live>{Err(unavailable())}

impl QualificationCatalog{
    pub fn preview_batch_category(&self,ids:&[String],category:&str,expected:i64)->R<Value>{
        let ids=checked_ids(ids,category)?;self.ensure_current()?;
        let mut c=current_catalog(&self.data,false)?;let t=c.transaction()?;
        let mut p=plan(&t,&list_snapshot(&t,true)?,&ids,category,expected)?;
        p["digest"]=json!(digest_plan(&self.data,&p)?);
        // Identity keys are internal. The UI receives only the proposed IDs and names.
        for row in p["eligible"].as_array_mut().ok_or_else(corrupt)?{for key in ["key","physical","kind"]{row.as_object_mut().ok_or_else(corrupt)?.remove(key);}}
        t.commit()?;migration::verify_path(&self.data,&self.guard)?;Ok(p)
    }
    pub fn apply_batch_category(&self,ids:&[String],category:&str,expected:i64,confirmation:&str)->R<Value>{
        let ids=checked_ids(ids,category)?;
        if !open_location::stable_id(confirmation){return Err(bad())}
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,false)?;
        let t=c.transaction()?;
        let p=plan(&t,&list_snapshot(&t,true)?,&ids,category,expected)?;
        if digest_plan(&self.data,&p)?!=confirmation{return Err(stale())}
        let any=!p["eligible"].as_array().ok_or_else(corrupt)?.is_empty();
        t.commit()?;drop(c);
        if !any{return Ok(json!({"category":category,"batch_id":null,"global_revision":expected,"succeeded":[],"failed":p["failed"],"restore_point_id":null}))}
        // Existing verified, local SQLite-only restore point, before decisions.
        // The revision/digest are checked again after the snapshot.
        let restore=crate::restore_point(&self.data)?;
        self.ensure_current()?;
        let mut c=current_catalog(&self.data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        let listing=list_snapshot(&t,true)?;
        let p=plan(&t,&listing,&ids,category,expected)?;
        if digest_plan(&self.data,&p)?!=confirmation{return Err(stale())}
        let mut failed=p["failed"].as_array().ok_or_else(corrupt)?.clone();
        let mut succeeded=vec![];let mut changes=vec![];let mut live=vec![];
        let mut now=expected;
        for item in p["eligible"].as_array().ok_or_else(corrupt)?{
            let id=item["id"].as_str().ok_or_else(corrupt)?;
            let row=open_location::unique(&listing["items"],"provisional_id",id)?;
            let kind=item["kind"].as_str().ok_or_else(corrupt)?;
            let key=item["key"].as_str().ok_or_else(corrupt)?;
            let label=name(row,id);
            let next=now.checked_add(1).ok_or_else(corrupt)?;
            let a=Action{revision:next,kind:kind.into(),id:id.into(),key:key.into(),before:item["before"].as_str().map(str::to_owned),after:category.into()};
            let lease=match verify_live(&a,row,&item["physical"],&listing){
                Ok(v)=>v,Err(e) if matches!(e.code,"ERR_LOCATION_UNAVAILABLE"|"ERR_STALE_REVISION")=>{failed.push(failure(id,&label,e));continue},Err(e)=>return Err(e)
            };
            let result=if kind=="manual_category"{manual_items::edit(&t,id,"category",category,now)?}else{manual_category::edit_bound_observation_in_tx(&t,id,category,now,key,row["last_report_digest"].as_str().ok_or_else(corrupt)?)?};
            if result["global_revision"]!=next||result["manual_category"]!=category{return Err(corrupt())}
            let event=event(&t,next,kind)?;
            if event.id!=id||event.key!=key||event.after!=category||event.before!=a.before{return Err(corrupt())}
            now=next;
            changes.push(record(&event));succeeded.push(json!({"id":id,"name":label,"revision":now}));
            live.push((event,item["physical"].clone(),lease));
        }
        if succeeded.is_empty(){t.commit()?;return Ok(json!({"category":category,"batch_id":null,"global_revision":expected,"succeeded":[],"failed":failed,"restore_point_id":restore}))}
        let updated=list_snapshot(&t,true)?;let mut cache=BTreeMap::new();
        for (action,physical,lease) in &live{
            matched(&t,&updated,action,&mut cache)?;
            #[cfg(windows)] lease.recheck_volume().map_err(|_|unavailable())?;
            #[cfg(not(windows))] let _=lease;
            let row=open_location::unique(&listing["items"],"provisional_id",&action.id)?;
            let _again=verify_live(action,row,physical,&listing)?;
        }
        let batch=random_id()?;
        t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,expected,now,json!({"operation":FORM,"changes":changes,"category":category,"restore_point_id":restore}).to_string()])?;
        t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'ordinary.batch_category',?,1,'completed',?,datetime('now'),datetime('now'))",params![batch,restore,json!({"count":succeeded.len(),"failed":failed.len()}).to_string()])?;
        migration::verify_path(&self.data,&self.guard)?;t.commit()?;
        Ok(json!({"category":category,"batch_id":batch,"global_revision":now,"succeeded":succeeded,"failed":failed,"restore_point_id":restore}))
    }
    pub fn preview_batch_category_undo(&self)->R<Value>{
        self.ensure_current()?;let mut c=current_catalog(&self.data,false)?;let t=c.transaction()?;
        let rev=revision(&t)?;
        let item:Option<(String,i64,String)>=t.query_row("SELECT id,after_global_revision,undo_payload_json FROM review_batches WHERE is_undone=0 AND json_extract(undo_payload_json,'$.operation')=? ORDER BY after_global_revision DESC LIMIT 1",[FORM],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let result=match item{
            None=>json!({"available":false,"reason":"没有可撤销的批量改类别。"}),
            Some((_,after,_)) if after!=rev=>json!({"available":false,"reason":"批次后项目库已有变化，不能覆盖后来的记录。"}),
            Some((id,_,raw))=>{
                let v:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
                let items=v["changes"].as_array().ok_or_else(corrupt)?;
                json!({"available":true,"batch_id":id,"expected_revision":rev,"category":v["category"],"count":items.len()})
            }
        };
        t.commit()?;migration::verify_path(&self.data,&self.guard)?;Ok(result)
    }
    pub fn undo_batch_category(&self,batch:&str,expected:i64)->R<Value>{
        if !valid_batch_id(batch)||expected<1{return Err(bad())}
        self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        if revision(&t)?!=expected{return Err(stale())}
        let (before,raw):(i64,String)=t.query_row("SELECT before_global_revision,undo_payload_json FROM review_batches WHERE id=?1 AND after_global_revision=?2 AND is_undone=0 AND json_extract(undo_payload_json,'$.operation')=?3 AND (SELECT count(*) FROM review_batches WHERE after_global_revision>=?2 AND is_undone=0)=1",params![batch,expected,FORM],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
        let payload:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        let changes=payload["changes"].as_array().filter(|v|!v.is_empty()&&v.len()<=MAX_IDS).ok_or_else(corrupt)?;
        if expected.checked_sub(before)!=Some(changes.len() as i64){return Err(corrupt())}
        let listing=list_snapshot(&t,true)?;
        let mut actions=vec![];let mut ids=BTreeSet::new();let mut cache=BTreeMap::new();
        for (i,change) in changes.iter().enumerate(){
            let rev=before.checked_add(i as i64+1).ok_or_else(corrupt)?;
            let a=event(&t,rev,change["kind"].as_str().ok_or_else(corrupt)?)?;
            if record(&a)!=*change||!ids.insert(a.id.clone())||a.after!=payload["category"].as_str().ok_or_else(corrupt)?{return Err(corrupt())}
            let (row,physical)=matched(&t,&listing,&a,&mut cache)?;
            let lease=verify_live(&a,row,&physical,&listing)?;
            actions.push((a,physical,lease));
        }
        let mut next=expected;
        for (a,_,_) in &actions{
            next=next.checked_add(1).ok_or_else(corrupt)?;
            t.execute("INSERT INTO provisional_undo_events VALUES(?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",params![next,a.revision,a.kind,a.id,a.key])?;
        }
        if t.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,expected])?!=1{return Err(stale())}
        if t.execute("UPDATE review_batches SET is_undone=1 WHERE id=? AND is_undone=0",[batch])?!=1{return Err(stale())}
        let updated=list_snapshot(&t,true)?;
        for (a,physical,lease) in &actions{
            let changed=open_location::unique(&updated["items"],"provisional_id",&a.id)?;
            if changed["manual_category"].as_str()!=a.before.as_deref(){return Err(corrupt())}
            #[cfg(windows)] lease.recheck_volume().map_err(|_|unavailable())?;
            #[cfg(not(windows))] let _=lease;
            let row=open_location::unique(&listing["items"],"provisional_id",&a.id)?;
            let _again=verify_live(a,row,physical,&listing)?;
        }
        t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'ordinary.undo_batch_category',1,'completed',?,datetime('now'),datetime('now'))",params![random_id()?,json!({"batch_id":batch,"count":actions.len()}).to_string()])?;
        migration::verify_path(&self.data,&self.guard)?;t.commit()?;
        Ok(json!({"undone_batch":batch,"restored_count":actions.len(),"global_revision":next}))
    }
}


#[cfg(all(test,any(target_os="linux",windows)))]
mod tests{
 use super::*;use std::{path::Path,fs};
 fn save(c:&QualificationCatalog,root:&Path){
    let id=pandian_scanner::observe_item_identity(root).unwrap();
    #[cfg(target_os="linux")]
    let instance={use std::os::fd::AsRawFd;let f=fs::File::open(root).unwrap();let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",f.as_raw_fd())).unwrap();format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim())};
    #[cfg(windows)]
    let instance={let drive=root.components().next().unwrap().as_os_str().to_string_lossy();let out=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();assert!(out.status.success());String::from_utf8_lossy(&out.stdout).trim().to_owned()};
    let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();c.save(&report).unwrap();
 }
 fn get<'a>(v:&'a Value,id:&str)->&'a Value{open_location::unique(&v["items"],"provisional_id",id).unwrap()}
 fn rev(c:&QualificationCatalog)->i64{c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap()}
 fn id(v:&Value,path:&str)->String{open_location::unique(&v["items"],"relative_group_path",path).unwrap()["provisional_id"].as_str().unwrap().into()}
 fn count_rows(db:&Path,sql:&str)->i64{rusqlite::Connection::open(db.join("catalog.sqlite3")).unwrap().query_row(sql,[],|r|r.get(0)).unwrap()}
 #[test]
 #[ignore = "explicit synthetic browser fixture setup; no user catalog"]
 fn ordinary_batch_renderer_fixture(){
    let dir=std::path::PathBuf::from(std::env::var_os("PANDIAN_C3_FIXTURE").expect("new fixture directory"));
    assert!(dir.is_absolute()&&!dir.exists());fs::create_dir(&dir).unwrap();
    let db=dir.join("ledger");fs::create_dir(&db).unwrap();let root=dir.join("tree");
    for p in ["a/Alpha","b/Beta","c/Gamma","d/Delta"]{fs::create_dir_all(root.join(p)).unwrap();fs::write(root.join(p).join("package.json"),b"name only observation").unwrap();}
    crate::initialize(&db).unwrap();let c=QualificationCatalog::open(&db).unwrap();save(&c,&root);
    let v=c.list_normal_roles().unwrap();for path in ["a/Alpha","b/Beta","c/Gamma","d/Delta"]{let k=id(&v,path);assert_eq!(get(&v,&k)["manual_category_available"],true)}
    fs::write(dir.join("initial-list.json"),serde_json::to_vec_pretty(&v).unwrap()).unwrap();
 }
 #[test]
 fn ordinary_batch_partial_persistence_undo_and_stale_guard(){
    let temp=tempfile::tempdir().unwrap();let root=temp.path().join("scan");let db=temp.path().join("catalog");
    fs::create_dir(&db).unwrap();
    for p in ["a/Same","b/Same","c/Other","d/Miss"]{fs::create_dir_all(root.join(p)).unwrap();fs::write(root.join(p).join("package.json"),b"name only observation").unwrap();}
    crate::initialize(&db).unwrap();let c=QualificationCatalog::open(&db).unwrap();save(&c,&root);
    let v=c.list_normal_roles().unwrap();let a=id(&v,"a/Same");let b=id(&v,"b/Same");let other=id(&v,"c/Other");let missing=id(&v,"d/Miss");
    c.change_candidate_category(&b,"unclassified",rev(&c)).unwrap();let before=rev(&c);
    let ids=vec![b.clone(),missing.clone(),a.clone()];
    let invalid=vec![a.clone(),a.clone()];assert!(c.preview_batch_category(&invalid,"model",before).is_err());
    assert!(c.preview_batch_category(&ids,"unclassified",before).is_err());
    let p=c.preview_batch_category(&ids,"model",before).unwrap();assert_eq!(p["eligible"].as_array().unwrap().len(),3);
    assert_eq!(rev(&c),before);assert_eq!(count_rows(&db,"SELECT count(*) FROM review_batches"),0);
    assert_eq!(count_rows(&db,"SELECT count(*) FROM restore_points"),0);
    assert!(c.apply_batch_category(&ids,"archive",before,p["digest"].as_str().unwrap()).is_err());
    fs::rename(root.join("d/Miss"),temp.path().join("retired")).unwrap();
    let r=c.apply_batch_category(&ids,"model",before,p["digest"].as_str().unwrap()).unwrap();
    assert_eq!(r["succeeded"].as_array().unwrap().len(),2);assert_eq!(r["failed"][0]["id"],missing);
    assert_eq!(r["global_revision"],before+2);assert!(r["restore_point_id"].as_str().is_some());
    let batch=r["batch_id"].as_str().unwrap().to_owned();
    assert_eq!(count_rows(&db,"SELECT count(*) FROM review_batches"),1);
    let opened=QualificationCatalog::open(&db).unwrap();let v=opened.list_normal_roles().unwrap();
    assert_eq!(get(&v,&a)["manual_category"],"model");assert_eq!(get(&v,&b)["manual_category"],"model");assert!(get(&v,&other)["manual_category"].is_null());
    assert!(opened.preview_recent_undo().unwrap()["available"]==false);
    let u=opened.preview_batch_category_undo().unwrap();assert_eq!(u["count"],2);
    #[cfg(windows)] assert!(opened.undo_recent_action(r["succeeded"][1]["id"].as_str().unwrap(),before+2,before+2).is_err());
    let restored=opened.undo_batch_category(&batch,before+2).unwrap();assert_eq!(restored["restored_count"],2);assert_eq!(restored["global_revision"],before+4);
    let v=QualificationCatalog::open(&db).unwrap().list_normal_roles().unwrap();
    assert!(get(&v,&a)["manual_category"].is_null());assert_eq!(get(&v,&b)["manual_category"],"unclassified");assert!(get(&v,&other)["manual_category"].is_null());
    assert_eq!(count_rows(&db,"SELECT count(*) FROM review_batches WHERE is_undone=1"),1);
    assert_eq!(count_rows(&db,"SELECT count(*) FROM provisional_undo_events"),2);
    for item in ["a/Same","b/Same","c/Other"]{assert_eq!(fs::read(root.join(item).join("package.json")).unwrap(),b"name only observation")}
    let pair=vec![a.clone(),b.clone()];let p=c.preview_batch_category(&pair,"resource",rev(&c)).unwrap();
    let r=c.apply_batch_category(&pair,"resource",rev(&c),p["digest"].as_str().unwrap()).unwrap();let second=r["batch_id"].as_str().unwrap();
    save(&c,&root);let v=c.list_normal_roles().unwrap();assert_eq!(get(&v,&a)["manual_category"],"resource");assert_eq!(get(&v,&b)["manual_category"],"resource");
    c.change_candidate_category(&other,"project",rev(&c)).unwrap();
    assert!(c.undo_batch_category(second,rev(&c)).is_err());assert_eq!(c.preview_batch_category_undo().unwrap()["available"],false);
    let v=c.list_normal_roles().unwrap();assert_eq!(get(&v,&other)["manual_category"],"project");assert_eq!(get(&v,&a)["manual_category"],"resource");
    assert_eq!(count_rows(&db,"SELECT count(*) FROM assets"),0);
 }
}

//! Explicit metadata measurement of confirmed deployment paths only.
//! No arbitrary renderer paths, scans of unrelated roots, program execution,
//! or space reclamation claims. The measured size is a time-stamped receipt.
use super::*;
use std::{collections::BTreeMap,time::Instant};
const MAX_DEPLOYMENTS:usize=24;
const MAX_ENTRIES:usize=100_000;
const MAX_MS:u64=20_000;
const SAFE:u64=9_007_199_254_740_991;
const BASIS:&str="linked_logical_bytes_unique_physical_files_within_active_deployments";
#[derive(Debug,Clone,PartialEq,Eq)]
struct Dep{id:String,path:Option<String>,fid:Option<String>,volume:Option<String>,form:String,rev:i64,last:Option<String>,health:String}
fn revision(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn asset_id(p:&Value)->R<&str>{p["asset_id"].as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(||err("ERR_VALIDATION","请选择正式已登记项目"))}
fn deps(c:&Connection,id:&str)->R<Vec<Dep>>{
 if !c.query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE id=? AND archive_status='active')",[id],|r|r.get::<_,bool>(0))?{return Err(err("ERR_NOT_FOUND","未找到活动项目"))}
 let mut q=c.prepare("SELECT id,canonical_path,root_dir_file_id,volume_id,delivery_form,revision,last_seen_scan_id,health_status FROM deployments WHERE asset_id=? AND is_archived=0 ORDER BY id LIMIT 25")?;
 let rows=q.query_map([id],|r|Ok(Dep{id:r.get(0)?,path:r.get(1)?,fid:r.get(2)?,volume:r.get(3)?,form:r.get(4)?,rev:r.get(5)?,last:r.get(6)?,health:r.get(7)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>MAX_DEPLOYMENTS{return Err(err("ERR_VALIDATION","此项目有超过24个活动部署，单次完整体积核验不可用"))}Ok(rows)
}
fn unknown(reason:&str)->Value{json!({"state":"unknown","reason":reason,"logical_bytes":null,"file_alias_count":null,"members":[],"entries_checked":0})}
fn measure_one(data:&Path,program:&Path,d:&Dep,cap:usize,ms:u64)->Value{
 if matches!(d.health.as_str(),"offline"|"not_deployed"|"partial_missing"|"suspected_remnant"){return unknown("deployment_health_unknown_or_incomplete")}
 let (Some(path),Some(id),Some(vol))=(&d.path,&d.fid,&d.volume)else{return unknown("missing_registered_identity")};
 if !Path::new(path).is_absolute()||path.starts_with("pandian-local-anonymous:"){return unknown("not_local_registered_path")}
 pandian_scanner::size_measure::measure(Path::new(path),data,program,vol,id,d.form=="single_file",cap,ms)
}
pub fn measure(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["asset_id","expected_revision","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认后才核验已登记部署的文件元数据"))}
 let id=asset_id(p)?;
 let expected=p["expected_revision"].as_i64().filter(|v|*v>0).ok_or_else(||err("ERR_VALIDATION","需要实际台账修订号"))?;
 let _metadata=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;crate::metadata_guard::reject_space(&c)?;if migration::version(&c)?<5{return Err(err("ERR_DB_INCOMPATIBLE","体积测量需要前向升级"))}
 let tx=c.unchecked_transaction()?;if revision(&tx)?!=expected{return Err(err("ERR_STALE_REVISION","台账已改变，请刷新"))}
 let rows=deps(&tx,id)?;
 if rows.is_empty(){return Err(err("ERR_VALIDATION","没有可核验的活动部署位置"))}
 if tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{return Err(err("ERR_VALIDATION","请先完成或取消当前扫描"))}
 tx.commit()?;drop(c);
 let exe=std::env::current_exe().map_err(|_|err("ERR_IO_PERMISSION","程序保护目录未知"))?;
 let program=exe.parent().ok_or_else(||err("ERR_IO_PERMISSION","程序保护目录未知"))?;
 let time=Instant::now();let mut checked=0usize;let mut receipts=vec![];
 for d in &rows{
   let remain=MAX_MS.saturating_sub(time.elapsed().as_millis().min(u64::MAX as u128) as u64);
   let cap=MAX_ENTRIES.saturating_sub(checked);
   let receipt=if cap==0||remain==0{unknown("asset_size_budget")}else{measure_one(data,program,d,cap,remain)};
   checked=checked.saturating_add(receipt["entries_checked"].as_u64().unwrap_or(0) as usize);
   receipts.push(receipt);
 }
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if revision(&tx)?!=expected||deps(&tx,id)?!=rows||tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{return Err(err("ERR_STALE_REVISION","测量期间台账或活动任务改变；没有保存测量结果"))}
 for (d,m) in rows.iter().zip(&receipts){
   let complete=m["state"]=="complete";
   let members=m["members"].as_array().ok_or_else(||err("ERR_DB_INCOMPATIBLE","物理测量回执缺失"))?;
   if !complete&&!members.is_empty(){return Err(err("ERR_DB_INCOMPATIBLE","不完整测量不能保存体积明细"))}
   tx.execute("DELETE FROM deployment_size_members WHERE deployment_id=?",[&d.id])?;
   tx.execute("INSERT INTO deployment_size_observations(deployment_id,canonical_path,root_file_id,volume_id,delivery_form,deployment_revision,last_seen_scan_id,observed_at,state,reason_code,logical_bytes,unique_files,file_alias_count,entries_checked)
    VALUES(?,?,?,?,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?,?,?,?,?,?)
    ON CONFLICT(deployment_id) DO UPDATE SET canonical_path=excluded.canonical_path,root_file_id=excluded.root_file_id,volume_id=excluded.volume_id,delivery_form=excluded.delivery_form,deployment_revision=excluded.deployment_revision,last_seen_scan_id=excluded.last_seen_scan_id,observed_at=excluded.observed_at,state=excluded.state,reason_code=excluded.reason_code,logical_bytes=excluded.logical_bytes,unique_files=excluded.unique_files,file_alias_count=excluded.file_alias_count,entries_checked=excluded.entries_checked",
    params![d.id,d.path,d.fid,d.volume,d.form,d.rev,d.last,m["state"].as_str(),m["reason"].as_str(),m["logical_bytes"].as_i64(),complete.then_some(members.len() as i64),m["file_alias_count"].as_i64(),m["entries_checked"].as_i64()])?;
   for f in members{tx.execute("INSERT INTO deployment_size_members VALUES(?,?,?,?,?,?)",params![d.id,f["volume_id"].as_str(),f["file_index"].as_str(),f["size_bytes"].as_i64(),f["link_count"].as_i64(),f["alias_count"].as_i64()])?;}
 }
 bump(&tx,expected)?;tx.commit()?;
 status(data,&json!({"asset_id":id}))
}
fn bump(c:&Connection,prev:i64)->R<()>{
 if prev==i64::MAX||c.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=datetime('now') WHERE id=1 AND global_revision=?",[prev])?!=1{return Err(err("ERR_STALE_REVISION","台账修订更新失败"))}Ok(())
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["asset_id"])?;let id=asset_id(p)?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let rev=revision(&tx)?;
 if migration::version(&tx)?<5{return Ok(json!({"asset_id":id,"state":"unknown","logical_bytes":null,"upgrade_required":true,"revision":rev,"basis":BASIS}))}
 let rows=deps(&tx,id)?;let mut all=!rows.is_empty();let mut items=vec![];let mut union:BTreeMap<(String,String),u64>=BTreeMap::new();
 let mut aliases=0u64;
 for d in rows{
   let o=tx.query_row("SELECT state,reason_code,logical_bytes,unique_files,file_alias_count,entries_checked,observed_at FROM deployment_size_observations WHERE deployment_id=? AND canonical_path IS ? AND root_file_id IS ? AND volume_id IS ? AND delivery_form=? AND deployment_revision=? AND last_seen_scan_id IS ?",params![d.id,d.path,d.fid,d.volume,d.form,d.rev,d.last],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<u64>>(2)?,r.get::<_,Option<u64>>(3)?,r.get::<_,Option<u64>>(4)?,r.get::<_,u64>(5)?,r.get::<_,String>(6)?))).optional()?;
   let Some(o)=o else{all=false;items.push(json!({"deployment_id":d.id,"state":"unknown","reason":"not_measured_or_deployment_changed","logical_bytes":null}));continue};
   let mut good=o.0=="complete"&&!matches!(d.health.as_str(),"offline"|"not_deployed"|"partial_missing"|"suspected_remnant");
   if good{
     let mut q=tx.prepare("SELECT volume_id,file_index,size_bytes,link_count,alias_count FROM deployment_size_members WHERE deployment_id=? LIMIT 100001")?;
     let members=q.query_map([&d.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,u64>(2)?,r.get::<_,u64>(3)?,r.get::<_,u64>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
     let sum=members.iter().try_fold(0u64,|a,m|a.checked_add(m.2));
     let count=members.iter().try_fold(0u64,|a,m|a.checked_add(m.4));
     good=members.len()<=100_000&&sum==o.2&&count==o.4&&Some(members.len() as u64)==o.3&&members.iter().all(|m|Some(m.0.as_str())==d.volume.as_deref()&&m.3>=m.4&&m.4>0);
     if good{
       for (v,i,b,_,n) in members{
         if union.insert((v,i),b).is_some_and(|old|old!=b){all=false}
         aliases=aliases.saturating_add(n);
       }
     }
   }
   all &= good;
   items.push(json!({"deployment_id":d.id,"state":if good{"complete"}else{"unknown"},"reason":if good{None}else{Some(o.1.as_deref().unwrap_or("receipt_unverified"))},"logical_bytes":if good{o.2}else{None},"entries_checked":o.5,"observed_at":o.6}));
 }
 let total=union.values().try_fold(0u64,|a,b|a.checked_add(*b)).filter(|s|*s<=SAFE);
 let ok=all&&total.is_some();tx.commit()?;
 Ok(json!({"asset_id":id,"revision":rev,"state":if ok{"complete"}else{"unknown"},"logical_bytes":if ok{total}else{None},"unique_physical_files":if ok{Some(union.len())}else{None},"observed_alias_paths":if ok{Some(aliases)}else{None},"basis":BASIS,"coverage_partial":!ok,"reclaimable_bytes":null,"allocated_bytes":null,"items":items}))
}
pub fn views(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&[])?;let c=connection(data,false)?;let tx=c.unchecked_transaction()?;
 let rev=revision(&tx)?;let mut q=tx.prepare("SELECT id,name,filter_json FROM saved_views ORDER BY name,id LIMIT 101")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>100{return Err(err("ERR_VALIDATION","保存视图超出可显示限额"))}drop(q);tx.commit()?;
 let items=rows.into_iter().map(|(id,name,f)|json!({"id":id,"name":name,"filter":serde_json::from_str::<Value>(&f).unwrap_or(Value::Null)})).collect::<Vec<_>>();
 Ok(json!({"revision":rev,"items":items}))
}
pub fn save_view(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["view_id","name","filter","expected_revision","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认后才保存动态集合"))}
 let name=p["name"].as_str().map(str::trim).filter(|s|!s.is_empty()&&s.len()<=160&&!s.chars().any(char::is_control)).ok_or_else(||err("ERR_VALIDATION","动态集合名称无效"))?;
 let filter=pandian_m1_library_query::validate_saved_filter(&p["filter"]).map_err(|_|err("ERR_VALIDATION","动态集合条件无效"))?;
 let expected=p["expected_revision"].as_i64().filter(|r|*r>0).ok_or_else(||err("ERR_VALIDATION","缺少台账修订号"))?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if revision(&t)?!=expected{return Err(err("ERR_STALE_REVISION","保存视图前请刷新台账"))}
 let id=if let Some(v)=p.get("view_id"){
   let id=v.as_str().filter(|s|!s.is_empty()&&s.len()<=128).ok_or_else(||err("ERR_VALIDATION","视图编号无效"))?;
   if t.execute("UPDATE saved_views SET name=?,filter_json=? WHERE id=?",params![name,filter.to_string(),id])?!=1{return Err(err("ERR_NOT_FOUND","视图不存在"))}id.to_owned()
 }else{
   let count:i64=t.query_row("SELECT count(*) FROM saved_views",[],|r|r.get(0))?;if count>=100{return Err(err("ERR_VALIDATION","最多保存100个动态集合"))}
   let id=scan_jobs::fresh_id()?;t.execute("INSERT INTO saved_views(id,name,filter_json,created_at) VALUES(?,?,?,datetime('now'))",params![id,name,filter.to_string()])?;id
 };
 bump(&t,expected)?;t.commit()?;
 Ok(json!({"id":id,"name":name,"filter":filter,"revision":expected+1,"scanned":false}))
}

//! Explicit single registered deployment metadata preview. Tasks only; never
//! persists a size baseline, file classification, or cleanup authorization.
use super::*;
const MARK:&str="pandian_space_analysis_v104";
pub(super) const CAP:usize=100_000;
pub(super) const MS:u64=20_000;
const SAFE:u64=9_007_199_254_740_991;
pub(super) fn revision(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
pub(super) fn dep(c:&Connection,id:&str)->R<Value>{
 if id.is_empty()||id.len()>128||!id.bytes().all(|c|c.is_ascii_alphanumeric()||b"_-".contains(&c)){return Err(err("ERR_VALIDATION","请选择已登记的位置"))}
 let d=c.query_row("SELECT d.id,d.asset_id,d.canonical_path,d.root_dir_file_id,d.volume_id,d.delivery_form,d.revision,d.last_seen_scan_id,d.health_status,d.root_path FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.id=? AND d.is_archived=0 AND a.archive_status='active'",[id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"asset_id":r.get::<_,String>(1)?,"path":r.get::<_,Option<String>>(2)?,"identity":r.get::<_,Option<String>>(3)?,"volume":r.get::<_,Option<String>>(4)?,"delivery_form":r.get::<_,String>(5)?,"deployment_revision":r.get::<_,i64>(6)?,"last_seen_scan_id":r.get::<_,Option<String>>(7)?,"health":r.get::<_,String>(8)?,"display_path":r.get::<_,Option<String>>(9)?}))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","没有可核验的活动位置"))?;
 if d["path"].as_str().is_none_or(|p|!Path::new(p).is_absolute()||p.len()>8192)||d["volume"].as_str().is_none_or(str::is_empty)||d["identity"].as_str().is_none_or(str::is_empty)||matches!(d["health"].as_str(),Some("offline"|"not_deployed"|"partial_missing"|"suspected_remnant")){return Err(err("ERR_VALIDATION","登记物理身份或位置状态不完整；不扩大分析范围"))}
 Ok(d)
}
pub(super) fn read(c:&Connection,id:&str)->R<(String,bool,usize,Value)>{
 let raw=c.query_row("SELECT status,cancel_requested,progress_done,checkpoint_json FROM tasks WHERE id=? AND task_type='space_analyze'",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,usize>(2)?,r.get::<_,String>(3)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","空间统计任务不存在"))?;
 if raw.3.len()>128*1024{return Err(err("ERR_DB_INCOMPATIBLE","空间统计回执超过上限"))}
 let v:Value=serde_json::from_str(&raw.3).map_err(|_|err("ERR_DB_INCOMPATIBLE","空间统计任务损坏"))?;
 if v["kind"]!=MARK{return Err(err("ERR_DB_INCOMPATIBLE","空间统计任务类型未知"))}Ok((raw.0,raw.1,raw.2,v))
}
pub(super) fn busy(c:&Connection)->R<bool>{Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type IN ('space_analyze','scan','backup') AND status IN ('queued','running','canceling','paused'))",[],|r|r.get(0))?)}
pub fn prepare(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["deployment_id","expected_path","expected_revision","confirm","file_query","file_page","file_page_size"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确选择一个登记位置后才统计元数据"))}
 let query=p.get("file_query").map_or(Some(""),Value::as_str).filter(|v|v.len()<=256&&!v.chars().any(char::is_control)).ok_or_else(||err("ERR_VALIDATION","文件筛选过长或无效"))?;
 let page=p.get("file_page").map_or(Some(1),Value::as_u64).filter(|v|(1..=100_000).contains(v)).ok_or_else(||err("ERR_VALIDATION","文件页码无效"))?;
 let page_size=p.get("file_page_size").map_or(Some(20),Value::as_u64).filter(|v|(1..=20).contains(v)).ok_or_else(||err("ERR_VALIDATION","每页最多20个文件"))?;
 let id=p["deployment_id"].as_str().ok_or_else(||err("ERR_VALIDATION","缺少登记位置"))?;
 let _metadata=crate::metadata_guard::acquire(data)?;
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let now=revision(&tx)?;if p["expected_revision"].as_i64()!=Some(now){return Err(err("ERR_STALE_REVISION","登记范围已变，请刷新"))}
 if busy(&tx)?{return Err(err("ERR_VALIDATION","先完成或取消当前扫描或空间统计任务"))}
 let d=dep(&tx,id)?;if d["display_path"].as_str().is_none()||p["expected_path"]!=d["display_path"]{return Err(err("ERR_STALE_REVISION","所显示位置已变化，请刷新"))}
 let id=scan_jobs::fresh_id()?;let v=json!({"kind":MARK,"deployment":d,"revision":now,"result":null,"cancel_checkpoint":null,"file_query":query,"file_page":page,"file_page_size":page_size});
 tx.execute("INSERT INTO tasks(id,task_type,status,progress_done,progress_total,checkpoint_json,started_at) VALUES(?,'space_analyze','queued',0,NULL,?,datetime('now'))",params![id,v.to_string()])?;tx.commit()?;
 status(data,&json!({"task_id":id}))
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let c=connection(data,false)?;
 let (state,cancel,done,v)=read(&c,id)?;
 let fresh=Some(revision(&c)?)==v["revision"].as_i64();let partial=state!="completed"||!fresh;
 Ok(json!({"task_id":id,"status":state,"cancel_requested":cancel,"entries_enumerated":done,"total_entries":null,"confirmed_revision":v["revision"],"deployment":v["deployment"],"cancel_checkpoint":v["cancel_checkpoint"],"result":if !partial{v["result"].clone()}else{Value::Null},"stale":!fresh,"coverage_partial":partial,"unverified_scope":if partial{v["deployment"]["display_path"].clone()}else{Value::Null},"reason":v["reason"],"recovery":v["recovery"],"max_entries":CAP,"max_ms":MS,"poll_entries":16,"file_actions":false,"protection_verified":false}))
}
pub fn cancel(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,_,done,mut v)=read(&tx,id)?;
 if state=="queued"||state=="running"{
  v["cancel_checkpoint"]=json!(done);
  if state=="queued"{tx.execute("UPDATE tasks SET status='canceled',cancel_requested=1,checkpoint_json=?,finished_at=datetime('now') WHERE id=?",params![v.to_string(),id])?;}
  else{tx.execute("UPDATE tasks SET status='canceling',cancel_requested=1,checkpoint_json=? WHERE id=?",params![v.to_string(),id])?;}
 }tx.commit()?;status(data,p)
}
fn summary(c:&Connection,m:&Value,v:&Value)->R<Value>{
 let rows=m["members"].as_array().ok_or_else(||err("ERR_DB_INCOMPATIBLE","空间统计成员证据缺失"))?;
 let protected=crate::output_protection::protected_keys(c,v["deployment"]["volume"].as_str().unwrap_or(""))?;
 let mut protected_count=0usize;let mut protected_logical=0u64;
 let mut allocated=Some(0u64);let mut external=0u64;let mut external_logical=0u64;let mut ext_examples=vec![];
 for f in rows{
  let links=f["link_count"].as_u64().ok_or_else(||err("ERR_DB_INCOMPATIBLE","链接数证据无效"))?;
  let aliases=f["alias_count"].as_u64().ok_or_else(||err("ERR_DB_INCOMPATIBLE","观察别名数无效"))?;
  let logical=f["size_bytes"].as_u64().ok_or_else(||err("ERR_DB_INCOMPATIBLE","体积证据无效"))?;
  if links<aliases||aliases==0{return Err(err("ERR_DB_INCOMPATIBLE","链接计数不一致"))}
  if protected.contains(f["file_index"].as_str().unwrap_or("")){protected_count+=1;protected_logical=protected_logical.checked_add(logical).filter(|s|*s<=SAFE).ok_or_else(||err("ERR_DB_INCOMPATIBLE","体积超限"))?;}
  allocated=allocated.and_then(|a|a.checked_add(f["allocated_bytes"].as_u64()?)).filter(|s|*s<=SAFE);
  if links>aliases{
   external+=1;external_logical=external_logical.checked_add(logical).filter(|s|*s<=SAFE).ok_or_else(||err("ERR_DB_INCOMPATIBLE","体积超限"))?;
   if ext_examples.len()<32{ext_examples.push(json!({"volume_id":f["volume_id"],"file_index":f["file_index"],"link_count":links,"alias_count":aliases,"logical_bytes":logical,"allocated_bytes":f["allocated_bytes"],"reclaimable_contribution_bytes":0}));}
  }
 }
 let page=crate::output_protection::page(m,v,&protected)?;
 Ok(json!({"file_inventory":page,"known_protected_physical_files":protected_count,"known_protected_logical_bytes":protected_logical,"known_protected_reclaimable_contribution_bytes":0,"state":"complete","coverage_partial":false,"logical_bytes":m["logical_bytes"],"allocated_bytes":allocated,"allocation_basis":if cfg!(windows){"FileStandardInfo.AllocationSize per unique physical file"}else{"POSIX st_blocks times 512 per unique file (engineering observation)"},"reclaimable_bytes":null,"reclaimable_reason":"user_protection_and_exclusive_physical_allocation_unverified","unique_physical_files":rows.len(),"observed_alias_paths":m["file_alias_count"],"external_link_physical_files":external,"external_link_logical_bytes":external_logical,"external_link_reclaimable_contribution_bytes":0,"external_link_examples":ext_examples,"external_examples_truncated":external>32,"passes":2,"payload_read":false}))
}
pub fn run(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;
 let metadata=crate::metadata_guard::acquire(data)?;
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 crate::metadata_guard::reject_scan(&tx)?;
 let (state,_,_,mut v)=read(&tx,id)?;
 if state!="queued"{return Err(err("ERR_VALIDATION","任务已开始或结束，不重复开启"))}
 let expected=v["revision"].as_i64().ok_or_else(||err("ERR_DB_INCOMPATIBLE","确认修订号缺失"))?;
 let d=v["deployment"].clone();let did=d["id"].as_str().ok_or_else(||err("ERR_DB_INCOMPATIBLE","确认位置缺失"))?;
 if revision(&tx)?!=expected||dep(&tx,did).ok().as_ref()!=Some(&d){
  v["reason"]=json!("stale_confirmation");tx.execute("UPDATE tasks SET status='failed',checkpoint_json=?,finished_at=datetime('now') WHERE id=?",params![v.to_string(),id])?;tx.commit()?;return status(data,p)
 }
 // Prepare all required runtime handles before claiming the queued task.
 let exe=std::env::current_exe().map_err(|_|err("ERR_IO_PERMISSION","程序保护目录未知"))?;
 let program=exe.parent().ok_or_else(||err("ERR_IO_PERMISSION","程序保护目录未知"))?;
 v["metadata_lease"]=json!({"protocol":"metadata-v1","identity":metadata.digest()});
 tx.execute("UPDATE tasks SET status='running',checkpoint_json=? WHERE id=?",params![v.to_string(),id])?;tx.commit()?;
 // Reuse the existing writer connection, avoiding reopen/migration checks
 // on every 16 actual iterator items. Transactions are still short.
 let mut observer_failed=false;
 let mut progress=|n:usize|->bool{
   let r=(||->R<bool>{
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (state,cancel):(String,bool)=tx.query_row("SELECT status,cancel_requested FROM tasks WHERE id=? AND task_type='space_analyze'",[id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    if cancel||state!="running"||revision(&tx)?!=expected{return Ok(true)}
    tx.execute("UPDATE tasks SET progress_done=? WHERE id=? AND status='running'",params![n,id])?;tx.commit()?;Ok(false)
   })();match r{Ok(v)=>v,Err(_)=>{observer_failed=true;true}}
 };
 let m=pandian_scanner::size_measure::measure_inventory(Path::new(d["path"].as_str().unwrap()),data,program,d["volume"].as_str().unwrap(),d["identity"].as_str().unwrap(),d["delivery_form"]=="single_file",CAP,MS,&mut progress);
 drop(progress);let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,cancel,_,mut v)=read(&tx,id)?;
 let fresh=revision(&tx)?==expected&&dep(&tx,did).ok().as_ref()==Some(&d);
 let (terminal,reason)=if cancel||state=="canceling"{("canceled",Some("requested"))}else if !fresh{("failed",Some("stale_during_measurement"))}else if observer_failed{("failed",Some("progress_channel_unavailable"))}else if m["state"]!="complete"{("failed",m["reason"].as_str())}else{match summary(&tx,&m,&v){Ok(s)=>{v["result"]=s;("completed",None)},Err(_)=>("failed",Some("summary_unverified"))}};
 v["reason"]=json!(reason);
 tx.execute("UPDATE tasks SET status=?,progress_done=?,checkpoint_json=?,finished_at=datetime('now') WHERE id=?",params![terminal,m["entries_checked"].as_u64().unwrap_or(0),v.to_string(),id])?;tx.commit()?;status(data,p)
}

/// Read only active space tasks; no process probe and no automatic recovery.
pub fn active(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&[])?;let c=connection(data,false)?;
 let mut q=c.prepare("SELECT id FROM tasks WHERE task_type='space_analyze' AND status IN ('queued','running','canceling','paused') ORDER BY id LIMIT 5")?;
 let ids=q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if ids.len()>4{return Err(err("ERR_DB_INCOMPATIBLE","活动空间任务过多；未自动处理"))}
 let mut result=vec![];
 for id in ids{let (state,_,done,v)=read(&c,&id)?;result.push(json!({"task_id":id,"status":state,"entries_enumerated":done,"path":v["deployment"]["display_path"],"has_lease_receipt":v["metadata_lease"]["protocol"]=="metadata-v1","recovery_not_yet_verified":true}));}
 Ok(json!({"items":result}))
}
/// Only a cooperating task that actually recorded this same database lease
/// can be marked failed/unknown, while currently owning that exclusive lease.
/// This never kills or attests termination of a process, or creates a result.
pub fn recover(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认只将失联任务标为未核实；不会终止进程或清理"))}
 let id=scan_jobs::task_id(p)?;let guard=crate::metadata_guard::acquire(data)?;
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,_,_,mut v)=read(&tx,id)?;
 if !matches!(state.as_str(),"running"|"canceling")||v["metadata_lease"]!=json!({"protocol":"metadata-v1","identity":guard.digest()})||!v["result"].is_null(){return Err(err("ERR_VALIDATION","非当前物理台账的已证协议任务，或已经结束；不能标记失联"))}
 v["reason"]=json!("worker_lease_released_outcome_unknown");v["recovery"]=json!({"cooperating_worker_lease_available":true,"process_termination_verified":false,"partial_results_published":false});
 tx.execute("UPDATE tasks SET status='failed',checkpoint_json=?,finished_at=datetime('now') WHERE id=?",params![v.to_string(),id])?;tx.commit()?;status(data,&json!({"task_id":id}))
}

/// Verify only a fresh completed task on this still-registered deployment.
pub(super) fn protection_context(c:&Connection,id:&str,expected:i64)->R<(Value,Value)>{
 let (state,_,_,v)=read(c,id)?;
 if state!="completed"||v["revision"].as_i64()!=Some(expected)||revision(c)?!=expected||v["result"]["coverage_partial"]!=false||!v["result"]["file_inventory"]["inventory_digest"].is_string(){return Err(err("ERR_STALE_REVISION","先重新打开完整空间统计，再选择个人成果"))}
 let d=v["deployment"].clone();let did=d["id"].as_str().ok_or_else(||err("ERR_DB_INCOMPATIBLE","无效登记位置"))?;
 if dep(c,did)?!=d{return Err(err("ERR_STALE_REVISION","登记位置已改变"))}
 Ok((d,v))
}

//! Opt-in single-root generations. Owns durable private checkpoint; no target execution.
use super::*;
use crate::scan_jobs::{fresh_id,object,read,still_same,task_id,MARK};
use pandian_scanner::chunked::{self,Spec,Limits};
use std::{collections::BTreeSet,path::PathBuf,time::Duration};
const MAX_PARTS:usize=32_768;
const MAX_CHECKPOINT_BYTES:usize=32*1024*1024;
const MAX_ASSEMBLED_ROWS:usize=50_000;
pub(super) const MAX_REVALIDATION_MS:u64=60_000;
fn busy()->CoreError{err("ERR_SCAN_BUSY","另一进程正在继续本台账的扫描任务")}
fn state_failed()->CoreError{err("ERR_DB_INCOMPATIBLE","分段检查点损坏，拒绝使用")}
fn stale()->CoreError{err("ERR_STALE_REVISION","目录、卷、范围、规则或台账已变；保留旧基线，请重新准备")}
fn rule_build()->String{
 let mut h=Sha256::new();
 h.update(b"pandian-segmented-rule-scanner-v54");
 for raw in [include_bytes!("../../lpm-rules/src/rules.json").as_slice(),include_bytes!("../../lpm-rules/src/lib.rs").as_slice(),
        include_bytes!("../../lpm-scanner/src/lib.rs").as_slice(),include_bytes!("../../lpm-scanner/src/chunked.rs").as_slice()]{
    h.update((raw.len() as u64).to_be_bytes());h.update(raw);
 }
 format!("{:x}",h.finalize())
}
pub(super) fn requested_depth(value:&Value)->R<u8>{
 value.as_u64().filter(|n|*n<=32).map(|n|n as u8).ok_or_else(||err("ERR_VALIDATION","本次扫描深度须为 0 到 32 的整数"))
}
pub(super) fn prepare_checkpoint(data:&Path,c:&Connection,id:&str,root:&Value,config:&mut Value,explicit_ms:Option<u64>,initial_depth:Option<u8>)->R<()>{
 // The saved root remains the scope/epoch guard. Only this generation's cursor reads the override.
 let depth=initial_depth.map_or_else(||root["depth"].clone(),|n|json!(n));
 let physical=anchored(data,root)?;
 let revision=guard_rules(c)?;
 let catalog_identity=pandian_scanner::observe_item_identity(&data.join(DB)).ok_or_else(stale)?;
 let generation=fresh_id()?;
 let enum_ms=root["max_ms"].as_u64().ok_or_else(state_failed)?;
 let validation_ms=explicit_ms.unwrap_or(enum_ms);
 if !(1..=MAX_REVALIDATION_MS).contains(&validation_ms){return Err(state_failed())}
 let budgets=json!({"enumeration":{"max_entries_per_step":root["max_entries"],"max_ms_per_step":enum_ms,"batch_max_entries":config["batch_max_entries"]},
     "revalidation":{"max_ms_per_pass":validation_ms,"passes":2,"explicit_override":explicit_ms.is_some()}});
 config["mode"]=json!("segmented");
 config["segmented_progress"]=json!({"configured_depth":root["depth"],"effective_depth":depth,"generation":generation,"completed_directories":0,"queued_directories":null,
    "entries_enumerated":0,"step_count":0,"assembled":false,"reason":null,"budgets":budgets});
 config["segmented_private"]=json!({"effective_depth":depth,"version":1,"task":id,"root_identity":physical.identity,"scope_facts":physical.protected,"catalog_identity":catalog_identity,
    "generation":generation,"revalidation_max_ms":validation_ms,"prepared_revision":revision,"rule_build":rule_build(),"cursor":null,
    "parts":[],"ready":false});
 Ok(())
}
pub(super) fn present(out:&mut Value,state:&str,c:&Value){
 out["mode"]=json!("segmented");
 out["root_id"]=c["selected"][0]["id"].clone();
 out["segmented_progress"]=c["segmented_progress"].clone();
 out["resume_allowed"]=json!(matches!(state,"queued"|"paused"|"running"));
}
pub fn pending(data:&Path,p:&Value)->R<Value>{
 object(p,&[])?;
 let c=connection(data,false)?;
 let mut s=c.prepare("SELECT id,status,json_extract(checkpoint_json,'$.selected[0].id'),json_extract(checkpoint_json,'$.segmented_progress') FROM tasks WHERE task_type='scan' AND status IN ('queued','paused','running','canceling') AND json_extract(checkpoint_json,'$.kind')=?1 AND json_extract(checkpoint_json,'$.mode')='segmented' ORDER BY started_at DESC,id DESC LIMIT 10")?;
 let rows=s.query_map([MARK],|q|Ok((q.get::<_,String>(0)?,q.get::<_,String>(1)?,q.get::<_,String>(2)?,q.get::<_,String>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut items=vec![];
 for (id,st,root,raw) in rows{
    if raw.len()>4096{return Err(state_failed())}
    let progress:Value=serde_json::from_str(&raw).map_err(|_|state_failed())?;
    items.push(json!({"task_id":id,"status":st,"root_id":root,"mode":"segmented","segmented_progress":progress,
                    "resume_allowed":matches!(st.as_str(),"queued"|"paused"|"running")}));
 }
 let mut stmt=c.prepare("SELECT id,status,json_extract(checkpoint_json,'$.selected[0].id'),json_extract(checkpoint_json,'$.segmented_progress') FROM tasks WHERE task_type='scan' AND status IN ('failed','canceled') AND json_extract(checkpoint_json,'$.kind')=?1 AND json_extract(checkpoint_json,'$.mode')='segmented' ORDER BY finished_at DESC,rowid DESC LIMIT 5")?;
 let mut recent=Vec::new();
 let found=stmt.query_map([MARK],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?;
 for r in found{
   let(id,state,root,raw)=r?;
   if raw.len()>4096{continue}
   let progress:Value=serde_json::from_str(&raw).map_err(|_|state_failed())?;
   recent.push(json!({"task_id":id,"status":state,"root_id":root,"mode":"segmented","segmented_progress":progress,"resume_allowed":false}));
 }
 Ok(json!({"items":items,"limit":10,"recent_terminal":recent}))
}
pub(super) fn cancel_segment(t:rusqlite::Transaction<'_>,data:&Path,p:&Value,state:&str,id:&str)->R<Value>{
 match state{
 "queued"|"paused"=>{t.execute("UPDATE tasks SET status='canceled',cancel_requested=1,finished_at=datetime('now'),checkpoint_json=json_set(checkpoint_json,'$.segmented_progress.reason','explicit_cancel') WHERE id=?",[id])?;},
 "running"|"canceling"=>{if let Ok(_idle)=lock(data){
     t.execute("UPDATE tasks SET status='canceled',cancel_requested=1,finished_at=datetime('now'),checkpoint_json=json_set(checkpoint_json,'$.segmented_progress.reason','explicit_cancel') WHERE id=?",[id])?;
   }else{t.execute("UPDATE tasks SET status='canceling',cancel_requested=1 WHERE id=?",[id])?;}},
 _=>(),
 }
 t.commit()?;
 crate::scan_jobs::status(data,p)
}
struct Anchor{
 identity:Value, protected:Vec<(PathBuf,Option<String>,Value)>, root:PathBuf,
 #[cfg(windows)] lease:pandian_m1_scopes::RootLease,
}
fn anchored(data:&Path,row:&Value)->R<Anchor>{
 let root=PathBuf::from(row["path"].as_str().ok_or_else(state_failed)?);
 let volume=row["volume"].as_str().ok_or_else(state_failed)?;
 #[cfg(windows)] {
    let lease=pandian_m1_scopes::lease(root.to_str().ok_or_else(stale)?).map_err(|_|stale())?;
    let plan=row.get("scope_plan").filter(|v|v.is_object()).ok_or_else(||err("ERR_VALIDATION","分段需要已经核验的 Windows 范围计划"))?;
    let actual=lease.directories.last().and_then(|x|serde_json::to_value(&x.identity).ok()).ok_or_else(stale)?;
    if actual!=plan["root"]["identity"]||actual["volume_id"]!=volume{return Err(stale())}
    let identity=json!({"volume_id":volume,"file_id":actual["file_id"]});
    let protected=plan["exclusion_anchors"].as_array().ok_or_else(state_failed)?.iter().map(|e|
      Ok((PathBuf::from(e["absolute"].as_str().ok_or_else(state_failed)?),e["relative"].as_str().map(str::to_owned),
          json!({"volume_id":e["identity"]["volume_id"],"file_id":e["identity"]["file_id"]}))))
      .collect::<R<Vec<_>>>()?;
    let _=data;
    return Ok(Anchor{identity,protected,root,lease});
 }
 #[cfg(target_os="linux")] {
    let chain=pandian_scanner::simulation_scope(&root,data,volume).map_err(|_|stale())?;
    let identity=chain.last().cloned().ok_or_else(stale)?;
    // This scanner verifies both roots and rejects aliases/ancestor/descendant scope.
    let protected_id=pandian_scanner::observe_item_identity(data).ok_or_else(stale)?;
    return Ok(Anchor{identity,protected:vec![(data.to_owned(),None,protected_id)],root});
 }
 #[cfg(not(any(target_os="linux",windows)))] {let _=(data,root,volume);Err(err("ERR_VALIDATION","本平台不支持分段扫描"))}
}
fn guard_rules(c:&Connection)->R<i64>{
 if c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get::<_,i64>(0))?>0{
   return Err(err("ERR_VALIDATION","当前分段扫描不支持启用外部规则包"));
 }
 pandian_review_commit::manual_pin::validate_overrides(c).map_err(|_|err("ERR_VALIDATION","现有人工覆盖格式未支持，不启动分段扫描"))?;
 Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)
}
#[cfg(target_os="linux")]
fn lock(data:&Path)->R<std::fs::File>{
 let c=connection(data,false)?;
 let db=data.join(DB);
 let before=pandian_scanner::observe_item_identity(&db).ok_or_else(stale)?;
 let fd=std::fs::File::open(&db).map_err(|_|busy())?;
 use std::os::unix::fs::MetadataExt;
 let actual=fd.metadata().map_err(|_|stale())?;
 let open_identity=json!({"volume_id":format!("dev-{:x}",actual.dev()),"file_id":format!("{:x}",actual.ino())});
 if !actual.is_file()||open_identity!=before{return Err(stale())}
 fd.try_lock().map_err(|_|busy())?;
 if pandian_scanner::observe_item_identity(&db).as_ref()!=Some(&before){return Err(stale())}
 drop(c);Ok(fd)
}
#[cfg(windows)]
fn lock(data:&Path)->R<lpm_os_win::OperationGuard>{
 let _c=connection(data,false)?;
 lpm_os_win::try_operation_lock(data).map_err(|_|busy())
}
#[cfg(not(any(target_os="linux",windows)))]
fn lock(_:&Path)->R<()>{Err(err("ERR_VALIDATION","本平台不支持分段扫描"))}
fn full(c:&Connection,id:&str)->R<Value>{
 let n:i64=c.query_row("SELECT length(CAST(checkpoint_json AS BLOB)) FROM tasks WHERE id=?1",[id],|r|r.get(0))?;
 if n<0||n as usize>MAX_CHECKPOINT_BYTES{return Err(state_failed())}
 let raw:String=c.query_row("SELECT checkpoint_json FROM tasks WHERE id=?1",[id],|r|r.get(0))?;
 serde_json::from_str(&raw).map_err(|_|state_failed())
}
fn keep(data:&Path,id:&str,mut c:Value,nominal:&str,why:Option<&str>)->R<()>{
 let profile_keep=pandian_m1_session_evidence::scan_profile::Span::start();
 let mut conn=connection(data,true)?;let t=conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (current,requested,_,_)=read(&t,id)?;
 if current!="running"&&current!="canceling"{return Err(stale())}
 let state=if nominal=="completed"&&c["results"][0]["status"]=="completed"{"completed"}
    else if requested||current=="canceling"{"canceled"}else{nominal};
 c["segmented_progress"]["reason"]=json!(if state=="canceled"{Some("explicit_cancel")}else{why});
 c["phase"]=json!(match state{"paused"=>"segmented_paused","completed"=>"finished","canceled"|"failed"=>"finished",_=>"segmented_filesystem"});
 if matches!(state,"completed"|"canceled"|"failed"){c["active_root"]=Value::Null;}
 let raw=c.to_string();
 if raw.len()>MAX_CHECKPOINT_BYTES{return Err(state_failed())}
 let terminal=matches!(state,"completed"|"canceled"|"failed");
 t.execute("UPDATE tasks SET status=?1,checkpoint_json=?2,progress_done=?3,finished_at=CASE WHEN ?4 THEN datetime('now') ELSE NULL END WHERE id=?5",
     params![state,raw,c["segmented_progress"]["entries_enumerated"].as_u64().unwrap_or(0),terminal,id])?;
 t.commit()?;profile_keep.finish("segmented_checkpoint_persist",raw.len());Ok(())
}
fn recovered(c:&Connection,id:&str,root:&str,session:&str)->R<Option<Value>>{
 let ours:Option<(String,String)>=c.query_row("SELECT s.status,s.summary_json FROM scan_sessions s WHERE s.id=?1 AND s.task_id=?2 AND EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND v.root_id=?3)",
    params![session,format!("scan-{session}"),root],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
 let Some((status,summary))=ours else{return Ok(None)};
 let doc:Value=serde_json::from_str(&summary).map_err(|_|state_failed())?;
 let _=id;
 Ok(Some(json!({"session_id":session,"root_id":root,"status":status,"recovered_committed_session":true,
    "coverage_complete":doc["baseline_advanced"]==true,"staging":{"baseline_advanced":doc["baseline_advanced"],"published_candidates":doc["published_candidates"]}})))
}
pub fn step(data:&Path,p:&Value)->R<Value>{run_step(data,p,false,false)}
pub fn deepen(data:&Path,p:&Value)->R<Value>{run_step(data,p,true,false)}
pub fn retry_local(data:&Path,p:&Value)->R<Value>{run_step(data,p,false,true)}
pub fn scoped_preview(data:&Path,p:&Value)->R<Value>{
 object(p,&["task_id"])?;let id=task_id(p)?;let c=connection(data,false)?;let conf=full(&c,id)?;
 let (state,_,_,_)=read(&c,id)?;
 if state!="paused" && !(state=="failed"&&matches!(conf["segmented_progress"]["reason"].as_str(),Some("maximum_depth_boundary"|"scoped_boundary_preview"))){return Ok(json!({"available":false}))}
 if conf["mode"]!="segmented"{return Err(state_failed())}
 Ok(conf["segmented_private"].get("scope_preview").cloned().unwrap_or(json!({"available":false})))
}
fn run_step(data:&Path,p:&Value,widen:bool,retry:bool)->R<Value>{
 object(p,if widen{&["task_id","effective_depth"]}else{&["task_id"]})?;
 let target_depth=p.get("effective_depth").map(requested_depth).transpose()?;
 let id=task_id(p)?;
 let status_args=json!({"task_id":id});
 let p=&status_args;
 // OS guard is held through formal commit and checkpoint update. An exited
 // process releases it; persisted "running" can then replay only the uncommitted step.
 let _metadata=crate::metadata_guard::acquire(data)?;
 #[cfg(windows)] let _guard=lock(data)?;
 let mut conn=connection(data,true)?;let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
 crate::metadata_guard::reject_space(&tx)?;
 let (state,canceled,_,public)=read(&tx,id)?;
 if public["mode"]!="segmented"{return Err(err("ERR_VALIDATION","普通扫描请使用 discovery run"))}
 if matches!(state.as_str(),"completed"|"canceled"|"failed"){tx.commit()?;return crate::scan_jobs::status(data,p)}
 let mut conf=full(&tx,id)?;
 let waiting=conf["segmented_progress"]["awaiting_depth_consent"]==true;
 if widen && (!waiting || state!="paused"){return Err(err("ERR_VALIDATION","只有已核实的深度边界才能继续"))}
 let retry_wait=conf["segmented_progress"]["awaiting_local_retry"]==true;
 if retry&&(!retry_wait||state!="paused"){return Err(err("ERR_VALIDATION","只有已核实的拒绝读取目录才能局部重试"))}
 if !widen&&!retry && (waiting||retry_wait) && !canceled && state!="canceling"{tx.commit()?;return crate::scan_jobs::status(data,p)}
 if let Some(target)=target_depth{
    if conf["explicit_single"]!=true{return Err(err("ERR_VALIDATION","自选继续深度须明确选择单个扫描根"))}
    let current=conf["segmented_private"].get("effective_depth").unwrap_or(&conf["selected"][0]["depth"]).as_u64().filter(|n|*n<=32).ok_or_else(state_failed)?;
    if u64::from(target)<=current{return Err(err("ERR_VALIDATION","继续扫描的目标深度必须大于本次已确认的深度"))}
 }
 let row=conf["selected"].as_array().filter(|r|r.len()==1).and_then(|a|a.first()).cloned().ok_or_else(state_failed)?;
 let rid=row["id"].as_str().ok_or_else(state_failed)?;
 // No deep copy of the persisted shard tree. Only tiny anchor/rule metadata
 // must outlive the specific step that mutates progress.
 let private={let source=&conf["segmented_private"];
     let mut anchors=json!({});
     for k in ["generation","version","task","prepared_revision","rule_build","catalog_identity","root_identity","scope_facts","ready","revalidation_max_ms"]{
       if let Some(v)=source.get(k){anchors[k]=v.clone();}
     }
     anchors
 };
 let generation=private["generation"].as_str().filter(|s|s.len()==32&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(state_failed)?;
 if private["version"]!=1||private["task"]!=id||conf["segmented_progress"]["generation"]!=generation{return Err(state_failed())}
 if let Some(result)=recovered(&tx,id,rid,generation)?{
    // Publication won before an interruption or a late cancellation. Expose the
    // actual committed result and never write a second session for this generation.
    tx.execute("UPDATE tasks SET status='running' WHERE id=?",[id])?;tx.commit()?;
    conf["results"]=json!([result]);conf["segmented_progress"]["assembled"]=json!(true);
    keep(data,id,conf,"completed",Some("recovered_committed_session"))?;
    return crate::scan_jobs::status(data,p)
 }
 if canceled||state=="canceling"{
    tx.execute("UPDATE tasks SET status='canceled',cancel_requested=1,finished_at=datetime('now'),checkpoint_json=json_set(checkpoint_json,'$.segmented_progress.reason','explicit_cancel') WHERE id=?",[id])?;
    tx.commit()?;return crate::scan_jobs::status(data,p)
 }
 let active:i64=tx.query_row("SELECT count(*) FROM tasks WHERE id<>?1 AND task_type='scan' AND status IN ('running','canceling') AND json_extract(checkpoint_json,'$.kind')=?2",params![id,MARK],|r|r.get(0))?;
 if active>0{return Err(busy())}
 let expected=private["prepared_revision"].as_i64().ok_or_else(state_failed)?;
 let epoch=epoch_gap(data,&tx,&row,expected,&private)?;
 let phase=if private["ready"]==true{"segmented_revalidation"}else{"segmented_filesystem"};
 conf["active_root"]=json!(rid);conf["phase"]=json!(phase);
 tx.execute("UPDATE tasks SET status='running',checkpoint_json=json_set(checkpoint_json,'$.active_root',?1,'$.phase',?2) WHERE id=?3",params![rid,phase,id])?;tx.commit()?;
 if let Some(fact)=epoch{
    mark_epoch(&mut conf,"checkpoint",fact);
    keep(data,id,conf,"failed",Some("scope_rules_or_catalog_changed"))?;
    return crate::scan_jobs::status(data,p)
 }
 let scope=match crate::scan_jobs::scope_plan_for_root(data,id,rid){
    Ok(v)=>v,Err(_)=>{mark_epoch(&mut conf,"checkpoint",("scope_plan_unverified","无法复核已保存的范围计划；未确认对象发生替换。"));keep(data,id,conf,"failed",Some("scope_anchor_changed"))?;return crate::scan_jobs::status(data,p)}
 };
 let anchor=match anchored(data,&row){
    Ok(a) if a.identity==private["root_identity"]&&json!(a.protected)==private["scope_facts"]=>a,
    candidate=>{
       let (why,detail,msg)=match candidate{
         Ok(a) if a.identity!=private["root_identity"]=>("root_volume_or_protected_identity_changed","identity_changed","本轮根目录的物理身份与断点不符，请重新选择目录。"),
         Ok(_)=>("root_volume_or_protected_identity_changed","volume_or_scope_changed","受保护范围和原断点不一致，本轮未发布。"),
         Err(_)=>("scope_anchor_unverified","unknown","本轮无法重新核验扫描根的身份或可读性；未把它认成对象已替换。"),
       };
       conf["segmented_progress"]["revalidation"]=json!({"reason":why,"message":msg,"stage":"root_anchor","complete":false,
          "attribution":{"reason":detail,"subject":"root","phase":"anchor","complete":false}});
       keep(data,id,conf,"failed",Some(why))?;return crate::scan_jobs::status(data,p)
    }
 };
 let vol=row["volume"].as_str().ok_or_else(state_failed)?;
 let depth=conf["segmented_private"].get("effective_depth").unwrap_or(&row["depth"]).as_u64().filter(|n|*n<=32).ok_or_else(state_failed)? as u8;
 let excludes:BTreeSet<String>=serde_json::from_str(row["exclude"].as_str().ok_or_else(state_failed)?).map_err(|_|state_failed())?;
 let rule=private["rule_build"].as_str().ok_or_else(state_failed)?;
 let spec=Spec{root:&anchor.root,volume:vol,expected_root:&anchor.identity,depth,excludes:&excludes,protected:&anchor.protected,rule_hash:rule,generation};
 let prior_total=conf["segmented_progress"]["entries_enumerated"].as_u64().ok_or_else(state_failed)?;
 let batch=conf["batch_max_entries"].as_u64().ok_or_else(state_failed)?;
 let segment=row["max_entries"].as_u64().ok_or_else(state_failed)?;
 let duration=row["max_ms"].as_u64().ok_or_else(state_failed)?;
 let verify_ms=match private.get("revalidation_max_ms"){None=>duration,Some(v)=>v.as_u64().filter(|n|(1..=MAX_REVALIDATION_MS).contains(n)).ok_or_else(state_failed)?};
 if !(1..=80_000).contains(&batch)||!(1..=20_000).contains(&segment)||!(1..=15_000).contains(&duration){return Err(state_failed())}
 let part_count=parts_ref(&conf)?.len();
 let cursor=if conf["segmented_private"]["cursor"].is_null(){
    match chunked::begin(&spec){
       Ok(v)=>v,Err(_)=>{keep(data,id,conf,"failed",Some("segment_open_failed"))?;return crate::scan_jobs::status(data,p)}
    }
 }else{conf["segmented_private"]["cursor"].clone()};
 let cancel_reader=connection(data,false)?;
 let cancel=||crate::scan_jobs::cancel_status_scalar(&cancel_reader,id).unwrap_or(true);
 if private["ready"]!=true{
    let width=batch.saturating_sub(prior_total).min(segment) as usize;
    if width==0{keep(data,id,conf,"failed",Some("segmented_batch_budget_reached"))?;return crate::scan_jobs::status(data,p)}
    let now=std::time::Instant::now();
    let mut last_cancel_poll=now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
    let mut probes_since_poll=64usize;
    let mut seen_cancel=false;
    let profile_segment=pandian_m1_session_evidence::scan_profile::Span::start();
    let out=match chunked::step(&spec,&cursor,Limits{segment_entries:width,directory_entries:segment as usize,max_operations:256,soft_time:Duration::from_millis(duration)},||{
       probes_since_poll+=1;
       if !seen_cancel&&(probes_since_poll>=64||last_cancel_poll.elapsed()>=Duration::from_millis(250)){
          probes_since_poll=0;last_cancel_poll=std::time::Instant::now();seen_cancel=cancel();
       }
       seen_cancel
    }){
       Ok(v)=>v,Err(_)=>{keep(data,id,conf,"failed",Some("segment_observation_or_checkpoint_failed"))?;return crate::scan_jobs::status(data,p)}
    };
    let attempted=out.attempted_entries as u64;
    profile_segment.finish("segmented_enumeration",out.attempted_entries as usize);
    if attempted>width as u64||part_count.saturating_add(out.completed.len())>MAX_PARTS{
       keep(data,id,conf,"failed",Some("segmented_checkpoint_budget_reached"))?;return crate::scan_jobs::status(data,p)
    }
    let gaps=out.cursor["gaps"].as_object().map_or(0,|o|o.len());
    let safe_reason=|v:&Value|v.as_str().filter(|r|r.len()<=96&&r.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')).unwrap_or("directory_gap").to_owned();
    let mut reasons=std::collections::BTreeMap::<String,usize>::new();
    for v in out.cursor["gaps"].as_object().into_iter().flat_map(|o|o.values()) {*reasons.entry(safe_reason(v)).or_default()+=1;}
    let queued=out.cursor["pending"].as_array().or_else(||out.cursor["queue"].as_array()).map(Vec::len);
    let total_parts=part_count+out.completed.len();
    conf["segmented_private"]["parts"].as_array_mut().ok_or_else(state_failed)?.extend(out.completed);
    conf["segmented_progress"]["completed_directories"]=json!(total_parts);
    conf["segmented_progress"]["queued_directories"]=json!(queued);
    conf["segmented_progress"]["coverage_gaps"]=json!(gaps);
    conf["segmented_progress"]["coverage_gap_reasons"]=json!(reasons);
    conf["segmented_progress"]["entries_enumerated"]=json!(prior_total+attempted);
    conf["segmented_progress"]["step_count"]=json!(conf["segmented_progress"]["step_count"].as_u64().unwrap_or(0)+1);
    conf["segmented_private"]["cursor"]=out.cursor;
    conf["segmented_private"]["ready"]=json!(out.status=="ready_to_assemble");
    let (state,reason)=match out.status{
       "ready_to_assemble"=>("paused","ready_to_revalidate"),
       "paused"=>("paused","segment_committed"),
       "canceled"=>("canceled","explicit_cancel"),
       _=>("failed","blocked_directory_or_scope"),
    };
    // The bound is checked before mutating SQLite, so old committed parts always
    // remain retrievable on a finite checkpoint exhaustion.
    if conf.to_string().len()>MAX_CHECKPOINT_BYTES{
       let mut old=full(&connection(data,false)?,id)?;
       old["segmented_progress"]["entries_enumerated"]=json!(prior_total+attempted);
       keep(data,id,old,"failed",Some("segmented_checkpoint_bytes_exhausted"))?;
    }else{keep(data,id,conf,state,Some(reason))?;}
    return crate::scan_jobs::status(data,p)
 }
 if cancel(){keep(data,id,conf,"canceled",Some("explicit_cancel"))?;return crate::scan_jobs::status(data,p)}
 // Completeness verification is a separate step. Reopen each accepted directory
 // and every committed member before deriving current formal scanner facts.
 let mut first=revalidate(&spec,&cursor,parts_ref(&conf)?,verify_ms,&cancel);
 record_pass(&mut conf,"before_sources",&first);
 if first.control.is_none()&&first.result.as_ref().is_some_and(scoped_boundary){
    let snapshot=first.result.as_ref().ok_or_else(state_failed)?;
    if let Some(f)=valid_epoch(data,id,rid,&row,expected,&anchor,&private)?{
       mark_epoch(&mut conf,"scoped_preview",f);keep(data,id,conf,"failed",Some("scope_rules_or_catalog_changed"))?;return crate::scan_jobs::status(data,p)
    }
    let depth_clipped=scoped_depth(snapshot);
    let denied=coverage_boundaries(Some(snapshot))["permission_denied"].as_u64().unwrap_or(0);
    if retry {
       let outcome=chunked::retry_permission_children(&spec,&cursor,parts_ref(&conf)?,Duration::from_millis(verify_ms),&cancel);
       if let Ok((next,parts,n))=outcome{
          if n>0 {
             if cancel()||valid_epoch(data,id,rid,&row,expected,&anchor,&private)?.is_some(){keep(data,id,conf,"failed",Some("scope_rules_or_catalog_changed"))?;return crate::scan_jobs::status(data,p)}
             conf["segmented_private"]["cursor"]=next;conf["segmented_private"]["ready"]=json!(false);
             conf["segmented_progress"]["queued_directories"]=json!(n);
             conf["segmented_progress"]["retained_directories"]=json!(parts.len());
             conf["segmented_progress"]["awaiting_local_retry"]=json!(false);
             conf["segmented_progress"]["awaiting_depth_consent"]=json!(false);
             conf["segmented_private"]["scope_preview"]=Value::Null;
             conf["segmented_progress"]["verified_object_count"]=Value::Null;
             conf["segmented_progress"]["revalidation"]=Value::Null;
             conf["segmented_private"]["parts"]=json!(parts);
             keep(data,id,conf,"paused",Some("permission_frontier_reopened"))?;
             return crate::scan_jobs::status(data,p)
          }
       }else{conf["segmented_private"]["scope_preview"]=Value::Null;conf["segmented_progress"]["awaiting_local_retry"]=json!(false);conf["segmented_progress"]["awaiting_depth_consent"]=json!(false);conf["segmented_progress"]["verified_object_count"]=Value::Null;keep(data,id,conf,"failed",Some("local_retry_guard_failed"))?;return crate::scan_jobs::status(data,p)}
       if cancel(){keep(data,id,conf,"canceled",Some("explicit_cancel"))?;return crate::scan_jobs::status(data,p)}
       // No permission was regained or the boundary could not be safely reopened.
       conf["segmented_progress"]["local_retry_no_progress"]=json!(true);
    }else if widen {
       let extended=target_depth.unwrap_or(32);
       let (nc,parts,n)=chunked::open_deeper_frontier(&spec,&cursor,parts_ref(&conf)?,extended)
          .map_err(|_|err("ERR_STALE_REVISION","断点已变，不能拓展范围"))?;
       conf["segmented_private"]["cursor"]=nc;conf["segmented_private"]["ready"]=json!(false);
       conf["segmented_private"]["effective_depth"]=json!(extended);
       conf["segmented_progress"]["retained_directories"]=json!(parts.len());
       conf["segmented_progress"]["completed_directories"]=json!(parts.len());
       conf["segmented_progress"]["queued_directories"]=json!(n);
       conf["segmented_progress"]["effective_depth"]=json!(extended);
       conf["segmented_private"]["parts"]=json!(parts);
       conf["segmented_progress"]["awaiting_depth_consent"]=json!(false);
       conf["segmented_progress"]["awaiting_local_retry"]=json!(false);
       conf["segmented_private"]["scope_preview"]=Value::Null;
       conf["segmented_progress"]["verified_object_count"]=Value::Null;
       conf["segmented_progress"]["revalidation"]=Value::Null;
       keep(data,id,conf,"paused",Some("depth_frontier_expanded"))?;
       return crate::scan_jobs::status(data,p)
    }
    {
       let checks=coverage_boundaries(Some(snapshot));
       let gaps:Vec<_>=snapshot["coverage"].as_array().into_iter().flatten().filter(|x|x["status"]!="completed").collect();
       let extra_boundary=gaps.iter().any(|x|x["status"]=="failed"||x["status"]=="skipped"||x["reason"]=="explicit_user_exclusion");
       let overlap=|a:&str,b:&str|a=="."||b=="."||a==b||a.strip_prefix(b).is_some_and(|x|x.starts_with('/'))||b.strip_prefix(a).is_some_and(|x|x.starts_with('/'));
       // Preview = filesystem observations with verified physical identity, not
       // ownership/absence conclusions and never automatic registrations.
       let rows=snapshot["observations"].as_array().ok_or_else(state_failed)?;
       let usable_rows=rows.iter().filter(|row|row["identity"]["file_id"].is_string());
       let total=usable_rows.clone().count();
       let preview:Vec<_>=usable_rows.take(25).map(|row|json!({"relative_path":row["path"],"type":row["kind"]})).collect();
       let profile_preview=pandian_m1_session_evidence::scan_profile::Span::start();
       let provisional=serde_json::from_value::<pandian_recognize_m1_dev::Input>(json!({"schema_version":"1.0","observations":rows}))
         .ok().and_then(|input|pandian_recognize_m1_dev::Rules::compile(None).ok().and_then(|rules|pandian_recognize_m1_dev::recognize(&input,&rules).ok()));
       let candidates=provisional.map(|r|{let v:Vec<_>=r.candidates.iter().filter(|c|c.identity.is_some()&&(!extra_boundary||!gaps.iter().any(|g|g["path"].as_str().is_some_and(|p|overlap(&c.path,p))))).collect();
         json!({"count":v.len(),"sample":v.iter().take(25).map(|c|json!({"path":c.path,"type":c.kind})).collect::<Vec<_>>()})});
       profile_preview.finish("segmented_preview_recognition",total);
       conf["segmented_private"]["scope_preview"]=json!({"available":true,"filesystem_only_candidate_preview":candidates,"scope_depth":depth,"verified_object_count":total,"sample_limit":25,"objects":preview,"baseline_advanced":false,"partial_boundary":extra_boundary,"can_register":false,"owner_unknown":true,"local_boundaries":gaps.iter().take(25).map(|g|json!({"relative_path":g["path"],"status":g["status"],"reason":g["reason"]})).collect::<Vec<_>>()});
       conf["segmented_progress"]["effective_depth"]=json!(depth);
       conf["segmented_progress"]["verified_object_count"]=json!(total);
       conf["segmented_progress"]["awaiting_depth_consent"]=json!(depth_clipped&&depth<32);
       conf["segmented_progress"]["awaiting_local_retry"]=json!(denied>0);
       conf["segmented_progress"]["revalidation"]=json!({"complete":false,"stage":"before_sources","reason":if depth_clipped{"scoped_depth_preview"}else{"scoped_boundary_preview"},"coverage_boundaries":checks,"message":"已核实可安全读取的范围；主动排除、链接和无法读取的区域不作缺失或归属判断，没有改写完整基线。"});
       keep(data,id,conf,if denied>0||depth_clipped&&depth<32{"paused"}else{"failed"},Some(if denied>0{"scoped_boundary_preview"}else if depth_clipped&&depth<32{"scoped_depth_preview"}else if depth_clipped{"maximum_depth_boundary"}else{"scoped_boundary_preview"}))?;
    }
    return crate::scan_jobs::status(data,p)
 }
 if first.control.is_none() && first.result.as_ref().is_some_and(|v|v["run"]["status"]=="limited"){
    if try_repair(data,id,rid,&row,expected,&anchor,&private,&spec,&cursor,&mut conf,&first,"before_sources",verify_ms,&cancel)?{
       keep(data,id,conf,"paused",Some("changed_subtree_requeued"))?;return crate::scan_jobs::status(data,p)
    }
 }
 let mut snap=if first.control.is_none()&&first.result.as_ref().is_some_and(usable){first.result.take().ok_or_else(state_failed)?}else{
       let (state,code)=retain_pass_failure(&mut conf,&first,"before_sources","segment_revalidation_incomplete_or_changed");
       keep(data,id,conf,state,Some(code))?;return crate::scan_jobs::status(data,p)
 };
 if cancel(){keep(data,id,conf,"canceled",Some("explicit_cancel"))?;return crate::scan_jobs::status(data,p)}
 if let Some(fact)=valid_epoch(data,id,rid,&row,expected,&anchor,&private)?{
    mark_epoch(&mut conf,"before_sources",fact);
    keep(data,id,conf,"failed",Some("scope_rules_or_catalog_changed"))?;return crate::scan_jobs::status(data,p)
 }
 let mut fs_receipt=json!({"budget_scope":"segmented_filesystem","max_ms_per_step":duration,"batch_max_entries":batch,
    "configured_depth":row["depth"],"effective_depth":depth,"entries_enumerated_prior_steps":prior_total,"generation":generation,"revalidated":true});
 for key in ["chunk_revalidated_directories","chunk_assembly_file_checks","chunk_assembly_directory_reenumerations"]{
    if let Some(count)=snap["run"][key].as_u64(){fs_receipt[key]=json!(count);}
 }
 snap["run"]["filesystem_budget"]=fs_receipt;
 let mut observed=crate::discovery::ObservedRoot{rid:rid.into(),path:row["path"].as_str().ok_or_else(state_failed)?.into(),
    volume:vol.into(),depth,revision:expected,root:anchor.root.clone(),rule_state:crate::rule_config::snapshot(&connection(data,false)?)?.receipt,snapshot:snap,status:"completed".into(),scope_plan:scope,
    #[cfg(windows)] lease:None};
 let options=crate::scan_jobs::evidence_options(data,id)?;
 let fused=crate::discovery::fuse_batch(data,id,std::slice::from_ref(&observed),options,false);
 let Some((_,rec,sources,policy))=fused.into_iter().find(|(r,_,_,_)|r==rid)else{
   keep(data,id,conf,"failed",Some("formal_evidence_unavailable"))?;return crate::scan_jobs::status(data,p)
 };
 if cancel(){keep(data,id,conf,"canceled",Some("explicit_cancel"))?;return crate::scan_jobs::status(data,p)}
 if rec["recognition_unavailable"]==true||policy["sources"].as_object().is_none_or(|m|m.values().any(|v|!matches!(v["status"].as_str(),Some("complete"|"not_requested")))){
    keep(data,id,conf,"failed",Some("selected_formal_sources_incomplete"))?;return crate::scan_jobs::status(data,p)
 }
 // Revalidate the whole scoped snapshot again after providers. This inspection
 // has its own wall budget; it must match the first assembled evidence exactly.
 let last=revalidate(&spec,&cursor,parts_ref(&conf)?,verify_ms,&cancel);
 record_pass(&mut conf,"after_sources",&last);
 if last.control.is_some()||last.result.as_ref().is_none_or(|v|!usable(v)||v["observations"]!=observed.snapshot["observations"]||v["coverage"]!=observed.snapshot["coverage"]){
    if last.control.is_none() && try_repair(data,id,rid,&row,expected,&anchor,&private,&spec,&cursor,&mut conf,&last,"after_sources",verify_ms,&cancel)?{
       keep(data,id,conf,"paused",Some("changed_subtree_requeued"))?;return crate::scan_jobs::status(data,p)
    }
    let (state,code)=retain_pass_failure(&mut conf,&last,"after_sources","scope_changed_after_formal_sources");
    keep(data,id,conf,state,Some(code))?;return crate::scan_jobs::status(data,p)
 }
 drop(last);
 // Mutate the bounded receipt only; both complete observations must match exactly above.
 observed.snapshot["run"]["filesystem_budget"]["revalidation_budget"]=json!({"max_ms_per_pass":verify_ms,"passes":2,
    "before_sources":conf["segmented_progress"]["revalidation_passes"]["before_sources"],
    "after_sources":conf["segmented_progress"]["revalidation_passes"]["after_sources"]});
 if let Some(fact)=epoch_gap(data,&connection(data,false)?,&row,expected,&private)?{
    mark_epoch(&mut conf,"after_sources",fact);
    keep(data,id,conf,"failed",Some("catalog_changed_before_formal_stage"))?;return crate::scan_jobs::status(data,p)
 }
 // The Windows RootLease stays held by anchor throughout both validation
 // passes and local repair; only transfer it when publication consumes observed.
 #[cfg(windows)] {observed.lease=Some(anchor.lease);}
 let result=crate::discovery::publish_observed_as(data,observed,Some(id),expected,rec,sources,policy,Some(generation));
 match result{
    Ok(v)=>{
       let final_state=if v["status"]=="canceled"{"canceled"}else if v["status"]=="completed"{"completed"}else{"failed"};
       conf["segmented_progress"]["assembled"]=json!(final_state=="completed");
       conf["results"]=json!([v]);keep(data,id,conf,final_state,None)?;
    }
    Err(e)=>keep(data,id,conf,"failed",Some(e.code))?,
 }
 crate::scan_jobs::status(data,p)
}
fn try_repair(data:&Path,id:&str,rid:&str,row:&Value,expected:i64,anchor:&Anchor,private:&Value,spec:&Spec<'_>,cursor:&Value,conf:&mut Value,pass:&Pass,stage:&str,ms:u64,cancel:&impl Fn()->bool)->R<bool>{
 let n=conf["segmented_progress"]["partial_repair_count"].as_u64().unwrap_or(0);
 if n>=8||cancel(){return Ok(false)}
 let Some(f)=pass.result.as_ref()else{return Ok(false)};
 if valid_epoch(data,id,rid,row,expected,anchor,private)?.is_some(){return Ok(false)}
 let Ok((next,kept,discarded))=chunked::reopen_changed_subtree(spec,cursor,parts_ref(conf)?,f,Duration::from_millis(ms),cancel) else{
    conf["segmented_progress"]["partial_repair_declined"]=json!(true);return Ok(false)
 };
 if cancel()||valid_epoch(data,id,rid,row,expected,anchor,private)?.is_some(){return Ok(false)}
 let retained=kept.len();let discarded_total=discarded as u64+conf["segmented_progress"]["partial_repair_discarded_total"].as_u64().unwrap_or(0);
 conf["segmented_private"]["parts"]=json!(kept);conf["segmented_private"]["cursor"]=next;conf["segmented_private"]["ready"]=json!(false);
 conf["segmented_private"]["scope_preview"]=Value::Null;conf["segmented_progress"]["awaiting_depth_consent"]=json!(false);
 conf["segmented_progress"]["awaiting_local_retry"]=json!(false);
 conf["segmented_progress"]["verified_object_count"]=Value::Null;conf["segmented_progress"]["completed_directories"]=json!(retained);
 conf["segmented_progress"]["queued_directories"]=json!(1);conf["segmented_progress"]["partial_repair_count"]=json!(n+1);
 conf["segmented_progress"]["partial_repair_discarded_total"]=json!(discarded_total);
 conf["segmented_progress"]["partial_repair_last"]=json!({"stage":stage,"retained_directories":retained,"discarded_directories":discarded,"queued_subtrees":1,"revalidation":public_attribution(&f["run"]["chunk_revalidation"])});
 conf["segmented_progress"]["revalidation"]=Value::Null;
 Ok(true)
}
fn parts_ref(conf:&Value)->R<&[Value]>{
 conf["segmented_private"]["parts"].as_array().filter(|v|v.len()<=MAX_PARTS).map(Vec::as_slice).ok_or_else(state_failed)
}
struct Pass{result:Option<Value>,control:Option<&'static str>,elapsed_ms:u64}
fn revalidate(spec:&Spec<'_>,cursor:&Value,parts:&[Value],ms:u64,cancel:&impl Fn()->bool)->Pass{
 let start=std::time::Instant::now();
 let mut last_poll=start.checked_sub(Duration::from_secs(1)).unwrap_or(start);
 let mut calls=64u32;
 let mut cancelled=false;
 let max=Duration::from_millis(ms);
 let result=chunked::assemble_with_budget(spec,cursor,parts,max,||{
   calls=calls.saturating_add(1);
   if !cancelled&&(calls>=64||last_poll.elapsed()>=Duration::from_millis(250)){
      calls=0;last_poll=std::time::Instant::now();cancelled=cancel();
   }
   cancelled
 }).ok();
 let control=if cancelled||cancel(){Some("explicit_cancel")}else if time_exhausted(result.as_ref(),start.elapsed()>=max){Some("revalidation_time_budget_reached")}else{None};
 Pass{result,control,elapsed_ms:start.elapsed().as_millis().min(u64::MAX as u128) as u64}
}
fn time_exhausted(v:Option<&Value>,wall_expired:bool)->bool{
 v.is_some_and(|v| {
   let run=&v["run"];
   (matches!(run["chunk_reason"].as_str(),Some("assembly_stop_requested"|"assembly_stop_or_budget"))
      &&run["chunk_revalidation"]["reason"]=="validation_budget_exhausted")
   ||wall_expired&&(usable(v)||scoped_boundary(v))
 })
}
fn record_pass(c:&mut Value,stage:&str,p:&Pass){
 let run=p.result.as_ref().and_then(|v|v.get("run"));
 let stat=|key:&str|run.and_then(|v|v[key].as_u64());
 let completed=p.control.is_none()&&p.result.as_ref().is_some_and(usable);
 c["segmented_progress"]["revalidation_passes"][stage]=json!({"elapsed_ms":p.elapsed_ms,"complete":completed,
  "directories_checked":stat("chunk_revalidated_directories"),"files_checked":stat("chunk_assembly_file_checks")});
}
fn coverage_boundaries(v:Option<&Value>)->Value{
 let mut counts=std::collections::BTreeMap::<&str,usize>::new();
 for item in v.and_then(|v|v["coverage"].as_array()).into_iter().flatten(){
   let key=match(item["status"].as_str(),item["reason"].as_str()){
     (Some("depth_limited"),_)=>Some("configured_depth"),
     (Some("excluded"),Some("explicit_user_exclusion"|"explicit_scope_exclusion"))=>Some("explicit_exclusion"),
     (_,Some("cross_mount_scope"))=>Some("cross_mount"),
     (Some("excluded"),_)=>Some("rule_or_protected_exclusion"),
     (Some("skipped"),Some("symlink_or_reparse"))=>Some("link_not_followed"),
     (Some("failed"),Some("permission_denied"|"access_denied"))=>Some("permission_denied"),
     (Some("skipped"),_)=>Some("other_skipped"),_=>None,
   };
   if let Some(k)=key{*counts.entry(k).or_default()+=1;}
 }
 json!(counts)
}
fn retain_pass_failure(c:&mut Value,p:&Pass,stage:&str,fallback:&'static str)->(&'static str,&'static str){
 let original=retain_revalidation(c,p.result.as_ref(),stage);
 let boundaries=coverage_boundaries(p.result.as_ref());
 let has_boundary=boundaries.as_object().is_some_and(|v|!v.is_empty());
 let code=p.control.or(original).unwrap_or(if has_boundary&&p.result.as_ref().is_some_and(|v|v["run"]["status"]=="completed"){"planned_boundary_prevents_complete_publication"}else{fallback});
 if p.control.is_some()||original.is_none(){
   let attributed=c["segmented_progress"]["revalidation"].get("attribution").cloned();
   let msg=match code{
     "explicit_cancel"=>"已请求取消复核，本轮结果未发布。",
     "revalidation_time_budget_reached"=>"目录已读完，但到达复核时间上限，本轮结果未发布。可缩小范围，或明确延长复核时间后重新开始。",
     "planned_boundary_prevents_complete_publication"=>"此任务遇到深度、排除或跳过边界，不能作为完整结果；没有据此判定对象变化。",
     _=>"没有证据证明本轮完整，旧结果保持不变。",
   };
   c["segmented_progress"]["revalidation"]=json!({"reason":code,"message":msg,"stage":stage,"complete":false,"coverage_boundaries":boundaries});
   if let Some(a)=attributed{c["segmented_progress"]["revalidation"]["attribution"]=a;}
 }
 (if code=="explicit_cancel"{"canceled"}else{"failed"},code)
}
fn public_attribution(v:&Value)->Option<Value>{
 let reason=v["reason"].as_str()?.to_owned();let subject=v["subject"].as_str()?;let phase=v["phase"].as_str()?;
 if v["complete"]!=false||!matches!(reason.as_str(),"identity_changed"|"write_time_changed"|"change_stamp_changed"|"size_changed"|"attributes_changed"|"multiple_stamp_fields_changed"|"content_changed"|"missing"|"permission_denied"|"link_or_reparse"|"wrong_object_type"|"device_unavailable"|"volume_or_scope_changed"|"checkpoint_incomplete"|"validation_budget_exhausted"|"interrupted"|"read_or_metadata_unavailable"|"unknown")
  ||!matches!(subject,"root"|"directory"|"file"|"checkpoint"|"scan")||!matches!(phase,"anchor"|"checkpoint"|"reopen"|"dependency"|"metadata"|"final_check"){return None}
 Some(json!({"reason":reason,"subject":subject,"phase":phase,"complete":false}))
}
fn retain_revalidation(conf:&mut Value,v:Option<&Value>,stage:&str)->Option<&'static str>{
 let v=v?;
 if v["run"]["status"]!="limited"||v["run"]["chunk_state"]!="gap"||v["run"]["incomplete"]!=true{return None}
 let raw=v["run"]["chunk_reason"].as_str()?;
 // The scanner emits one targeted gap. Only agree with its corroborating
 // coverage record; never forward its path or an exception/error string.
 let rows=v["coverage"].as_array()?;
 if rows.len()!=1||rows[0]["status"]!="partial"||rows[0]["reason"]!=raw{return None}
 let attribution=public_attribution(&v["run"]["chunk_revalidation"]);
 let (code,message)=match raw{
    "directory_identity_or_timestamp_changed"=>("directory_identity_or_timestamp_changed","已观察目录的身份或修改时间发生变化，请重新准备扫描。"),
    "directory_changed_after_assembly"=>("directory_changed_after_assembly","合并验证后目录发生变化，未登记此次结果。"),
    "directory_no_longer_reopens"=>("directory_no_longer_reopens","已观察目录无法安全重新打开，未登记此次结果。"),
    "file_identity_size_or_timestamp_changed"=>("file_identity_size_or_timestamp_changed","已观察文件的身份、大小或修改时间发生变化，请重新准备扫描。"),
    "file_dependency_bytes_changed"=>("file_dependency_bytes_changed","参与识别的文件内容已变化，未登记此次结果。"),
    "file_changed_during_assembly"=>("file_changed_during_assembly","扫描验证时文件发生变化，未登记此次结果。"),
    "file_changed_after_assembly"=>("file_changed_after_assembly","合并验证后文件发生变化，未登记此次结果。"),
    "observed_child_policy_changed"=>("observed_child_policy_changed","子目录当前不再符合原扫描范围的确认条件。"),
    "volume_instance_changed_during_assembly"=>("volume_instance_changed_during_assembly","扫描卷的实际实例已变化，未登记此次结果。"),
    "assembly_stop_requested"=>("assembly_stop_requested","验证提前停止，没有登记此次结果。"),
    "assembly_stop_or_budget"=>("assembly_stop_or_budget","验证停止或到达预算上限，没有登记此次结果。"),
    "assembly_observation_limit"=>("assembly_observation_limit","已达到验证对象数量上限，没有登记此次结果。"),
    "assembly_metadata_limit"=>("assembly_metadata_limit","本次验证的元数据达到预算上限。"),
    "file_dependency_unverifiable"=>("file_dependency_unverifiable","参与识别的文件内容无法安全验证。"),
    "file_metadata_unavailable"=>("file_metadata_unavailable","无法安全验证已观察文件的元数据。"),
    _ if attribution.is_some()=>("revalidation_detail_available","复核未完成，详细原因已记录；旧结果保持不变。"),
    _=>return None,
 };
 let main_message=if attribution.as_ref().is_some_and(|v|matches!(v["reason"].as_str(),Some("missing"|"permission_denied"|"read_or_metadata_unavailable"|"device_unavailable"|"unknown"|"link_or_reparse"|"wrong_object_type"))){
    "无法安全复核已观察对象，没有据此断言已替换。"
 }else{message};
 let mut public=json!({"reason":code,"message":main_message,"stage":stage,"complete":false});
 for key in ["chunk_revalidated_directories","chunk_assembly_file_checks"]{
     if let Some(count)=v["run"][key].as_u64(){public[key]=json!(count);}
 }
 if let Some(v)=attribution{public["attribution"]=v;}
 conf["segmented_progress"]["revalidation"]=public;
 Some(code)
}
fn scoped_boundary(v:&Value)->bool{
 v["run"]["status"]=="completed" && !usable(v) && v["observations"].as_array().is_some_and(|r|!r.is_empty()&&r.len()<=MAX_ASSEMBLED_ROWS)
 &&v["coverage"].as_array().is_some_and(|rows|rows.iter().any(|x|x["path"]=="."&&x["status"]=="completed")
 &&rows.iter().all(|x|x["status"]=="completed"||x["status"]=="depth_limited"&&x["reason"]=="configured_depth"
 ||x["status"]=="excluded"||x["status"]=="skipped"&&matches!(x["reason"].as_str(),Some("symlink_or_reparse"|"cross_mount_scope"))
 ||x["status"]=="failed"&&x["reason"]=="permission_denied"&&x["path"]!="."))
}
fn scoped_depth(v:&Value)->bool{
 scoped_boundary(v)&&v["coverage"].as_array().is_some_and(|rows|rows.iter().any(|x|x["status"]=="depth_limited"&&x["reason"]=="configured_depth"))
}
fn usable(v:&Value)->bool{
 v["run"]["status"]=="completed"&&v["observations"].as_array().is_some_and(|r| !r.is_empty()&&r.len()<=MAX_ASSEMBLED_ROWS)
  &&v["coverage"].as_array().is_some_and(|a| a.iter().any(|x|x["path"]=="."&&x["status"]=="completed")&&a.iter().all(|s|
     s["status"]=="completed" || s["status"]=="excluded"&&matches!(s["reason"].as_str(),
       Some("git_objects_not_traversed"|"dependency_or_build_boundary"|"protected_application_directory"))))
}
type EpochFact=(&'static str,&'static str);
fn epoch_gap(data:&Path,c:&Connection,row:&Value,expected:i64,private:&Value)->R<Option<EpochFact>>{
 if private["rule_build"]!=rule_build(){return Ok(Some(("rule_build_changed","当前识别规则和断点记录的版本不同，请重新开始扫描。")))}
 if !still_same(c,row)?{return Ok(Some(("saved_scope_changed","已保存的目录范围、深度或排除设置与断点不一致。")))}
 match pandian_scanner::observe_item_identity(&data.join(DB)){
   Some(id) if id!=private["catalog_identity"]=>return Ok(Some(("catalog_identity_changed","台账文件的物理身份已改变，不能沿用断点。"))),
   None=>return Ok(Some(("catalog_identity_unverified","无法核对台账文件的物理身份。"))),_=>{}
 }
 Ok(match guard_rules(c){
   Ok(rev) if rev!=expected=>Some(("catalog_revision_changed","台账在这段期间发生修改，请重新开始扫描。")),
   Err(_)=>Some(("catalog_rules_unverified","无法核对本轮所用的规则与台账状态。")),Ok(_)=>None})
}
fn mark_epoch(conf:&mut Value,stage:&str,fact:EpochFact){
 conf["segmented_progress"]["epoch_guard"]=json!({"reason":fact.0,"message":fact.1,"stage":stage,"complete":false});
}
fn valid_epoch(data:&Path,id:&str,rid:&str,row:&Value,expected:i64,anchor:&Anchor,private:&Value)->R<Option<EpochFact>>{
 let c=connection(data,false)?;
 if let Some(fact)=epoch_gap(data,&c,row,expected,private)?{return Ok(Some(fact))}
 if crate::scan_jobs::scope_plan_for_root(data,id,rid).is_err(){return Ok(Some(("scope_plan_unverified","已保存范围计划无法重新核对。")))}
 let Ok(a)=anchored(data,row)else{return Ok(Some(("scope_anchor_unverified","无法重新核验扫描范围和身份。")))};
 Ok(if a.identity!=anchor.identity{Some(("root_identity_changed","根目录物理身份在本段内已改变。"))}
 else if a.protected!=anchor.protected{Some(("protected_scope_changed","受保护的范围已变，不能用这一轮结果替换旧记录。"))}else{None})
}

#[cfg(test)]
mod revalidation_notice_tests{
 use super::*;
 #[test]fn resource_limits_do_not_masquerade_as_a_wall_timeout(){
   for code in ["checkpoint_shard_byte_limit","assembly_observation_limit","assembly_metadata_limit","file_dependency_unverifiable"]{
     let v=json!({"run":{"chunk_reason":code,"chunk_revalidation":{"reason":"validation_budget_exhausted"}}});
     assert!(!time_exhausted(Some(&v),true));
   }
   let v=json!({"run":{"chunk_reason":"assembly_stop_or_budget","chunk_revalidation":{"reason":"validation_budget_exhausted"}}});
   assert!(time_exhausted(Some(&v),false));
 }
 #[test]fn boundary_reason_classes_are_distinct_and_path_free(){
   let v=json!({"coverage":[{"status":"excluded","reason":"cross_mount_scope","path":"private"},
     {"status":"excluded","reason":"explicit_user_exclusion","path":"private"},{"status":"depth_limited","reason":"configured_depth","path":"private"},
     {"status":"skipped","reason":"symlink_or_reparse","path":"private"},{"status":"failed","reason":"permission_denied","path":"private"}]});
   assert_eq!(coverage_boundaries(Some(&v)),json!({"cross_mount":1,"explicit_exclusion":1,"configured_depth":1,"link_not_followed":1,"permission_denied":1}));
 }
 #[test]fn reason_requires_scanner_corroboration_and_never_contains_path(){
   let mut c=json!({"segmented_progress":{}});
   let raw=json!({"run":{"status":"limited","incomplete":true,"chunk_state":"gap","chunk_reason":"file_dependency_bytes_changed","chunk_assembly_file_checks":2},
    "coverage":[{"path":"NOT EXPORTED / relative","status":"partial","reason":"file_dependency_bytes_changed"}]});
   assert_eq!(retain_revalidation(&mut c,Some(&raw),"before_sources"),Some("file_dependency_bytes_changed"));
   let view=&c["segmented_progress"]["revalidation"];
   assert_eq!(view["complete"],false);
   assert_eq!(view["chunk_assembly_file_checks"],2);
   assert!(view.get("chunk_revalidated_directories").is_none());
   assert!(!view.to_string().contains("NOT EXPORTED"));
   let mut fake=raw;
   fake["coverage"][0]["reason"]=json!("file_changed_after_assembly");
   let mut fresh=json!({"segmented_progress":{}});
   assert_eq!(retain_revalidation(&mut fresh,Some(&fake),"after_sources"),None);
   assert!(fresh["segmented_progress"].get("revalidation").is_none());
 }
}

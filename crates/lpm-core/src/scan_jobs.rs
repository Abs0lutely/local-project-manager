//! Persisted multi-root scan control; separate proposed-task creation and explicit run.
//! Every selected root has its own staging/coverage session. Cancellation never deletes old results.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
const ROOT_MAX_ENTRIES: usize = 20_000;
const ROOT_MAX_MS: u64 = 15_000;
const BATCH_MAX_ENTRIES: usize = 80_000;

#[derive(Clone, Copy, Debug)]
pub(crate) struct FsBudget {
 pub requested_entries:usize, pub effective_entries:usize, pub max_ms:u64, pub batch_clamped:bool,
}
impl FsBudget {
 pub(crate) fn defaults()->Self{Self{requested_entries:ROOT_MAX_ENTRIES,effective_entries:ROOT_MAX_ENTRIES,max_ms:ROOT_MAX_MS,batch_clamped:false}}
 fn for_root(root:&Value,batch_remaining:usize,snapshot_remaining:usize)->R<Self>{
   let entry=stored_limit(root.get("max_entries"),ROOT_MAX_ENTRIES as u64)?;
   let duration=stored_limit(root.get("max_ms"),ROOT_MAX_MS)?;
   // Reserve one physical root directory observation in addition to enumerated children.
   let effective=(entry as usize).min(batch_remaining).min(snapshot_remaining.saturating_sub(1));
   Ok(Self{requested_entries:entry as usize,effective_entries:effective,max_ms:duration,batch_clamped:effective<(entry as usize)})
 }
 pub(crate) fn receipt(self, elapsed_ms:u64, why:Option<&str>)->Value{
   json!({"requested_max_entries":self.requested_entries,"effective_max_entries":self.effective_entries,
          "max_ms":self.max_ms,"elapsed_ms":elapsed_ms,"stop_reason":why,
          "batch_clamped":self.batch_clamped,"budget_scope":"filesystem_only",
          "time_enforcement":"cooperative_at_filesystem_checkpoints"})
 }
}
fn ask_limit(v:&Value, max:u64)->R<u64>{
 v.as_u64().filter(|n|*n>=1&&*n<=max).ok_or_else(||err("ERR_VALIDATION","扫描预算必须是范围内的正整数"))
}
fn stored_limit(v:Option<&Value>,max:u64)->R<u64>{
 v.map_or(Ok(max),|x|ask_limit(x,max).map_err(|_|err("ERR_DB_INCOMPATIBLE","已确认的扫描预算损坏，不会重置为默认")))
}
fn root_budgets(v:Option<&Value>, roots:&[Value])->R<BTreeMap<String,(u64,u64)>>{
 let mut out=BTreeMap::new();
 let Some(v)=v else{return Ok(out)};
 let values=v.as_array().filter(|a|a.len()<=roots.len()).ok_or_else(||err("ERR_VALIDATION","逐根扫描预算须为不多于所选根数量的数组"))?;
 for row in values{
   object(row,&["root_id","max_entries","max_ms"])?;
   let id=row["root_id"].as_str().filter(|id|roots.iter().any(|r|r.as_str()==Some(*id))).ok_or_else(||err("ERR_VALIDATION","预算仅可指定已选择的根"))?;
   if row.get("max_entries").is_none()&&row.get("max_ms").is_none(){return Err(err("ERR_VALIDATION","逐根预算至少指定一个上限"))}
   let entries=row.get("max_entries").map_or(Ok(ROOT_MAX_ENTRIES as u64),|x|ask_limit(x,ROOT_MAX_ENTRIES as u64))?;
   let ms=row.get("max_ms").map_or(Ok(ROOT_MAX_MS),|x|ask_limit(x,ROOT_MAX_MS))?;
   if out.insert(id.to_owned(),(entries,ms)).is_some(){return Err(err("ERR_VALIDATION","逐根预算编号重复"))}
 }
 Ok(out)
}
fn public_budget(selected:&[Value],batch:u64)->Value{
 json!({"batch_max_entries":batch,"batch_snapshot_max_rows":BATCH_MAX_ENTRIES,
        "root_defaults":{"max_entries":ROOT_MAX_ENTRIES,"max_ms":ROOT_MAX_MS},
        "roots":selected.iter().map(|r|json!({"root_id":r["id"],"max_entries":r["max_entries"].as_u64().unwrap_or(ROOT_MAX_ENTRIES as u64),"max_ms":r["max_ms"].as_u64().unwrap_or(ROOT_MAX_MS),"depth":r["depth"]})).collect::<Vec<_>>(),
        "budget_scope":"filesystem_only","provider_budgets":"separate","time_enforcement":"cooperative_at_filesystem_checkpoints"})
}
pub(super) const MARK:&str="pandian_multi_scope_scan_v1";
pub(super) fn object(p:&Value,keys:&[&str])->R<()>{if p.as_object().is_none_or(|v|v.keys().any(|k|!keys.contains(&k.as_str()))){return Err(err("ERR_VALIDATION","请求字段无效"))}Ok(())}
pub(super) fn task_id(p:&Value)->R<&str>{p["task_id"].as_str().filter(|s|s.len()==32&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(||err("ERR_VALIDATION","任务编号无效"))}
pub(super) fn fresh_id()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
pub(super) fn read(c:&Connection,id:&str)->R<(String,bool,i64,Value)>{
 let row:(String,bool,i64,String)=c.query_row("SELECT status,cancel_requested,progress_done,json_remove(checkpoint_json,'$.segmented_private') FROM tasks WHERE id=? AND task_type='scan'",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","扫描任务不存在"))?;
 let v:Value=serde_json::from_str(&row.3).map_err(|_|err("ERR_DB_INCOMPATIBLE","任务检查点损坏"))?;
 if v["kind"]!=MARK{return Err(err("ERR_VALIDATION","任务不属于本次多根扫描"))}
 Ok((row.0,row.1,row.2,v))
}
pub fn prepare(data:&Path,p:&Value)->R<Value>{
 object(p,&["root_ids","confirm","windows_installation_evidence","windows_start_menu","root_budgets","batch_max_entries","segmented","revalidation_max_ms","expected_revision","single_root"])?;
 let segmented=p.get("segmented").map_or(Some(false),Value::as_bool).ok_or_else(||err("ERR_VALIDATION","分段选项须为布尔值"))?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认范围后才准备扫描任务"))}
 let roots=p["root_ids"].as_array().filter(|v|!v.is_empty()&&v.len()<=24).ok_or_else(||err("ERR_VALIDATION","至少选择一个且最多24个根"))?;
 let single=p.get("single_root");
 let mut initial_depth=None;
 if let Some(intent)=single{
   object(intent,&["id","path","depth","effective_depth"])?;
   if let Some(value)=intent.get("effective_depth"){
      if !segmented{return Err(err("ERR_VALIDATION","本次深度仅适用于已明确选择的单根分段扫描"))}
      initial_depth=Some(crate::segmented_scan::requested_depth(value)?);
   }
   if roots.len()!=1||intent["id"]!=roots[0]||intent["path"].as_str().is_none_or(|v|v.is_empty())||intent["depth"].as_u64().is_none_or(|d|d>32)||p["expected_revision"].as_i64().is_none_or(|r|r<1){return Err(err("ERR_VALIDATION","单根意图必须确认唯一登记编号、精确路径、深度及实际台账修订号"))}
 }
 if segmented&&roots.len()!=1{return Err(err("ERR_VALIDATION","分段续扫本期每代只接受一个已登记的扫描根"))}
 #[cfg(not(any(target_os="linux",windows)))]
 if segmented{return Err(err("ERR_VALIDATION","本平台不支持分段扫描"))}
 let revalidation_max_ms=match p.get("revalidation_max_ms"){
   None=>None, Some(n) if segmented=>Some(ask_limit(n,crate::segmented_scan::MAX_REVALIDATION_MS)?),
   _=>return Err(err("ERR_VALIDATION","独立复核时间只适用于分段扫描")),
 };
 let caps=root_budgets(p.get("root_budgets"),roots)?;
 let batch_max=p.get("batch_max_entries").map_or(Ok(BATCH_MAX_ENTRIES as u64),|x|ask_limit(x,BATCH_MAX_ENTRIES as u64))?;
 let mut set=BTreeSet::new();let mut selected=vec![];
 let _metadata=crate::metadata_guard::acquire(data)?;
 let scoped=if single.is_some(){None}else{crate::scope_routes::plan_for_job(data)?};
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 crate::metadata_guard::reject_space(&t)?;
 let revision:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let rule_state=crate::rule_config::snapshot(&t)?.receipt;
 if segmented&&crate::rule_config::any_active(&rule_state){return Err(err("ERR_VALIDATION","已启用附加规则或个人配套建议时暂不支持分段；请选择普通扫描"))}
 if crate::rule_config::personal_active(&rule_state)&&roots.len()!=1{return Err(err("ERR_VALIDATION","已启用个人配套建议时仅支持普通单根扫描；禁用后可使用多根计划"))}
 let strict_revision=match p.get("expected_revision"){Some(v)=>{if v.as_i64()!=Some(revision){return Err(err("ERR_STALE_REVISION","所显示扫描范围已改变，请刷新后重新确认"))}true},None=>false};
 let active:i64=t.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','canceling') AND json_extract(checkpoint_json,'$.kind')=?",[MARK],|r|r.get(0))?;
 if active>0{return Err(err("ERR_VALIDATION","已有扫描任务，先结束或取消"))}
 for item in roots{
   let id=item.as_str().filter(|v|!v.is_empty()&&v.len()<=128).ok_or_else(||err("ERR_VALIDATION","根编号无效"))?;
   if !set.insert(id){return Err(err("ERR_VALIDATION","选择根重复"))}
   let (path,volume,depth,exclude,enabled):(String,Option<String>,u8,String,bool)=t.query_row("SELECT path,volume_id,max_depth,exclude_patterns_json,is_enabled FROM scan_roots WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","所选根不存在"))?;
   if !enabled||volume.is_none()||path.starts_with("pandian-local-anonymous://"){return Err(err("ERR_VALIDATION","所选根不是已登记本机范围"))}
   if let Some(intent)=single{if intent["path"]!=path||intent["depth"]!=depth{return Err(err("ERR_STALE_REVISION","单根选择的路径或深度已改变"))}}
   let scope_plan=if let Some(plan)=&scoped{
       let r=plan["ready"].as_array().and_then(|rows|rows.iter().find(|v|v["root"]["id"]==id)).ok_or_else(||err("ERR_VALIDATION","选择根不在当前已保存且可用的范围计划内"))?;
       r.clone()
   }else{Value::Null};
   let (entries,ms)=caps.get(id).copied().unwrap_or((ROOT_MAX_ENTRIES as u64,ROOT_MAX_MS));
   let mut row=json!({"id":id,"path":path,"volume":volume,"depth":depth,"exclude":exclude,"scope_plan":scope_plan,
      "max_entries":entries,"max_ms":ms});
   if single.is_some(){let actual=crate::scope_routes::single_for_job(data,&t,&row)?;row["scope_plan"]=actual["scope_plan"].clone();row["single_scope"]=actual;}
   selected.push(row);
 }
 let installation=p.get("windows_installation_evidence").map_or(Some(false),Value::as_bool).ok_or_else(||err("ERR_VALIDATION","安装来源选项无效"))?;
 let menu=p.get("windows_start_menu").map_or(Some(false),Value::as_bool).ok_or_else(||err("ERR_VALIDATION","快捷方式来源选项无效"))?;
 if menu&&!installation{return Err(err("ERR_VALIDATION","开始菜单来源需要启用Windows安装来源"))}
 // Partition overlapping selected roots lexically only after native scope anchors are established.
 // Parent cannot consume a selected child subtree; child retains its independent configured depth.
 let paths=selected.iter().map(|r|r["path"].as_str().unwrap_or("").trim_end_matches('/').to_owned()).collect::<Vec<_>>();
 for (i,parent) in paths.iter().enumerate(){
   let norm=|s:&str|{#[cfg(windows)]{s.to_lowercase()}#[cfg(not(windows))]{s.to_owned()}};
   let p=norm(parent);
   let mut nested=BTreeSet::new();
   for (j,child) in paths.iter().enumerate(){if i==j{continue}
      let c=norm(child);
      if c.strip_prefix(&p).is_some_and(|x|x.starts_with('/')){
        let components=parent.split('/').count();
        let rel=child.split('/').skip(components).collect::<Vec<_>>().join("/");
        if !rel.is_empty(){nested.insert(rel);}
      }
   }
   selected[i]["nested_exclusions"]=json!(nested);
 }
 let id=fresh_id()?;
 let budget=public_budget(&selected,batch_max);
 let mut config=json!({"kind":MARK,"rule_snapshot_v85":rule_state,"windows_installation_evidence":installation,"windows_start_menu":menu,"scope_revision":scoped.as_ref().map(|p|p["revision"].clone()),"confirmed_revision":revision,"strict_scope_revision":strict_revision,"selected":selected,"results":[],"active_root":null,"batch_max_entries":batch_max,"scan_budget":budget});
 if single.is_some(){config["explicit_single"]=json!(true);}
 if segmented{crate::segmented_scan::prepare_checkpoint(data,&t,&id,&selected[0],&mut config,revalidation_max_ms,initial_depth)?;}
 t.execute("INSERT INTO tasks(id,task_type,status,progress_done,progress_total,checkpoint_json,started_at) VALUES(?,'scan','queued',0,NULL,?,datetime('now'))",params![id,config.to_string()])?;
 t.commit()?;
 let mut prepared=json!({"task_id":id,"status":"queued","root_count":selected.len(),"confirmed_root_ids":selected.iter().map(|r|r["id"].clone()).collect::<Vec<_>>(),"confirmed_revision":revision,"scanned":false,"scan_budget":budget,"mode":if segmented{"segmented"}else{"ordinary"}});
 if single.is_some(){prepared["confirmed_single"]=single_receipt(&selected[0]);}
 if segmented{prepared["segmented_progress"]=config["segmented_progress"].clone();}
 Ok(prepared)
}
fn single_receipt(r:&Value)->Value{
 json!({"id":r["id"],"path":r["path"],"depth":r["depth"],"identity":r["single_scope"]["identity"],"bulk_revision":r["single_scope"]["bulk_revision"],"baseline_anchor":r["single_scope"]["baseline_anchor"],"bulk_configuration_changed":false})
}
fn explicit_unchanged(data:&Path,c:&Connection,r:&Value)->R<bool>{
 if r["single_scope"].is_null()||!still_same(c,r)?{return Ok(false)}
 let actual=crate::scope_routes::single_for_job(data,c,r)?;
 Ok(actual==r["single_scope"]&&actual["scope_plan"]==r["scope_plan"])
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 object(p,&["task_id"])?;let c=connection(data,false)?;let id=task_id(p)?;let (state,cancel,done,v)=read(&c,id)?;
 let selected=v["selected"].as_array().map_or(0,Vec::len);
 let completed=v["results"].as_array().map_or(0,Vec::len);
 let fully_covered=selected>0&&completed==selected&&v["results"].as_array().is_some_and(|r|r.iter().all(|x|x["status"]=="completed"&&x["coverage_complete"]==true&&x["staging"]["baseline_advanced"]==true));
 let outcome=match state.as_str(){"completed" if fully_covered=>"complete","completed"=>"completed_with_gaps","failed"=>"failed_with_possible_results","canceled"=>"canceled",_=>"in_progress"};
 let mut out=json!({"task_id":id,"status":state,"result_state":outcome,"coverage_complete":fully_covered,"cancel_requested":cancel,"entries_enumerated":done,"total_entries":null,"root_count":selected,"confirmed_root_ids":v["selected"].as_array().into_iter().flatten().map(|r|r["id"].clone()).collect::<Vec<_>>(),"confirmed_revision":v["confirmed_revision"],"active_root":v["active_root"],"phase":v["phase"],"scan_budget":v["scan_budget"],"batch_entries_enumerated":v["batch_entries_enumerated"],"batch_observation_rows_retained":v["batch_observation_rows_retained"],"results":v["results"]});
 if v["explicit_single"]==true{if let Some(r)=v["selected"].as_array().filter(|v|v.len()==1).and_then(|v|v.first()){out["confirmed_single"]=single_receipt(r);}}
 if v["mode"]=="segmented"{crate::segmented_scan::present(&mut out,&state,&v);}
 Ok(out)
}
pub fn cancel(data:&Path,p:&Value)->R<Value>{
 object(p,&["task_id"])?;let id=task_id(p)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,_,done,request_view)=read(&t,id)?;
 if request_view["mode"]=="segmented"{return crate::segmented_scan::cancel_segment(t,data,p,&state,id);}
 let at=if state=="running"&&request_view["phase"]=="filesystem"&&request_view["active_root"].is_string(){Some(json!({"root_id":request_view["active_root"],"last_committed_checkpoint":done,"semantics":"lower_bound_not_exact_count_when_clicked"}))}else{None};
 if state=="queued"{t.execute("UPDATE tasks SET cancel_requested=1,status='canceled',finished_at=datetime('now') WHERE id=?",[id])?;}
 else if state=="running"||state=="canceling"{t.execute("UPDATE tasks SET cancel_requested=1,status='canceling' WHERE id=?",[id])?;}
 t.commit()?;let mut v=status(data,p)?;v["request_checkpoint"]=json!(at);v["accepted_transition"]=json!(match state.as_str(){"queued"=>"canceled","running"|"canceling"=>"canceling",_=>"already_finished"});Ok(v)
}
pub(crate) fn observe(data:&Path,task:&str,n:usize,open:&mut pandian_m1_session_evidence::scan_profile::Accumulator,checkpoint:&mut pandian_m1_session_evidence::scan_profile::Accumulator)->R<bool>{
 let c=open.measure(||connection(data,true))?;
 checkpoint.measure(||{
 c.execute("UPDATE tasks SET progress_done=? WHERE id=? AND status='running' AND cancel_requested=0",params![n,task])?;
 let (state,cancel,_,_)=read(&c,task)?;Ok(cancel||state!="running")
 })
}
pub(super) fn still_same(c:&Connection,r:&Value)->R<bool>{
 let current:Option<(String,Option<String>,u8,String,bool)>=c.query_row("SELECT path,volume_id,max_depth,exclude_patterns_json,is_enabled FROM scan_roots WHERE id=?",[r["id"].as_str().unwrap_or("")],|v|Ok((v.get(0)?,v.get(1)?,v.get(2)?,v.get(3)?,v.get(4)?))).optional()?;
 Ok(current.is_some_and(|(p,v,d,e,on)|on&&json!(p)==r["path"]&&json!(v)==r["volume"]&&json!(d)==r["depth"]&&json!(e)==r["exclude"]))
}
pub fn run(data:&Path,p:&Value)->R<Value>{
 use pandian_m1_session_evidence::scan_profile::Span;
 let profile_total=Span::start();
 object(p,&["task_id"])?;let id=task_id(p)?;
 let _metadata=crate::metadata_guard::acquire(data)?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 crate::metadata_guard::reject_space(&t)?;
 let (state,cancel,_,mut config)=read(&t,id)?;
 if config["mode"]=="segmented"{return Err(err("ERR_VALIDATION","分段任务使用 discovery step，不会按普通扫描重新开始"))}
 if state=="canceled"||cancel{return Err(err("ERR_VALIDATION","任务已取消"))}
 if state!="queued"{return Err(err("ERR_VALIDATION","任务已在执行或结束"))}
 let selected=config["selected"].as_array().cloned().ok_or_else(||err("ERR_DB_INCOMPATIBLE","任务范围损坏"))?;
 let actual=crate::rule_config::snapshot(&t).map(|s|s.receipt);
 if actual.as_ref().map_or(true,|a|!matched_rules(&config,a)){
   config["phase"]=json!("finished");config["active_root"]=Value::Null;
   config["results"]=json!(selected.iter().map(|r|json!({"root_id":r["id"],"status":"not_observed","reason":"rule_snapshot_invalid_or_changed"})).collect::<Vec<_>>());
   t.execute("UPDATE tasks SET status='failed',checkpoint_json=?,progress_done=0,finished_at=datetime('now') WHERE id=?",params![config.to_string(),id])?;t.commit()?;
   return Err(err("ERR_STALE_REVISION","扫描规则已改变或无效；未枚举任何目录"))
 }
 // A desktop confirmation binds exact IDs and the catalog revision before any
 // filesystem observation. A stale prepared task ends without enumerating a root.
 if config["strict_scope_revision"]==true{
   let revision:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
   if config["confirmed_revision"].as_i64()!=Some(revision){
     config["phase"]=json!("finished");config["results"]=json!(selected.iter().map(|r|json!({"root_id":r["id"],"status":"not_observed","reason":"scope_changed_since_confirmation"})).collect::<Vec<_>>());
     config["active_root"]=Value::Null;
     t.execute("UPDATE tasks SET status='failed',checkpoint_json=?,progress_done=0,finished_at=datetime('now') WHERE id=?",[config.to_string(),id.to_owned()])?;
     t.commit()?;
     return Err(err("ERR_STALE_REVISION","确认后扫描范围或台账已变化；未读取任何目录"));
   }
 }
 if config["explicit_single"]==true&&(selected.len()!=1||!explicit_unchanged(data,&t,&selected[0]).unwrap_or(false)){
   config["phase"]=json!("finished");config["active_root"]=Value::Null;
   config["results"]=json!(selected.iter().map(|r|json!({"root_id":r["id"],"status":"not_observed","reason":"explicit_single_anchor_changed"})).collect::<Vec<_>>());
   t.execute("UPDATE tasks SET status='failed',checkpoint_json=?,progress_done=0,finished_at=datetime('now') WHERE id=?",params![config.to_string(),id.to_owned()])?;t.commit()?;
   return Err(err("ERR_STALE_REVISION","明确选择的单根物理身份/保护范围已改变；未读取任何目录"))
 }
 let batch_max=stored_limit(config.get("batch_max_entries"),BATCH_MAX_ENTRIES as u64)? as usize;
 for root in &selected{FsBudget::for_root(root,batch_max,BATCH_MAX_ENTRIES)?;}
 config["scan_budget"]=public_budget(&selected,batch_max as u64);
 t.execute("UPDATE tasks SET status='running' WHERE id=?",[id])?;t.commit()?;drop(c);
 let mut result=vec![];let mut final_state="completed";
 let mut observations=vec![];let mut total_rows=0usize;let mut batch_entries=0usize;let mut initial=None;
 // Phase one: acquire bounded pinned FS observations only. No Windows evidence provider and no baseline publication.
 for root in selected{
   let rid=root["id"].as_str().ok_or_else(||err("ERR_DB_INCOMPATIBLE","任务根编号损坏"))?;
   let c=connection(data,true)?;let (state,cancel,_,_)=read(&c,id)?;
   if cancel||state!="running"{final_state="canceled";break}
   if !still_same(&c,&root)?{
     result.push(json!({"root_id":rid,"status":"failed","reason":"scope_changed_since_confirmation"}));
     final_state="failed";continue
   }
   let cap=FsBudget::for_root(&root,batch_max.saturating_sub(batch_entries),BATCH_MAX_ENTRIES.saturating_sub(total_rows))?;
   if cap.effective_entries==0{
     let reason=if batch_entries>=batch_max{"batch_entry_budget_not_observed"}else{"batch_snapshot_budget_not_observed"};
     result.push(json!({"root_id":rid,"status":"not_observed","reason":reason,"filesystem_budget":cap.receipt(0,Some(reason))}));continue
   }
   config["active_root"]=json!(rid);config["results"]=json!(result);config["phase"]=json!("filesystem");
   config["batch_entries_enumerated"]=json!(batch_entries);config["batch_observation_rows_retained"]=json!(total_rows);
   c.execute("UPDATE tasks SET checkpoint_json=?,progress_done=0 WHERE id=?",params![config.to_string(),id])?;
   drop(c);
   let profile_fs=Span::start();
   let observed=crate::discovery::observe_root(data,&json!({"root_id":rid,"confirm":true}),Some(id),cap);
   profile_fs.finish("observe_root_inclusive",observed.as_ref().ok().and_then(|o|o.snapshot["run"]["entries_enumerated"].as_u64()).unwrap_or(0) as usize);
   match observed{
     Ok(mut o)=>{
       let entries=o.snapshot["run"]["entries_enumerated"].as_u64()
         .and_then(|n|usize::try_from(n).ok()).ok_or_else(||err("ERR_DB_INCOMPATIBLE","扫描计数不可验证"))?;
       let rows=o.snapshot["observations"].as_array().map_or(0,Vec::len);
       if entries>cap.effective_entries||total_rows.saturating_add(rows)>BATCH_MAX_ENTRIES{
         // Never publish an unexpectedly oversized observation or let a later root scan
         // against a confused accounting state. Scope completion/baseline remains unproven.
         result.push(json!({"root_id":rid,"status":"failed","reason":"filesystem_budget_accounting_mismatch",
           "filesystem_budget":cap.receipt(0,Some("filesystem_budget_accounting_mismatch"))}));
         final_state="failed";break
       }
       batch_entries+=entries;
       if o.snapshot["run"]["filesystem_budget"].is_null(){
         o.snapshot["run"]["filesystem_budget"]=cap.receipt(0,Some("filesystem_not_observed"));
       }
       if initial.is_some_and(|rev|rev!=o.revision){result.push(json!({"root_id":rid,"status":"failed","reason":"catalog_changed_during_observation"}));final_state="failed";break}
       initial=Some(o.revision);
       total_rows+=rows;
       let canceled=o.status=="canceled";observations.push(o);if canceled{final_state="canceled";break}
     },
     Err(e)=>{result.push(json!({"root_id":rid,"status":"failed","reason":e.code}));final_state="failed";continue}
   }
 }
 let c=connection(data,true)?;let (state,cancel,_,_)=read(&c,id)?;
 let canceled=cancel||state=="canceling"||final_state=="canceled";
 config["active_root"]=Value::Null;config["phase"]=json!("shared_evidence");
 config["batch_entries_enumerated"]=json!(batch_entries);config["batch_observation_rows_retained"]=json!(total_rows);
 c.execute("UPDATE tasks SET checkpoint_json=? WHERE id=?",params![config.to_string(),id])?;drop(c);
 // Phase two: one scoped registry/menu inventory shared by all successful filesystem snapshots.
 let options=evidence_options(data,id)?;
 let profile_fusion=Span::start();
 let fusion=crate::discovery::fuse_batch(data,id,&observations,options,canceled);
 profile_fusion.finish("batch_fusion_inclusive",fusion.len());
 let mut by_root:std::collections::BTreeMap<_,_>=fusion.into_iter().map(|(id,a,b,c)|(id,(a,b,c))).collect();
 let mut expected=initial.unwrap_or(0);
 // Phase three: publish each root in its own formal session. If global revision changed externally, all remaining roots fail closed.
 for obs in observations{
    let rid=obs.rid.clone();
    let Some((recognition,sources,policy))=by_root.remove(&rid)else{
       result.push(json!({"root_id":rid,"status":"failed","reason":"shared_fusion_missing"}));final_state="failed";continue
    };
    let profile_publish=Span::start();
    let published=crate::discovery::publish_observed(data,obs,Some(id),expected,recognition,sources,policy);
    profile_publish.finish("root_publish_inclusive",if published.is_ok(){1}else{0});
    match published{
     Ok(v)=>{expected=v["staging"]["global_revision"].as_i64().unwrap_or(expected+1);if v["status"]=="canceled"{final_state="canceled"}result.push(v);}
     Err(e)=>{result.push(json!({"root_id":rid,"status":"failed","reason":e.code}));if final_state!="canceled"{final_state="failed"}if e.code=="ERR_STALE_REVISION"{break}}
    }
    config["results"]=json!(result);config["phase"]=json!("publishing");
    connection(data,true)?.execute("UPDATE tasks SET checkpoint_json=? WHERE id=?",params![config.to_string(),id])?;
 }
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (_,cancel,_,_)=read(&t,id)?;if cancel{final_state="canceled"}
 let finished:std::collections::BTreeSet<_>=result.iter().filter_map(|r|r["root_id"].as_str().map(str::to_owned)).collect();
 for r in config["selected"].as_array().into_iter().flatten(){
   if let Some(rid)=r["id"].as_str(){if !finished.contains(rid){result.push(json!({"root_id":rid,"status":"not_observed","reason":"not_reached_before_task_end"}));}}
 }
 config["results"]=json!(result);config["active_root"]=Value::Null;config["phase"]=json!("finished");
 // At a terminal task the actual scanner receipt, not the earlier
 // 64-entry polling checkpoint, is the authoritative final progress. Keep
 // any previously observed checkpoint if a later failed scope produced
 // no snapshot; do not invent an estimate or total.
 t.execute("UPDATE tasks SET status=?,checkpoint_json=?,progress_done=max(progress_done,?),finished_at=datetime('now') WHERE id=?",params![final_state,config.to_string(),batch_entries,id])?;t.commit()?;
 let final_receipt=status(data,p);
 profile_total.finish("batch_run_inclusive",batch_entries);
 final_receipt
}

pub(crate) fn scope_plan_for_root(data:&Path,task:&str,root:&str)->R<Option<Value>>{
 let c=connection(data,false)?;let (_,_,_,config)=read(&c,task)?;
 let planned=config["selected"].as_array().and_then(|rows|rows.iter().find(|v|v["id"]==root)).ok_or_else(||err("ERR_VALIDATION","根不属于已确认任务"))?;
 if !still_same(&c,planned)?{return Err(err("ERR_STALE_REVISION","已确认扫描根信息变化"))}
 if config["explicit_single"]==true{
   if config["selected"].as_array().map_or(0,Vec::len)!=1||!explicit_unchanged(data,&c,planned)?{return Err(err("ERR_STALE_REVISION","独立单根的物理身份或保护范围变化"))}
   return Ok((!planned["scope_plan"].is_null()).then(||planned["scope_plan"].clone()))
 }
 if planned["scope_plan"].is_null(){
   if config["strict_scope_revision"]==true&&crate::scope_routes::plan_for_job(data)?.is_some(){return Err(err("ERR_STALE_REVISION","确认后扫描范围配置已变化"))}
   return Ok(None)
 }
 let plan=crate::scope_routes::plan_for_job(data)?.ok_or_else(||err("ERR_STALE_REVISION","范围计划已改变"))?;
 if plan["revision"]!=config["scope_revision"]||!plan["ready"].as_array().is_some_and(|rows|rows.contains(&planned["scope_plan"])){return Err(err("ERR_STALE_REVISION","范围身份、保护项或选择已变化"))}
 Ok(Some(planned["scope_plan"].clone()))
}

pub(crate) fn explicit_chain(data:&Path,task:&str,root:&str)->R<Option<Vec<Value>>>{
 let c=connection(data,false)?;let (_,_,_,config)=read(&c,task)?;
 if config["explicit_single"]!=true{return Ok(None)}
 let r=config["selected"].as_array().filter(|rows|rows.len()==1).and_then(|v|v.first()).filter(|r|r["id"]==root).ok_or_else(||err("ERR_VALIDATION","明确单根任务编号不符"))?;
 if r["scope_plan"].is_null(){return r["single_scope"]["chain"].as_array().cloned().map(Some).ok_or_else(||err("ERR_DB_INCOMPATIBLE","单根绑定的物理链缺失"))}
 Ok(None)
}
pub(crate) fn assert_observed_root(data:&Path,task:&str,rid:&str,path:&str,volume:&str,depth:u8,excluded:&str)->R<()>{
 let c=connection(data,false)?;let(_,_,_,cfg)=read(&c,task)?;
 let r=cfg["selected"].as_array().and_then(|v|v.iter().find(|r|r["id"]==rid)).ok_or_else(||err("ERR_VALIDATION","扫描根不属于确认任务"))?;
 if r["path"]!=path||r["volume"]!=volume||r["depth"]!=depth||r["exclude"]!=excluded{return Err(err("ERR_STALE_REVISION","实际读取路径与确认范围不一致"))}
 Ok(())
}
pub(crate) fn evidence_options(data:&Path,job:&str)->R<pandian_m1_session_evidence::Includes>{
 let c=connection(data,false)?;let(_,_,_,p)=read(&c,job)?;
 Ok(pandian_m1_session_evidence::Includes{windows_installation_evidence:p["windows_installation_evidence"]==true,windows_start_menu:p["windows_start_menu"]==true})
}

pub(crate) fn nested_exclusions(data:&Path,task:&str,root:&str)->R<BTreeSet<String>>{
 let c=connection(data,false)?;let(_,_,_,config)=read(&c,task)?;
 let row=config["selected"].as_array().and_then(|rows|rows.iter().find(|v|v["id"]==root)).ok_or_else(||err("ERR_VALIDATION","根不在任务中"))?;
 serde_json::from_value(row["nested_exclusions"].clone()).map_err(|_|err("ERR_DB_INCOMPATIBLE","任务范围分区损坏"))
}

pub(crate) fn cancel_status_scalar(c:&Connection,task:&str)->R<bool>{
 let (state,cancel):(String,bool)=c.query_row("SELECT status,cancel_requested FROM tasks WHERE id=?1 AND task_type='scan'",
    [task],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","扫描任务不存在"))?;
 Ok(cancel||state!="running")
}
pub(crate) fn cancel_requested(data:&Path,task:&str)->R<bool>{
 let c=connection(data,false)?;cancel_status_scalar(&c,task)
}

#[cfg(test)]
mod budget_tests{
 use super::*;
 #[test]fn structured_limits_are_local_to_selected_roots(){
   let roots=vec![json!("r-a"),json!("r-b")];
   let spec=json!([{"root_id":"r-a","max_entries":2500,"max_ms":4000},{"root_id":"r-b","max_ms":9500}]);
   let caps=root_budgets(Some(&spec),&roots).unwrap();
   assert_eq!(caps["r-a"],(2500,4000));
   assert_eq!(caps["r-b"],(20_000,9500));
   assert!(root_budgets(None,&roots).unwrap().is_empty());
   for bad in [json!(null),json!({}),json!([{"root_id":"r-a"}]),json!([{"root_id":"r-x","max_ms":1}]),
       json!([{"root_id":"r-a","max_ms":0}]),json!([{"root_id":"r-a","max_ms":15001}]),
       json!([{"root_id":"r-a","max_entries":20001}]),json!([{"root_id":"r-a","max_entries":"4"}]),
       json!([{"root_id":"r-a","max_entries":5.0}]),json!([{"root_id":"r-a","max_entries":null}]),
       json!([{"root_id":"r-a","max_ms":30,"max_depth":32}]),
       json!([{"root_id":"r-a","max_entries":4},{"root_id":"r-a","max_ms":4000}])]{
     assert!(root_budgets(Some(&bad),&roots).is_err(),"{bad}");
   }
   assert_eq!(ask_limit(&json!(80000),80000).unwrap(),80000);
   assert!(ask_limit(&json!(80001),80000).is_err());
   assert!(ask_limit(&json!(0),80000).is_err());
 }
 #[test]fn confirmed_limits_respect_entry_and_snapshot_remainder(){
   let r=json!({"max_entries":2500,"max_ms":4000});
   let a=FsBudget::for_root(&r,80_000,80_000).unwrap();
   assert_eq!(a.effective_entries,2500);assert!(!a.batch_clamped);
   assert_eq!(FsBudget::for_root(&r,5,80_000).unwrap().effective_entries,5);
   assert_eq!(FsBudget::for_root(&r,80_000,3).unwrap().effective_entries,2);
   assert_eq!(FsBudget::for_root(&r,80_000,1).unwrap().effective_entries,0);
   assert_eq!(a.receipt(4001,Some("root_time_budget_reached"))["stop_reason"],"root_time_budget_reached");
   assert!(FsBudget::for_root(&json!({"max_ms":0}),80_000,80_000).is_err());
   assert_eq!(FsBudget::for_root(&json!({}),80_000,80_000).unwrap().effective_entries,20_000);
 }
}

fn matched_rules(config:&Value,actual:&Value)->bool{
 let saved=&config["rule_snapshot_v85"];if saved.is_null(){!crate::rule_config::any_active(actual)}else{saved==actual}
}
pub(crate) fn assert_rules(c:&Connection,task:&str,actual:&Value)->R<()>{
 let(_,_,_,config)=read(c,task)?;
 if !matched_rules(&config,actual){return Err(err("ERR_STALE_REVISION","已确认的扫描规则集合发生变化"))}Ok(())
}

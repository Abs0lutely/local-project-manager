//! V95 bounded foreground supervision. OS mock only through Rust tests.
use super::*;
const MAX_WAIT_MS:u32=30_000;
fn unavailable(msg:&str)->CoreError{err("ERR_RUNTIME_POLICY_UNAVAILABLE",msg)}
pub(super)fn active(c:&Connection,id:&str)->R<()>{
 if c.query_row("SELECT EXISTS(SELECT 1 FROM runtime_instances WHERE entrypoint_id=? AND (status NOT IN('exited','failed') OR ended_at IS NULL OR EXISTS(SELECT 1 FROM operation_journal j WHERE j.id=runtime_instances.id AND j.operation_type='runtime.start' AND CASE WHEN json_valid(j.detail_json) THEN json_extract(j.detail_json,'$.recovery.root_exit_only')=1 ELSE 0 END)))",[id],|r|r.get::<_,bool>(0))?{
  return Err(err("ERR_RUNTIME_ACTIVE_OR_UNVERIFIED","此入口已有活跃或未核实的运行记录；本阶段不可重连或重复启动，也不会停止外部进程。"))
 }Ok(())
}
fn effective_plan(c:&Connection,data:&Path,id:&str,p:&Value)->R<Value>{
 let plan=checked(c,data,id)?;
 if !p["override_args"].is_null(){return Err(unavailable("不支持任意参数覆盖。"))}
 if p["override_port"].is_null(){Ok(plan)}else{super::ports::changed_plan(&plan,&p["override_port"],true)}
}
fn scoped_plan(c:&Connection,data:&Path,p:&Value)->R<(i64,Value)>{
 let id=resolve(c,token(&p["entrypoint_id"])?)?;let plan=effective_plan(c,data,&id,p)?;let r=rev(c)?;
 if plan["exit_policy"]!="stop_on_exit"{return Err(unavailable("当前仅支持明确审核为随监管结束的最长30秒前台任务。原退出策略不变；未启动。"))}
 
 if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}active(c,&id)?;Ok((r,plan))
}
fn receipt(r:i64,plan:&Value)->String{hash(&json!(["runtime_start_v95",r,plan,"creation_time_job_list",MAX_WAIT_MS,"systemroot_windir_only_no_inherited_path"]))}
pub(super)fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["entrypoint_id","expected_revision","override_port"])?;let mut c=connection(data,false)?;current(&c)?;let tx=c.transaction_with_behavior(TransactionBehavior::Deferred)?;
 let(r,plan)=scoped_plan(&tx,data,p)?;let port_check=super::ports::probe(&plan)?;
 let digest=if port_check["can_attempt"]==true||!cfg!(windows){json!(receipt(r,&plan))}else{Value::Null};
 Ok(json!({"revision":r,"digest":digest,"plan":plan,"port_check":port_check,"will_launch":false,"supported_platform":cfg!(windows),"max_wait_ms":MAX_WAIT_MS,"mode":"bounded_foreground","process_environment":"SystemRoot / WINDIR only; no inherited PATH or credentials","stdout_capture":false,"job_cleanup_on_root_exit_or_timeout":true}))
}
#[derive(Clone,Debug)]struct Birth{pid:u32,ticks:u64,digest:String}
#[derive(Clone,Debug)]struct End{exit_code:Option<u32>,timed_out:bool,cleanup_verified:bool}
trait Child{fn birth(&self)->Birth;fn resume(&mut self)->R<()>;fn wait(&mut self)->R<End>;fn abort(&mut self)->bool;}
trait ProcessPort{type Owned:Child;fn probe(&self,plan:&Value)->R<()>{if plan["port_binding"].is_null(){Ok(())}else{Err(err("ERR_PORT_BIND_UNVERIFIED","当前监管适配器未提供可信端口探测。"))}}fn prepare(&self,plan:&Value,recheck:impl FnOnce()->R<()>)->R<Self::Owned>;}
fn ensure_receipt(c:&Connection,data:&Path,p:&Value)->R<(i64,Value)>{
 let id=resolve(c,token(&p["entrypoint_id"])?)?;let _=checked(c,data,&id)?;
 if p["confirm"]!=true||p["wait"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先查看本次实际启动配置，再明确确认最长30秒前台监管；不会启动。"))}
 let(r,plan)=scoped_plan(c,data,p)?;if p["digest"]!=receipt(r,&plan){return Err(stale())}Ok((r,plan))
}
fn start_record(c:&Connection,plan:&Value,b:&Birth,r:i64,actor:ActorKind)->R<(String,String)>{
 if b.pid==0||b.ticks==0||b.ticks>i64::MAX as u64||b.digest.len()!=64||!b.digest.bytes().all(|x|x.is_ascii_hexdigit())||b.digest.bytes().all(|x|x==b'0'){return Err(err("ERR_RUNTIME_SUPERVISION","进程指纹不完整；拒绝执行。"))}
 let id=migration::fresh_id()?;let log=migration::fresh_id()?;let eid=plan["entrypoint_id"].as_str().ok_or_else(bad)?;let dep=plan["deployment_id"].as_str().ok_or_else(bad)?;
 c.execute("INSERT INTO runtime_instances(id,entrypoint_id,pid,process_start_time,cmdline_fingerprint,status,started_at) VALUES(?,?,?,?,?,'starting',datetime('now'))",params![id,eid,b.pid,b.ticks as i64,b.digest])?;
 c.execute("INSERT INTO launch_logs(id,instance_id,entrypoint_id,deployment_id,started_at) VALUES(?,?,?,?,datetime('now'))",params![log,id,eid,dep])?;
 c.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'runtime.start',1,'in_progress',?,datetime('now'),datetime('now'))",params![id,json!({"actor":actor.as_str(),"instance_id":id,"entrypoint_id":eid,"stage":"owned_suspended_recorded","pid":b.pid,"start_ticks":b.ticks,"commandline_sha256":b.digest,"mode":"bounded_foreground","supervisor_guard":"catalog_runtime_guard_v1","requested_port":plan["port_binding"]["port"],"temporary_port_override":plan["port_override"],"start_receipt_digest":receipt(r,plan),"max_wait_ms":MAX_WAIT_MS,"exit_policy":plan["exit_policy"]}).to_string()])?;
 let next=r.checked_add(1).ok_or_else(bad)?;if c.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1 AND global_revision=?",params![next,r])?!=1{return Err(stale())}Ok((id,log))
}
fn finish(c:&mut Connection,id:&str,log:&str,b:&Birth,status:&str,end:&End,note:&str)->R<()>{
 let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if tx.execute("UPDATE runtime_instances SET status=?,exit_code=?,ended_at=CASE WHEN ? THEN datetime('now') ELSE NULL END WHERE id=? AND pid=? AND process_start_time=? AND cmdline_fingerprint=? AND status IN('starting','running_task')",params![status,end.exit_code,end.cleanup_verified,id,b.pid,b.ticks as i64,b.digest])?!=1{return Err(stale())}
 if tx.execute("UPDATE launch_logs SET exit_code=?,error_summary=?,ended_at=datetime('now') WHERE id=? AND instance_id=?",params![end.exit_code,note,log,id])?!=1{return Err(stale())}
 let raw:String=tx.query_row("SELECT detail_json FROM operation_journal WHERE id=? AND operation_type='runtime.start' AND status='in_progress'",[id],|r|r.get(0))?;
 let mut detail=json_field(raw)?;if detail["instance_id"]!=id||detail["commandline_sha256"]!=b.digest{return Err(stale())}
 for(k,v)in json!({"stage":status,"pid":b.pid,"start_ticks":b.ticks,"exit_code":end.exit_code,"timed_out":end.timed_out,"cleanup_verified":end.cleanup_verified,"error_summary":note}).as_object().ok_or_else(bad)?{detail[k]=v.clone();}
 if tx.execute("UPDATE operation_journal SET status=?,detail_json=?,updated_at=datetime('now') WHERE id=? AND operation_type='runtime.start' AND status='in_progress'",params![if status=="exited"{"completed"}else{"failed"},detail.to_string(),id])?!=1{return Err(stale())}tx.commit()?;Ok(())
}
fn execute<P:ProcessPort>(data:&Path,p:&Value,actor:ActorKind,port:&P)->R<Value>{
 let mut c=connection(data,true)?;current(&c)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let(r,plan)=ensure_receipt(&tx,data,p)?;let eid=plan["entrypoint_id"].as_str().ok_or_else(bad)?;
 port.probe(&plan)?;let mut child=port.prepare(&plan,||{if effective_plan(&tx,data,eid,p)?!=plan||rev(&tx)?!=r{return Err(stale())}Ok(())})?;
 let birth=child.birth();let(id,log)=match start_record(&tx,&plan,&birth,r,actor){Ok(v)=>v,Err(e)=>{let cleanup=child.abort();return Err(err(e.code,&format!("正式启动记录未提交，未恢复进程；本轮自有清理{}。",if cleanup{"已核实"}else{"未能完整核实"})))}};
 if let Err(e)=tx.commit(){let cleanup=child.abort();let e:CoreError=e.into();return Err(err(e.code,&format!("正式启动事务提交失败，未恢复进程；本轮自有清理{}。",if cleanup{"已核实"}else{"未能完整核实"})))}
 // The native pins stay held. Recheck review after commit, then resume within
 // short transaction. DB/process effects are not globally atomic.
 let begin=(||->R<()>{let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
  if rev(&t)?!=r+1||effective_plan(&t,data,eid,p)?!=plan{return Err(stale())}
  port.probe(&plan)?;child.resume()?;if t.execute("UPDATE runtime_instances SET status='running_task' WHERE id=? AND status='starting'",[&id])?!=1{return Err(stale())}t.commit()?;Ok(())})();
 if let Err(e)=begin{let end=End{exit_code:None,timed_out:false,cleanup_verified:child.abort()};
  let note=if e.code=="ERR_PORT_CONFLICT"||e.code=="ERR_PORT_BIND_UNVERIFIED"{e.message.as_str()}else{"监管启动/复核失败；已请求仅清理本次自有任务。"};finish(&mut c,&id,&log,&birth,"failed",&end,note)?;
  return Err(err(if e.code=="ERR_PORT_CONFLICT"||e.code=="ERR_PORT_BIND_UNVERIFIED"{e.code}else{"ERR_RUNTIME_SUPERVISION"},&format!("{}；{}",if e.code=="ERR_PORT_CONFLICT"||e.code=="ERR_PORT_BIND_UNVERIFIED"{e.message.as_str()}else{"运行未完成"},if end.cleanup_verified{"已核实本轮自有监管进程已清理"}else{"自有Job清理未能完整核实，需重新核对"})))}
 let end=match child.wait(){Ok(x)=>x,Err(_)=>End{exit_code:None,timed_out:false,cleanup_verified:child.abort()}};
 let(status,note)=if !end.cleanup_verified{("failed","自有Job清理未完整核实")}else if end.timed_out{("failed","达到30秒前台监管上限，已清理本次自有Job")}else if end.exit_code==Some(0){("exited","")}else if end.exit_code.is_some(){("failed","程序返回非零退出码")}else{("failed","真实进程退出状态不可得")};
 finish(&mut c,&id,&log,&birth,status,&end,note)?;
 Ok(json!({"instance_id":id,"entrypoint_id":eid,"launched":true,"status":status,"exit_code":end.exit_code,"timed_out":end.timed_out,"cleanup_verified":end.cleanup_verified,"error_summary":note,"runtime_verified":false,"stdout_capture":false}))
}
pub(super)fn start(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 keys(p,&["entrypoint_id","override_port","override_args","wait","expected_revision","digest","confirm"])?;
 let c=connection(data,false)?;current(&c)?;let id=resolve(&c,token(&p["entrypoint_id"])?)?;let plan=checked(&c,data,&id)?;
 if !p["override_args"].is_null()||plan["exit_policy"]!="stop_on_exit"{return Err(unavailable("此阶段仅支持已明确审核的随监管结束策略和已核对的端口槽位，不支持任意参数覆盖。未启动。"))}
 let (r,_)=ensure_receipt(&c,data,p)?;drop(c);
 #[cfg(windows)]{
  // Dedicated physical DB lease is held continuously through recovery,
  // creation, durable receipt, resume, wait, cleanup and final transaction.
  let guard=lpm_os_win::try_runtime_guard(data).map_err(|_|err("ERR_RUNTIME_ACTIVE_OR_UNVERIFIED","同一物理台账当前受管运行、恢复进行中或监管锁不可核验；没有启动程序。"))?;
  let recovered=super::recover::production_held(data,&guard)?;if recovered["revision"].as_i64()!=Some(r){return Err(stale())}
  execute(data,p,actor,&WindowsPort)
 }
 #[cfg(not(windows))]{let _=(actor,r);Err(unavailable("Windows自有Job监管在本平台不可用；没有启动程序。"))}
}
#[cfg(windows)]fn reserved_win_component(s:&str)->bool{
 let x=s.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
 matches!(x.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")||["COM","LPT"].iter().any(|p|x.strip_prefix(*p).is_some_and(|v|matches!(v,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))
}
#[cfg(windows)]struct WindowsPort;
#[cfg(windows)]impl Child for lpm_os_win::supervised::Suspended{
 fn birth(&self)->Birth{let(pid,ticks,d)=self.identity().ledger_parts();Birth{pid,ticks,digest:d.iter().map(|x|format!("{x:02x}")).collect()}}
 fn resume(&mut self)->R<()>{self.resume().map_err(|_|err("ERR_RUNTIME_SUPERVISION","不能恢复已监管的本轮进程。"))}
 fn wait(&mut self)->R<End>{let c=self.wait_bounded(MAX_WAIT_MS).map_err(|_|err("ERR_RUNTIME_SUPERVISION","不能读取本轮自有进程退出状态。"))?;Ok(End{exit_code:c.exit_code,timed_out:c.timed_out,cleanup_verified:c.cleanup_verified})}
 fn abort(&mut self)->bool{self.abort()}
}
#[cfg(windows)]impl ProcessPort for WindowsPort{
 type Owned=lpm_os_win::supervised::Suspended;
 fn probe(&self,plan:&Value)->R<()>{super::ports::require_free(plan)}
 fn prepare(&self,plan:&Value,recheck:impl FnOnce()->R<()>)->R<Self::Owned>{
  let command=abs(plan["command"].as_str().ok_or_else(bad)?)?;let target=abs(plan["program"].as_str().ok_or_else(bad)?)?;let cwd=abs(plan["working_dir"].as_str().ok_or_else(bad)?)?;
  for p in [&command,&target,&cwd]{if p.components().any(|x|matches!(x,Component::Normal(v) if v.to_str().is_none_or(|s|s.ends_with('.')||s.ends_with(' ')||reserved_win_component(s)))){return Err(locked("路径含可能被Win32重新解释的文件名，拒绝启动。"))}}
  let argv=plan["argv"].as_array().ok_or_else(bad)?.iter().map(|x|x.as_str().map(str::to_owned).ok_or_else(bad)).collect::<R<Vec<_>>>()?;
  let mut dirs=vec![cwd.as_path()];let envroot=plan["environment"]["root"].as_str().map(abs).transpose()?;if let Some(d)=envroot.as_ref(){dirs.push(d)}
  let pins=lpm_os_win::supervised::LaunchPins::new(&[&command,&target],&dirs).map_err(|_|locked("无法保持入口、解释器或工作目录的物理身份，未启动。"))?;
  recheck()?;lpm_os_win::supervised::Suspended::create(&command,&argv,&cwd,pins).map_err(|e|err("ERR_RUNTIME_SUPERVISION",&format!("Windows监管准备失败（{}）；未允许未监管程序运行；{}。",e.stage,match e.cleanup_verified{Some(true)=>"本轮自有清理已核实",Some(false)=>"本轮自有清理未能完整核实",None=>"未取得可核实自有进程句柄，未进行后续恢复"})))
 }
}
pub(super)fn instances(data:&Path,p:&Value)->R<Value>{
 keys(p,&[])?;let recovery=super::recover::production(data)?;let c=connection(data,false)?;current(&c)?;
 let mut q=c.prepare("SELECT i.id,i.entrypoint_id,e.name,i.status,i.exit_code,i.started_at,i.ended_at,CASE WHEN (SELECT count(*) FROM launch_logs WHERE instance_id=i.id)>1 THEN '多份旧日志；归属不明确' ELSE COALESCE(l.error_summary,'') END,j.detail_json FROM runtime_instances i JOIN entrypoints e ON e.id=i.entrypoint_id LEFT JOIN launch_logs l ON l.id=(SELECT id FROM launch_logs WHERE instance_id=i.id ORDER BY id LIMIT 1) LEFT JOIN operation_journal j ON j.id=i.id AND j.operation_type='runtime.start' ORDER BY i.started_at DESC,i.id DESC LIMIT 101")?;
 let mut items=q.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"entrypoint_id":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,"recorded_status":r.get::<_,String>(3)?,"exit_code":r.get::<_,Option<i64>>(4)?,"started_at":r.get::<_,String>(5)?,"ended_at":r.get::<_,Option<String>>(6)?,"error_summary":r.get::<_,String>(7)?,"current_process_verified":false,"can_control":false,"root_exit_only":r.get::<_,Option<String>>(8)?.as_deref().and_then(|v|serde_json::from_str::<Value>(v).ok()).is_some_and(|v|v["recovery"]["root_exit_only"]==true),"recovery_checked_at":r.get::<_,Option<String>>(8)?.as_deref().and_then(|v|serde_json::from_str::<Value>(v).ok()).and_then(|v|v["recovery"]["checked_at"].as_str().map(str::to_owned))})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let truncated=items.len()>100;items.truncate(100);
 if let Some(rows)=recovery["items"].as_array(){for row in &mut items{if let Some(o)=rows.iter().find(|o|o["instance_id"]==row["id"]){row["observation"]=o["state"].clone();row["current_process_verified"]=o["current_process_verified"].clone();row["birth_verified"]=o["birth_verified"].clone();}}}
 Ok(json!({"items":items,"truncated":truncated,"read_only_os":true,"recovery_available":cfg!(windows),"recovery":recovery,"revision":rev(&c)?}))
}
#[cfg(test)]mod tests{
 use super::*;use std::{cell::RefCell,rc::Rc,path::PathBuf};
 struct Given{_td:tempfile::TempDir,data:PathBuf,script:PathBuf,interpreter:PathBuf,req:Value}
 fn fixture(zh:bool,python:bool)->Given{
  let td=tempfile::tempdir().unwrap();let data=td.path().join("catalog");fs::create_dir(&data).unwrap();initialize(&data).unwrap();let root=td.path().join(if zh{"中文 项目"}else{"fixture app"});fs::create_dir(&root).unwrap();
  let script=root.join(if python{"hello.py"}else{"fixture.exe"});fs::write(&script,b"synthetic inert content, never executed").unwrap();let envroot=root.join("rvc-env");fs::create_dir(&envroot).unwrap();let interpreter=envroot.join("python.exe");fs::write(&interpreter,b"synthetic interpreter identity only").unwrap();
  let id=pandian_scanner::observe_regular_identity(&script).unwrap();let c=connection(&data,true).unwrap();
  c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('a','a','fixture','cli_tool',datetime('now'),datetime('now'))",[]).unwrap();
  c.execute("INSERT INTO deployments(id,asset_id,label,root_path,volume_id,root_dir_file_id,delivery_form,is_preferred,created_at,updated_at) VALUES('d','a','v1',?,?,?,'single_file',1,datetime('now'),datetime('now'))",params![script.to_str(),id["volume_id"].as_str(),id["file_id"].as_str()]).unwrap();
  if python{c.execute("INSERT INTO environments(id,name,env_type,root_path,interpreter_path,managed_by,created_at,updated_at) VALUES('env','rvc-env','conda',?,?,'user',datetime('now'),datetime('now'))",params![envroot.to_str(),interpreter.to_str()]).unwrap();}
  c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,target_file_id,is_preferred,created_at,updated_at) VALUES('e','d','main','cli',?,?,1,?,1,datetime('now'),datetime('now'))",params![if python{"script"}else{"executable"},script.to_str(),id["file_id"].as_str()]).unwrap();let revision=rev(&c).unwrap();drop(c);
  let mut p=json!({"entrypoint_id":"e","expected_revision":revision,"environment_id":if python{json!("env")}else{Value::Null},"interpreter_path":if python{json!(interpreter)}else{Value::Null},"working_dir":root,"args":["quoted arg","测试"],"exit_policy":"stop_on_exit"});
  let v=super::super::review(&data,&p,false).unwrap();p["digest"]=v["digest"].clone();p["confirm"]=json!(true);super::super::review(&data,&p,true).unwrap();
  let v=preview(&data,&json!({"entrypoint_id":"e","expected_revision":revision+1})).unwrap();
  Given{_td:td,data,script,interpreter,req:json!({"entrypoint_id":"e","expected_revision":revision+1,"digest":v["digest"],"confirm":true,"wait":true})}
 }
 struct MockPort{trace:Rc<RefCell<Vec<&'static str>>>,data:PathBuf,mode:&'static str}
 struct MockChild{trace:Rc<RefCell<Vec<&'static str>>>,data:PathBuf,mode:&'static str,done:bool}
 impl Drop for MockChild{fn drop(&mut self){if !self.done{self.trace.borrow_mut().push("drop-cleanup");}}}
 impl Child for MockChild{
  fn birth(&self)->Birth{Birth{pid:4321,ticks:123_000,digest:"a".repeat(64)}}
  fn resume(&mut self)->R<()>{self.trace.borrow_mut().push("resume");let c=connection(&self.data,false)?;assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0))?,"starting");assert_eq!(c.query_row("SELECT count(*) FROM launch_logs",[],|r|r.get::<_,i64>(0))?,1);if self.mode=="resume-fail"{return Err(err("ERR_RUNTIME_SUPERVISION","injected resume fault"))}Ok(())}
  fn wait(&mut self)->R<End>{self.trace.borrow_mut().push("wait");let c=connection(&self.data,false)?;assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0))?,"running_task");self.done=true;Ok(End{exit_code:match self.mode{"timeout"=>None,"exit259"=>Some(259),"cleanup-unknown"=>None,_=>Some(0)},timed_out:self.mode=="timeout",cleanup_verified:self.mode!="cleanup-unknown"})}
  fn abort(&mut self)->bool{self.trace.borrow_mut().push("abort-own");self.done=true;true}
 }
 impl ProcessPort for MockPort{type Owned=MockChild;fn probe(&self,plan:&Value)->R<()>{
  if plan["port_binding"].is_null(){return Ok(())}
  let mut t=self.trace.borrow_mut();t.push("probe-port");
  if self.mode=="port-conflict"||self.mode=="port-race"&&t.iter().filter(|s|**s=="probe-port").count()>1{return Err(err("ERR_PORT_CONFLICT","injected exclusive bind conflict"))}
  if self.mode=="port-unknown"{return Err(err("ERR_PORT_BIND_UNVERIFIED","injected access uncertain"))}Ok(())
 }fn prepare(&self,plan:&Value,recheck:impl FnOnce()->R<()>)->R<Self::Owned>{
  self.trace.borrow_mut().push("prepare-suspended");recheck()?;assert!(Path::new(plan["command"].as_str().unwrap()).is_absolute());if self.mode=="prepare-fail"{return Err(err("ERR_RUNTIME_SUPERVISION","injected job creation refusal"))}Ok(MockChild{trace:self.trace.clone(),data:self.data.clone(),mode:self.mode,done:false})
 }}
 fn port(g:&Given,mode:&'static str)->MockPort{MockPort{trace:Rc::new(RefCell::new(vec![])),data:g.data.clone(),mode}}
 fn count(g:&Given,table:&str)->i64{connection(&g.data,false).unwrap().query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0)).unwrap()}
 #[test]fn actual_transaction_foreground_mock_os_order_and_exit_variants(){
  for zh in [false,true]{for python in [false,true]{for mode in ["ok","exit259","timeout","cleanup-unknown"]{
   let g=fixture(zh,python);let p=port(&g,mode);let v=execute(&g.data,&g.req,ActorKind::Gui,&p).unwrap();
   assert_eq!(*p.trace.borrow(),["prepare-suspended","resume","wait"]);assert_eq!(count(&g,"runtime_instances"),1);assert_eq!(count(&g,"launch_logs"),1);
   let c=connection(&g.data,false).unwrap();let r=rev(&c).unwrap();assert_eq!(r,g.req["expected_revision"].as_i64().unwrap()+1);
   assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0)).unwrap(),if mode=="ok"{"exited"}else{"failed"});
   assert_eq!(v["exit_code"],match mode{"ok"=>json!(0),"exit259"=>json!(259),_=>Value::Null});
   assert_eq!(c.query_row("SELECT last_verified_run_at FROM deployments",[],|r|r.get::<_,Option<String>>(0)).unwrap(),None);let journal:Value=json_field(c.query_row("SELECT detail_json FROM operation_journal WHERE operation_type='runtime.start'",[],|r|r.get::<_,String>(0)).unwrap()).unwrap();assert_eq!(journal["actor"],"gui");assert_eq!(journal["start_receipt_digest"],g.req["digest"]);assert_eq!(journal["exit_policy"],"stop_on_exit");
   assert!(execute(&g.data,&g.req,ActorKind::Cli,&p).is_err());
   if mode=="cleanup-unknown"{assert_eq!(preview(&g.data,&json!({"entrypoint_id":"e","expected_revision":r})).unwrap_err().code,"ERR_RUNTIME_ACTIVE_OR_UNVERIFIED");}
   assert_eq!(p.trace.borrow().len(),3);assert_eq!(count(&g,"runtime_instances"),1);
   println!("layout={} python={python} mode={mode} actual_db_status={} os=mock",if zh{"zh"}else{"en"},v["status"]);
  }}}
 }
 #[test]fn actual_transaction_faults_and_gate_refusals_never_resume(){
  for zh in [false,true]{for mode in ["prepare-fail","insert-fail","resume-fail","fake-digest","cancel","missing-env","same-id-changed-bytes","active-record"]{
   let g=fixture(zh,true);let p=port(&g,mode);let mut req=g.req.clone();let c=connection(&g.data,true).unwrap();
   match mode{"insert-fail"=>{c.execute_batch("CREATE TRIGGER fixture_reject_runtime BEFORE INSERT ON launch_logs BEGIN SELECT RAISE(ABORT,'controlled SQL fault'); END;").unwrap();},"fake-digest"=>req["digest"]=json!("0".repeat(64)),"cancel"=>req["confirm"]=json!(false),"missing-env"=>{fs::rename(&g.interpreter,g.interpreter.with_extension("gone")).unwrap();},"same-id-changed-bytes"=>{fs::write(&g.script,b"synthetic inert content, NEVER executed").unwrap();},"active-record"=>{c.execute("INSERT INTO runtime_instances(id,entrypoint_id,pid,process_start_time,cmdline_fingerprint,status,started_at) VALUES('prior','e',1,2,'prior','starting',datetime('now'))",[]).unwrap();},_=>{}}drop(c);
   assert!(execute(&g.data,&req,ActorKind::Cli,&p).is_err());let trace=p.trace.borrow();
   match mode{"prepare-fail"=>assert_eq!(*trace,["prepare-suspended"]),"insert-fail"=>assert_eq!(*trace,["prepare-suspended","abort-own"]),"resume-fail"=>assert_eq!(*trace,["prepare-suspended","resume","abort-own"]),_=>assert!(trace.is_empty(),"{mode}: {trace:?}")};
   assert_eq!(count(&g,"runtime_instances"),if mode=="active-record"||mode=="resume-fail"{1}else{0});assert_eq!(count(&g,"launch_logs"),if mode=="resume-fail"{1}else{0});
   if mode=="resume-fail"{let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0)).unwrap(),"failed");}
   println!("layout={} fault={mode} trace={trace:?} os=mock",if zh{"zh"}else{"en"});
  }}
 }

 fn configured(zh:bool,python:bool)->Given{
  let mut g=fixture(zh,python);let c=connection(&g.data,false).unwrap();let old=checked(&c,&g.data,"e").unwrap();let r=rev(&c).unwrap();drop(c);
  let addr=if zh{"::1"}else{"127.0.0.1"};
  let args=json!(["--host",addr,"--port","7860","literal","7860"]);
  let mut req=json!({"entrypoint_id":"e","expected_revision":r,"environment_id":old["environment"]["id"],"interpreter_path":old["environment"]["interpreter"],"working_dir":old["working_dir"],"args":args,"exit_policy":"stop_on_exit","port_binding":{"protocol":"tcp","address":addr,"port":7860,"port_arg_index":3,"address_arg_index":1,"allow_override":true,"user_declared":true}});
  for patch in [json!({"protocol":"udp"}),json!({"address":"localhost"}),json!({"address":"0.0.0.0"}),json!({"port":0}),json!({"port":65536}),json!({"port":9999}),json!({"port_arg_index":1}),json!({"address_arg_index":3}),json!({"allow_override":false}),json!({"user_declared":false})]{
   let mut wrong=req.clone();for(k,v)in patch.as_object().unwrap(){wrong["port_binding"][k]=v.clone();}
   assert!(super::super::review(&g.data,&wrong,false).is_err());assert_eq!(rev(&connection(&g.data,false).unwrap()).unwrap(),r);
  }
  let v=super::super::review(&g.data,&req,false).unwrap();req["digest"]=v["digest"].clone();req["confirm"]=json!(true);super::super::review(&g.data,&req,true).unwrap();
  let preview=preview(&g.data,&json!({"entrypoint_id":"e","expected_revision":r+1,"override_port":7861})).unwrap();
  assert_eq!(preview["plan"]["args"][3],"7861");assert_eq!(preview["plan"]["args"][5],"7860");assert_eq!(preview["plan"]["argv"][if python{4}else{3}],"7861");
  g.req=json!({"entrypoint_id":"e","expected_revision":r+1,"override_port":7861,"digest":preview["digest"],"confirm":true,"wait":true});g
 }
 #[test]fn actual_port_mapping_temporary_permanent_and_undo_sql(){
  for zh in [false,true]{for python in [false,true]{
   let g=configured(zh,python);let c=connection(&g.data,false).unwrap();let r=rev(&c).unwrap();let original=checked(&c,&g.data,"e").unwrap();drop(c);
   assert!(preview(&g.data,&json!({"entrypoint_id":"e","expected_revision":r,"override_port":0})).is_err());
   let mut p=json!({"entrypoint_id":"e","expected_revision":r,"new_port":7862});
   let v=super::super::ports::permanent(&g.data,&p,false,false).unwrap();assert_eq!(v["after"]["args"][3],"7862");assert_eq!(v["after"]["args"][5],"7860");
   assert!(super::super::ports::permanent(&g.data,&p,true,false).is_err());p["confirm"]=json!(true);p["digest"]=json!("0".repeat(64));assert!(super::super::ports::permanent(&g.data,&p,true,false).is_err());assert_eq!(rev(&connection(&g.data,false).unwrap()).unwrap(),r);
   p["digest"]=v["digest"].clone();let done=super::super::ports::permanent(&g.data,&p,true,false).unwrap();
   let c=connection(&g.data,false).unwrap();assert_eq!(checked(&c,&g.data,"e").unwrap()["port_binding"]["port"],7862);drop(c);
   let mut undo=json!({"entrypoint_id":"e","expected_revision":done["revision"],"journal_id":done["journal_id"]});let pre=super::super::ports::permanent(&g.data,&undo,false,true).unwrap();undo["digest"]=pre["digest"].clone();undo["confirm"]=json!(true);super::super::ports::permanent(&g.data,&undo,true,true).unwrap();
   let c=connection(&g.data,false).unwrap();assert_eq!(checked(&c,&g.data,"e").unwrap(),original);assert_eq!(c.query_row("SELECT expected_port FROM entrypoints",[],|r|r.get::<_,i64>(0)).unwrap(),7860);assert_eq!(count(&g,"runtime_instances"),0);
   assert!(super::super::ports::permanent(&g.data,&undo,true,true).is_err());let now=rev(&c).unwrap();drop(c);
   let mut next=json!({"entrypoint_id":"e","expected_revision":now,"new_port":7863});let pv=super::super::ports::permanent(&g.data,&next,false,false).unwrap();next["digest"]=pv["digest"].clone();next["confirm"]=json!(true);let res=super::super::ports::permanent(&g.data,&next,true,false).unwrap();
   let c=connection(&g.data,true).unwrap();c.execute("UPDATE assets SET quick_note='later note',revision=revision+1 WHERE id='a'",[]).unwrap();c.execute("UPDATE catalog_meta SET global_revision=global_revision+1 WHERE id=1",[]).unwrap();let newrev=rev(&c).unwrap();drop(c);
   let later=json!({"entrypoint_id":"e","expected_revision":newrev,"journal_id":res["journal_id"]});assert_eq!(super::super::ports::permanent(&g.data,&later,false,true).unwrap_err().code,"ERR_STALE_REVISION");
   let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT quick_note FROM assets",[],|r|r.get::<_,String>(0)).unwrap(),"later note");assert_eq!(c.query_row("SELECT expected_port FROM entrypoints",[],|r|r.get::<_,i64>(0)).unwrap(),7863);
   println!("layout={} python={python}: exact numeric slot and host preserved; permanent/undo real SQL; false confirm/fake receipt zero write; later note/port protected",if zh{"zh"}else{"en"});
  }}
 }
 #[test]fn actual_sql_conflict_and_competition_never_resume_external(){
  for zh in [false,true]{for mode in ["port-conflict","port-unknown","port-race","ok"]{
   let g=configured(zh,false);let p=port(&g,mode);let result=execute(&g.data,&g.req,ActorKind::Cli,&p);
   match mode{
    "port-conflict"|"port-unknown"=>{assert_eq!(result.unwrap_err().code,if mode=="port-conflict"{"ERR_PORT_CONFLICT"}else{"ERR_PORT_BIND_UNVERIFIED"});assert_eq!(*p.trace.borrow(),["probe-port"]);assert_eq!(count(&g,"runtime_instances"),0);assert_eq!(count(&g,"launch_logs"),0);},
    "port-race"=>{assert_eq!(result.unwrap_err().code,"ERR_PORT_CONFLICT");assert_eq!(*p.trace.borrow(),["probe-port","prepare-suspended","probe-port","abort-own"]);assert_eq!(count(&g,"runtime_instances"),1);},
    _=>{assert_eq!(result.unwrap()["status"],"exited");assert_eq!(*p.trace.borrow(),["probe-port","prepare-suspended","probe-port","resume","wait"]);assert_eq!(count(&g,"runtime_instances"),1);}
   }
   let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT expected_port FROM entrypoints",[],|r|r.get::<_,i64>(0)).unwrap(),7860);let args:Value=json_field(c.query_row("SELECT args_json FROM entrypoints",[],|r|r.get(0)).unwrap()).unwrap();assert_eq!(args[3],"7860");
   assert_eq!(c.query_row("SELECT count(*) FROM runtime_instances WHERE bound_port IS NOT NULL OR resolved_url IS NOT NULL",[],|r|r.get::<_,i64>(0)).unwrap(),0);
   println!("layout={} mode={mode} trace={:?}; OS mock, actual ledger and old port unchanged",if zh{"zh"}else{"en"},p.trace.borrow());
  }}
 }

}

#[cfg(test)]
pub(super)fn finish_owned_fixture(data:&Path,id:&str,pid:u32,ticks:u64,digest:String)->R<()>{
 let mut c=connection(data,true)?;
 finish(&mut c,id,&format!("{id}-0"),&Birth{pid,ticks,digest},"exited",&End{exit_code:Some(0),timed_out:false,cleanup_verified:true},"")
}

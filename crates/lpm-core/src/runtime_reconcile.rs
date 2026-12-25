//! V96 root-process reconciliation. A persisted start receipt is required.
//! No control, enumeration, cmdline or OS probe of a caller supplied PID.
use super::*;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]enum Seen{DifferentBirth,Exited(u32),AliveSameBirth,Unknown}
trait Port{fn observe(&self,pid:u32,ticks:u64)->Seen;}
#[derive(Clone,Debug,PartialEq,Eq)]struct Record{
 id:String,entry:String,pid:i64,ticks:i64,hash:String,status:String,ended:Option<String>,
 journal_state:Option<String>,detail:Option<String>,log:Option<String>,log_entry:Option<String>,log_deployment:Option<String>,entry_deployment:String,exit_code:Option<i64>,log_code:Option<i64>,log_end:Option<String>,log_error:Option<String>,
}
fn fetch(c:&Connection,id:Option<&str>)->R<Vec<Record>>{
 let mut q=c.prepare("SELECT i.id,i.entrypoint_id,i.pid,i.process_start_time,i.cmdline_fingerprint,i.status,i.ended_at,j.status,j.detail_json,l.id,l.entrypoint_id,l.deployment_id,e.deployment_id,i.exit_code,l.exit_code,l.ended_at,l.error_summary FROM runtime_instances i JOIN entrypoints e ON e.id=i.entrypoint_id LEFT JOIN operation_journal j ON j.id=i.id AND j.operation_type='runtime.start' LEFT JOIN launch_logs l ON l.instance_id=i.id WHERE (i.status NOT IN('exited','failed') OR i.ended_at IS NULL) AND (?1 IS NULL OR i.id=?1) ORDER BY i.id LIMIT 101")?;
 let rows=q.query_map([id],|r|Ok(Record{id:r.get(0)?,entry:r.get(1)?,pid:r.get(2)?,ticks:r.get(3)?,hash:r.get(4)?,status:r.get(5)?,ended:r.get(6)?,journal_state:r.get(7)?,detail:r.get(8)?,log:r.get(9)?,log_entry:r.get(10)?,log_deployment:r.get(11)?,entry_deployment:r.get(12)?,exit_code:r.get(13)?,log_code:r.get(14)?,log_end:r.get(15)?,log_error:r.get(16)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(rows)
}
fn valid_hash(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))&&!s.bytes().all(|b|b==b'0')}
fn receipt(r:&Record)->Option<Value>{
 let v:Value=serde_json::from_str(r.detail.as_deref()?).ok()?;
 if r.pid<=0||r.pid>u32::MAX as i64||r.ticks<=0||!valid_hash(&r.hash)||!valid_hash(v["start_receipt_digest"].as_str()?)||
 v["instance_id"]!=r.id||v["entrypoint_id"]!=r.entry||v["pid"].as_i64()!=Some(r.pid)||v["start_ticks"].as_i64()!=Some(r.ticks)||v["commandline_sha256"]!=r.hash||
 v["mode"]!="bounded_foreground"||v["supervisor_guard"]!="catalog_runtime_guard_v1"||v["exit_policy"]!="stop_on_exit"||!matches!(v["actor"].as_str(),Some("gui"|"cli"))||
 !matches!((r.journal_state.as_deref(),v["stage"].as_str()),(Some("in_progress"),Some("owned_suspended_recorded"))|(Some("failed"),Some("failed")))||r.log.is_none()||r.log_entry.as_deref()!=Some(r.entry.as_str())||r.log_deployment.as_deref()!=Some(r.entry_deployment.as_str()){return None}
 Some(v)
}
fn reconcile<P:Port>(data:&Path,port:&P)->R<Value>{
 let c=connection(data,false)?;current(&c)?;let initial_revision=rev(&c)?;let all=fetch(&c,None)?;drop(c);
 if all.len()>100{return Ok(json!({"revision":initial_revision,"coverage":"limit_unverified","items":[],"changed":0,"can_control":false}))}
 let mut observed=Vec::new();let mut out=Vec::new();
 // A duplicate log makes ownership ambiguous. Do not probe any row with it.
 for r in &all{
  let n=all.iter().filter(|x|x.id==r.id).count();
  if n!=1{if out.iter().any(|x:&Value|x["instance_id"]==r.id){continue}out.push(json!({"instance_id":r.id,"state":"ambiguous_receipt","current_process_verified":false,"can_control":false}));continue}
  let Some(proof)=receipt(r) else{out.push(json!({"instance_id":r.id,"state":"identity_receipt_unverified","current_process_verified":false,"can_control":false}));continue};
  // Only the trusted persisted pair reaches the OS. A hash mismatch against
  // the receipt is rejected above and cannot justify an exit transition.
  let seen=port.observe(r.pid as u32,r.ticks as u64);
  match seen{
   Seen::DifferentBirth|Seen::Exited(_)=>observed.push((r.clone(),proof,seen)),
   Seen::AliveSameBirth=>out.push(json!({"instance_id":r.id,"state":"same_birth_alive_unowned","birth_verified":true,"current_process_verified":false,"can_control":false,"commandline_reverified":false})),
   Seen::Unknown=>out.push(json!({"instance_id":r.id,"state":"unknown","current_process_verified":false,"can_control":false})),
  }
 }
 if observed.is_empty(){return Ok(json!({"revision":initial_revision,"changed":0,"items":out,"can_control":false}))}
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if rev(&t)?!=initial_revision{return Err(stale())}
 for (row,proof,seen) in &mut observed{
  let now=fetch(&t,Some(&row.id))?;if now.as_slice()!=std::slice::from_ref(row){return Err(stale())}
  let (reason,observed_code)=match seen{Seen::DifferentBirth=>("different_creation_time",None),Seen::Exited(n)=>("same_birth_signaled",Some(i64::from(*n))),_=>return Err(bad())};
  // Preserve a genuine already-recorded root exit code; new observations of a
  // reused PID can never describe the old process's code.
  if row.exit_code.is_some()&&observed_code.is_some()&&row.exit_code!=observed_code{return Err(stale())}
  if row.log_code.is_some()&&((row.exit_code.is_some()&&row.log_code!=row.exit_code)||(observed_code.is_some()&&row.log_code!=observed_code)){return Err(stale())}
  let code=row.exit_code.or(row.log_code).or(observed_code);
  let checked_at:String=t.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')",[],|r|r.get(0))?;
  proof["recovery"]=json!({"reason":reason,"checked_at":checked_at,"root_exit_only":true,"tree_cleanup_verified":false,"commandline_reverified":false,"can_control":false,"exit_code":code,"observed_exit_code":observed_code,"prior_recorded_exit_code":row.exit_code,"prior_journal_status":row.journal_state});
  // ended_at is observed time, not the exact historical exit timestamp.
  if t.execute("UPDATE runtime_instances SET status='exited',exit_code=?,ended_at=? WHERE id=?",params![code,checked_at,row.id])?!=1{return Err(stale())}
  if t.execute("UPDATE launch_logs SET exit_code=?,ended_at=COALESCE(ended_at,?),error_summary=CASE WHEN error_summary='' THEN ? ELSE error_summary END WHERE id=? AND instance_id=?",params![code,checked_at,"旧根进程已核验退出；实际退出时间或任务树状态未验证",row.log,row.id])?!=1{return Err(stale())}
  if t.execute("UPDATE operation_journal SET status=CASE WHEN status='failed' THEN 'failed' ELSE 'completed' END,detail_json=?,updated_at=? WHERE id=? AND operation_type='runtime.start'",params![proof.to_string(),checked_at,row.id])?!=1{return Err(stale())}
  out.push(json!({"instance_id":row.id,"state":reason,"status":"exited","exit_code":code,"checked_at":checked_at,"root_exit_only":true,"tree_cleanup_verified":false,"can_control":false}))
 }
 let next=initial_revision.checked_add(1).ok_or_else(bad)?;if t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1 AND global_revision=?",params![next,initial_revision])?!=1{return Err(stale())}
 t.commit()?;Ok(json!({"revision":next,"changed":observed.len(),"items":out,"can_control":false}))
}
#[cfg(windows)]struct WindowsPort;
#[cfg(windows)]impl Port for WindowsPort{fn observe(&self,pid:u32,ticks:u64)->Seen{use lpm_os_win::recovery_process::Observation;match lpm_os_win::recovery_process::observe(pid,ticks){Observation::DifferentBirth=>Seen::DifferentBirth,Observation::Exited{exit_code}=>Seen::Exited(exit_code),Observation::AliveSameBirth=>Seen::AliveSameBirth,Observation::Unknown=>Seen::Unknown}}}
enum Lease<G>{Held(G),Busy,Unknown}
fn skipped(data:&Path,reason:&str)->R<Value>{
 let c=connection(data,false)?;current(&c)?;
 Ok(json!({"revision":rev(&c)?,"changed":0,"items":[],"state":reason,"platform_unavailable":reason=="platform_unavailable","can_control":false}))
}
fn guarded<P:Port,G>(data:&Path,lease:Lease<G>,port:&P)->R<Value>{
 match lease{
  Lease::Held(_guard)=>reconcile(data,port), // hold until all observations/commit finish
  Lease::Busy=>skipped(data,"supervisor_or_reconciliation_busy"),
  Lease::Unknown=>skipped(data,"supervisor_lease_unknown"),
 }
}
pub(super)fn production(data:&Path)->R<Value>{
 #[cfg(windows)]{
  use lpm_os_win::LockError;
  let lease=match lpm_os_win::try_runtime_guard(data){Ok(g)=>Lease::Held(g),Err(LockError::Busy)=>Lease::Busy,Err(_)=>Lease::Unknown};
  guarded(data,lease,&WindowsPort)
 }
 #[cfg(not(windows))]{skipped(data,"platform_unavailable")}
}
/// Only the actual supervisor already holding the dedicated guard may use this.
/// The caller keeps that guard through the whole start/finish.
#[cfg(windows)]
pub(super)fn production_held(data:&Path,_guard:&lpm_os_win::RuntimeGuard)->R<Value>{reconcile(data,&WindowsPort)}

#[cfg(test)]mod tests{
 use super::*;use std::{cell::RefCell,path::PathBuf};
 struct Given{_dir:tempfile::TempDir,data:PathBuf}
 fn fixture()->Given{
  let td=tempfile::tempdir().unwrap();let data=td.path().join("catalog");fs::create_dir(&data).unwrap();initialize(&data).unwrap();
  let c=connection(&data,true).unwrap();
  c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('a','a','fixture','cli_tool','keep',datetime('now'),datetime('now'))",[]).unwrap();
  c.execute("INSERT INTO deployments(id,asset_id,label,delivery_form,created_at,updated_at) VALUES('d','a','v1','single_file',datetime('now'),datetime('now'))",[]).unwrap();
  c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,created_at,updated_at) VALUES('e','d','main','cli','executable','fixture-no-execution.exe',1,datetime('now'),datetime('now'))",[]).unwrap();
  Given{_dir:td,data}
 }
 fn seed(c:&Connection,id:&str,pid:i64,hash:&str,flags:&str){
  let ticks=123456i64;let status=if flags=="terminal"{"exited"}else{"running_task"};
  c.execute("INSERT INTO runtime_instances(id,entrypoint_id,pid,process_start_time,cmdline_fingerprint,status,started_at,ended_at,exit_code) VALUES(?,'e',?,?,?,?,datetime('now'),?,?)",params![id,pid,ticks,hash,status,if flags=="terminal"{Some("old-end")}else{None},if flags=="terminal"{Some(7)}else{None}]).unwrap();
  if flags=="no_journal"{return}
  let mut rec=json!({"actor":"cli","instance_id":id,"entrypoint_id":"e","stage":"owned_suspended_recorded","mode":"bounded_foreground","supervisor_guard":"catalog_runtime_guard_v1","exit_policy":"stop_on_exit","pid":pid,"start_ticks":ticks,"start_receipt_digest":"b".repeat(64),"commandline_sha256":hash,"max_wait_ms":30000});
  if flags=="legacy"{rec.as_object_mut().unwrap().remove("pid");rec.as_object_mut().unwrap().remove("start_ticks");rec.as_object_mut().unwrap().remove("supervisor_guard");}
  if flags=="hash"{rec["commandline_sha256"]=json!("c".repeat(64));}
  c.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'runtime.start',1,?,?,datetime('now'),datetime('now'))",params![id,if flags=="terminal"{"completed"}else{"in_progress"},rec.to_string()]).unwrap();
  if flags=="missing_log"{return}
  for index in 0..if flags=="duplicate_log"{2}else{1}{c.execute("INSERT INTO launch_logs(id,instance_id,entrypoint_id,deployment_id,started_at) VALUES(?,?,'e','d',datetime('now'))",params![format!("{id}-{index}"),id]).unwrap();}
 }
 struct Fake{seen:RefCell<Vec<(u32,u64)>>}
 impl Port for Fake{fn observe(&self,pid:u32,ticks:u64)->Seen{self.seen.borrow_mut().push((pid,ticks));match pid{4321=>Seen::DifferentBirth,4322=>Seen::Exited(259),4323=>Seen::AliveSameBirth,4324=>Seen::Unknown,_=>panic!("unproven PID passed to ProcessPort")}}}
 #[test]fn exact_persisted_receipts_reconcile_only_old_roots(){
  let g=fixture();let c=connection(&g.data,true).unwrap();let hash="a".repeat(64);
  for(id,pid,flag)in [("different",4321,""),("exit",4322,""),("alive",4323,""),("unknown",4324,""),("legacy",9991,"legacy"),("hash",9992,"hash"),("no_journal",9993,"no_journal"),("missing_log",9994,"missing_log"),("duplicate",9995,"duplicate_log"),("terminal",9996,"terminal")]{seed(&c,id,pid,&hash,flag);}
  let before=rev(&c).unwrap();drop(c);let p=Fake{seen:RefCell::new(vec![])};
  let out=reconcile(&g.data,&p).unwrap();assert_eq!(out["changed"],2);assert_eq!(out["revision"],before+1);assert_eq!(p.seen.borrow().len(),4);assert!(p.seen.borrow().iter().all(|x|x.1==123456&&x.0>=4321&&x.0<=4324));
  let c=connection(&g.data,false).unwrap();
  let row=|id:&str|c.query_row("SELECT status,exit_code,ended_at FROM runtime_instances WHERE id=?",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<i64>>(1)?,r.get::<_,Option<String>>(2)?))).unwrap();
  assert_eq!(row("different").0,"exited");assert_eq!(row("different").1,None);assert!(row("different").2.is_some());assert_eq!(row("exit").1,Some(259));assert_eq!(row("terminal"),("exited".into(),Some(7),Some("old-end".into())));
  for x in ["alive","unknown","legacy","hash","no_journal","missing_log","duplicate"]{assert_eq!(row(x),("running_task".into(),None,None));}
  let detail:Value=json_field(c.query_row("SELECT detail_json FROM operation_journal WHERE id='different'",[],|r|r.get::<_,String>(0)).unwrap()).unwrap();assert_eq!(detail["actor"],"cli");assert_eq!(detail["start_receipt_digest"],"b".repeat(64));assert_eq!(detail["recovery"]["root_exit_only"],true);assert_eq!(detail["recovery"]["tree_cleanup_verified"],false);
  assert_eq!(c.query_row("SELECT quick_note FROM assets",[],|r|r.get::<_,String>(0)).unwrap(),"keep");drop(c);
  p.seen.borrow_mut().clear();let again=reconcile(&g.data,&p).unwrap();assert_eq!(again["changed"],0);assert_eq!(again["revision"],before+1);assert_eq!(*p.seen.borrow(),[(4323,123456),(4324,123456)]);
  assert!(super::super::supervised::active(&connection(&g.data,false).unwrap(),"e").is_err());
  println!("actual SQL two old roots recovered, 4 exact OS mock probes, 5 unproven/ambiguous zero probes, 259 actual ledger value, repeat targeted alive/unknown only, zero kill");
 }
 struct Race{data:PathBuf}
 impl Port for Race{fn observe(&self,_:u32,_:u64)->Seen{let c=connection(&self.data,true).unwrap();c.execute("UPDATE assets SET quick_note='newer note',revision=revision+1 WHERE id='a'",[]).unwrap();c.execute("UPDATE catalog_meta SET global_revision=global_revision+1 WHERE id=1",[]).unwrap();Seen::DifferentBirth}}
 #[test]fn old_failed_root_observation_keeps_code_and_error(){
  let g=fixture();let c=connection(&g.data,true).unwrap();seed(&c,"old",4321,&"a".repeat(64),"");
  c.execute("UPDATE runtime_instances SET status='failed',exit_code=17 WHERE id='old'",[]).unwrap();
  c.execute("UPDATE launch_logs SET exit_code=17,error_summary='prior real failure',ended_at='prior-observed' WHERE instance_id='old'",[]).unwrap();
  c.execute("UPDATE operation_journal SET status='failed',detail_json=json_set(detail_json,'$.stage','failed') WHERE id='old'",[]).unwrap();drop(c);
  let p=Fake{seen:RefCell::new(vec![])};let out=reconcile(&g.data,&p).unwrap();assert_eq!(out["changed"],1);
  let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT status,exit_code FROM runtime_instances",[],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).unwrap(),("exited".into(),17));
  assert_eq!(c.query_row("SELECT exit_code,error_summary,ended_at FROM launch_logs",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).unwrap(),(17,"prior real failure".into(),"prior-observed".into()));
  assert_eq!(c.query_row("SELECT status FROM operation_journal WHERE id='old'",[],|r|r.get::<_,String>(0)).unwrap(),"failed");
  println!("prior observed exit 17 and old error/time preserved; new PID birth mismatch has no observed code");
 }
 struct ExitProbe{calls:RefCell<usize>}
 impl Port for ExitProbe{fn observe(&self,pid:u32,ticks:u64)->Seen{assert_eq!((pid,ticks),(4321,123456));*self.calls.borrow_mut()+=1;Seen::Exited(0)}}
 #[test]fn supervisor_lease_blocks_actual_finish_race_and_allows_lost_root(){
  use std::sync::{Mutex,TryLockError};
  let badg=fixture();let c=connection(&badg.data,true).unwrap();seed(&c,"old",4321,&"a".repeat(64),"");drop(c);
  let p=ExitProbe{calls:RefCell::new(0)};assert_eq!(reconcile(&badg.data,&p).unwrap()["changed"],1);
  assert!(super::super::supervised::finish_owned_fixture(&badg.data,"old",4321,123456,"a".repeat(64)).is_err());
  let g=fixture();let c=connection(&g.data,true).unwrap();seed(&c,"old",4321,&"a".repeat(64),"");let rev0=rev(&c).unwrap();drop(c);
  let mutex=Mutex::new(());let owned=mutex.lock().unwrap();
  std::thread::scope(|scope|{scope.spawn(||{
    let p=ExitProbe{calls:RefCell::new(0)};
    let lease=match mutex.try_lock(){Ok(x)=>Lease::Held(x),Err(TryLockError::WouldBlock)=>Lease::Busy,Err(_)=>Lease::Unknown};
    let out=guarded(&g.data,lease,&p).unwrap();
    assert_eq!(out["state"],"supervisor_or_reconciliation_busy");assert_eq!(out["changed"],0);assert_eq!(out["revision"],rev0);assert_eq!(*p.calls.borrow(),0);
    let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0)).unwrap(),"running_task");
  }).join().unwrap();});
  super::super::supervised::finish_owned_fixture(&g.data,"old",4321,123456,"a".repeat(64)).unwrap();
  let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0)).unwrap(),"exited");drop(c);drop(owned);
  let lost=fixture();let c=connection(&lost.data,true).unwrap();seed(&c,"old",4321,&"a".repeat(64),"");drop(c);
  let p=ExitProbe{calls:RefCell::new(0)};let skipped=guarded(&lost.data,Lease::<()>::Unknown,&p).unwrap();assert_eq!(skipped["changed"],0);assert_eq!(*p.calls.borrow(),0);
  let out=guarded(&lost.data,Lease::Held(mutex.try_lock().unwrap()),&p).unwrap();assert_eq!(out["changed"],1);assert_eq!(*p.calls.borrow(),1);
  let c=connection(&lost.data,false).unwrap();assert!(super::super::supervised::active(&c,"e").is_err());
  println!("former unguarded actual SQL race reproduced; held cross-thread mock lease: 0 probe/0 write and real finish successful; unknown 0 probe; after release old root recovered, unknown tree remains startup lock");
 }
#[test]fn race_does_not_overwrite_newer_ledger(){
  let g=fixture();let c=connection(&g.data,true).unwrap();seed(&c,"old",4321,&"a".repeat(64),"");drop(c);
  let p=Race{data:g.data.clone()};assert_eq!(reconcile(&g.data,&p).unwrap_err().code,"ERR_STALE_REVISION");let c=connection(&g.data,false).unwrap();assert_eq!(c.query_row("SELECT status FROM runtime_instances",[],|r|r.get::<_,String>(0)).unwrap(),"running_task");assert_eq!(c.query_row("SELECT quick_note FROM assets",[],|r|r.get::<_,String>(0)).unwrap(),"newer note");println!("real SQLite concurrent revision changed, recovery refused and newer note preserved");
 }
}

//! Durable dependency coordinator. No process spawning, polling, ownership
//! recovery or outward route. Evidence MUST come from a future local trusted
//! supervisor in the same epoch, never from an IPC caller, a stored status,
//! a port being open alone, or a user-supplied PID. Tests are inert.
//! A crash between reservation and attached birth is deliberately a hold.
use super::*;
use serde::{Deserialize,Serialize};
use std::collections::{BTreeMap,BTreeSet};
const OP:&str="runtime.group_schedule_v113";
type Epoch=u64;
fn blocked(s:&str)->CoreError{err("ERR_GROUP_SCHEDULE_BLOCKED",s)}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
struct Birth {pid:u32,start:u64,cmdline_sha256:String}
impl Birth{
 fn valid(&self)->bool{self.pid>0&&self.start>0&&self.cmdline_sha256.len()==64&&self.cmdline_sha256.bytes().all(|b|b.is_ascii_hexdigit())&&!self.cmdline_sha256.bytes().all(|b|b==b'0')}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(tag="state",rename_all="snake_case")]
enum Phase { Pending, Reserved, Owned{birth:Birth}, Ready{birth:Birth,reused:bool}, FailedClean, Unverified }
#[derive(Clone,Debug,Serialize,Deserialize)]
struct Node {entry:String,config_digest:String,deps:Vec<String>,may_reuse:bool,attempts:u32,phase:Phase}
#[derive(Clone,Debug,Serialize,Deserialize)]
struct Transition {epoch:Epoch,step:String,from:String,to:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
struct Run {group:String,graph_hash:String,epoch:Epoch,order:Vec<String>,nodes:BTreeMap<String,Node>,history:Vec<Transition>}
fn phase_code(p:&Phase)->&'static str{match p{
 Phase::Pending=>"pending",Phase::Reserved=>"reserved",Phase::Owned{..}=>"owned_waiting",
 Phase::Ready{reused:true,..}=>"reused_ready_observed",Phase::Ready{reused:false,..}=>"owned_ready_observed",
 Phase::FailedClean=>"failed_clean",Phase::Unverified=>"unverified",
}}
/// Non-persistable observation. Must be produced by the future supervisor
/// after an exact identity check and configured readiness probe, for this
/// run/epoch only, within a fresh bounded observation window.
#[derive(Clone)]
struct ReadyNow {run:String,epoch:Epoch,step:String,entry:String,birth:Birth}
enum Event {
 // Absent MUST mean fresh exact admissible launch preflight and no live or
 // unresolved matching instance, with launch serialized beyond this decision.
 Reserve {absence_run:String,absence_epoch:Epoch},
 Reuse(ReadyNow),
 Attach(Birth),
 Ready(ReadyNow),
 // Only the future process adapter knows whether spawn provably never
 // happened, or all descendants in the exact owned job are gone.
 NoSpawnVerified,
 OwnedCleanupVerified(Birth),
 HoldUnverified,
 Retry,
}
fn graph(c:&Connection,id:&str)->R<(String,Vec<String>,BTreeMap<String,Node>)>{
 let raw=super::groups::load(c,id)?;
 let fingerprint=hash(&raw);
 let mut clean=raw["steps"].clone();
 for e in clean.as_array_mut().ok_or_else(bad)?{
  let o=e.as_object_mut().ok_or_else(bad)?;o.remove("stored_depends_raw");o.remove("stored_reuse_raw");
 }
 let steps=super::groups::clean_steps(&clean)?;let order=super::groups::topology(&steps)?;
 let mut nodes=BTreeMap::new();
 for s in steps{
  let entry=token(&s["entrypoint_id"])?.to_owned();
  // Current catalog gates still required; the future adapter must additionally
  // rerun the full physical review and environment check before each process action.
  if !c.query_row("SELECT EXISTS(SELECT 1 FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id JOIN assets a ON a.id=d.asset_id WHERE e.id=? AND e.requires_review=0 AND e.role IN('primary','secondary','api','cli','train') AND e.pre_launch_hook IS NULL AND e.post_launch_hook IS NULL AND d.is_archived=0 AND a.archive_status='active')",[&entry],|r|r.get::<_,bool>(0))?{return Err(blocked("组入口已锁定、归档、含钩子或不是日常入口。"))}
  let exact:String=c.query_row("SELECT json_array(e.role,e.kind,e.program_path,e.args_json,e.working_dir,e.env_id,e.env_vars_json,e.env_secret_keys_json,e.target_file_id,e.expected_port,e.readiness_probe_json,e.exit_policy,e.created_by,d.id,d.root_path,d.canonical_path,d.volume_id,d.root_dir_file_id,d.asset_id,d.revision,a.revision) FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id JOIN assets a ON a.id=d.asset_id WHERE e.id=?",[&entry],|r|r.get(0))?;
  let config_digest=hash(&json!(exact));
  nodes.insert(token(&s["id"])?.to_owned(),Node{entry,config_digest,deps:s["depends_on"].as_array().ok_or_else(bad)?.iter().map(|x|token(x).map(str::to_owned)).collect::<R<_>>()?,may_reuse:s["reuse_if_ready"].as_bool().ok_or_else(bad)?,attempts:0,phase:Phase::Pending});
 }
 Ok((fingerprint,order,nodes))
}
fn load(c:&Connection,id:&str)->R<Run>{
 let raw:String=c.query_row("SELECT detail_json FROM operation_journal WHERE id=? AND operation_type=? AND status IN('in_progress','completed') AND length(CAST(detail_json AS BLOB))<=131072",params![id,OP],|r|r.get(0)).optional()?.ok_or_else(||blocked("没有可核对的组运行日志。"))?;
 serde_json::from_str(&raw).map_err(|_|blocked("组运行日志结构无效；禁止重建猜测状态。"))
}
fn fresh(c:&Connection,r:&Run)->R<()>{
 let(h,order,current)=graph(c,&r.group)?;
 if h!=r.graph_hash||order!=r.order||current.len()!=r.nodes.len()||r.nodes.iter().any(|(id,n)|current.get(id).is_none_or(|m|m.entry!=n.entry||m.config_digest!=n.config_digest||m.deps!=n.deps||m.may_reuse!=n.may_reuse)){return Err(blocked("组合配置或入口已变化；旧协调状态保留，不恢复、不重启。"))}
 Ok(())
}
fn create(c:&mut Connection,group:&str,expected_revision:i64)->R<String>{
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if rev(&t)?!=expected_revision{return Err(stale())}
 let(h,order,nodes)=graph(&t,group)?;
 // Keep outstanding group coordination visible; no concurrent duplicate run
 // until the future recovery layer has deliberately resolved it.
 if t.query_row("SELECT EXISTS(SELECT 1 FROM operation_journal WHERE operation_type=? AND status='in_progress' AND CASE WHEN json_valid(detail_json) THEN json_extract(detail_json,'$.group')=? ELSE 1 END)",params![OP,group],|r|r.get::<_,bool>(0))?{return Err(blocked("本组已有待核对运行状态。"))}
 let id=migration::fresh_id()?;let value=serde_json::to_string(&Run{group:group.into(),graph_hash:h,epoch:0,order,nodes,history:vec![]}).map_err(|_|bad())?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,?,0,'in_progress',?,datetime('now'),datetime('now'))",params![&id,OP,value])?;t.commit()?;Ok(id)
}
fn observation(r:&Run,run:&str,step:&str,proof:&ReadyNow)->bool{
 r.nodes.get(step).is_some_and(|n|proof.run==run&&proof.epoch==r.epoch&&proof.step==step&&proof.entry==n.entry&&proof.birth.valid())
}
fn deps_ready(r:&Run,run:&str,step:&str,proofs:&[ReadyNow])->bool{
 // Exact graph ancestors, not an arbitrary list of open ports.
 let Some(node)=r.nodes.get(step)else{return false};
 let mut todo=node.deps.clone();let mut checked=BTreeSet::new();
 if proofs.len()>64{return false}
 while let Some(id)=todo.pop(){
  if !checked.insert(id.clone()){continue}
  let Some(n)=r.nodes.get(&id)else{return false};
  let Phase::Ready{birth,..}=&n.phase else{return false};
  let hits=proofs.iter().filter(|p|p.step==id).collect::<Vec<_>>();
  if hits.len()!=1||!observation(r,run,&id,hits[0])||birth!=&hits[0].birth{return false}
  todo.extend(n.deps.clone());
 }
 true
}
fn apply(c:&mut Connection,id:&str,expected:Epoch,step:&str,event:Event,proofs:&[ReadyNow])->R<Run>{
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let mut r=load(&t,id)?;
 if r.epoch!=expected{return Err(stale())}
 if r.history.len()>=1024{return Err(blocked("本轮协调转换达到记录上限；禁止丢弃历史以继续启动。"))}
 fresh(&t,&r)?;
 let n=r.nodes.get(step).ok_or_else(||blocked("未知组合步骤。"))?;
 let unique=|birth:&Birth|!r.nodes.iter().any(|(k,n)|k!=step&&matches!(&n.phase,Phase::Owned{birth:b}|Phase::Ready{birth:b,..} if b.pid==birth.pid&&b.start==birth.start));

 let next=match (&n.phase,event){
  (Phase::Pending,Event::Reserve{absence_run,absence_epoch}) if absence_run==id&&absence_epoch==expected&&deps_ready(&r,id,step,proofs)=>Phase::Reserved,
  (Phase::Pending,Event::Reuse(proof)) if n.may_reuse&&unique(&proof.birth)&&observation(&r,id,step,&proof)&&deps_ready(&r,id,step,proofs)=>Phase::Ready{birth:proof.birth,reused:true},
  (Phase::Reserved,Event::Attach(birth)) if birth.valid()&&unique(&birth)=>Phase::Owned{birth},
  (Phase::Owned{birth},Event::Ready(p)) if observation(&r,id,step,&p)&&&p.birth==birth=>Phase::Ready{birth:birth.clone(),reused:false},
  (Phase::Reserved,Event::NoSpawnVerified)=>Phase::FailedClean,
  (Phase::Owned{birth},Event::OwnedCleanupVerified(b)) if birth==&b=>Phase::FailedClean,
  (Phase::Reserved|Phase::Owned{..},Event::HoldUnverified)=>Phase::Unverified,
  (Phase::FailedClean,Event::Retry)=>Phase::Pending,
  _=>return Err(blocked("步骤状态、运行身份、前置就绪或清理证据不足；不启动、重启或停止任何其他步骤。"))
 };
 let n=r.nodes.get_mut(step).ok_or_else(bad)?;
 if matches!(next,Phase::Reserved){n.attempts=n.attempts.checked_add(1).ok_or_else(bad)?;}
 let from=phase_code(&n.phase).to_owned();let to=phase_code(&next).to_owned();
 n.phase=next;r.epoch=r.epoch.checked_add(1).ok_or_else(bad)?;
 r.history.push(Transition{epoch:r.epoch,step:step.into(),from,to});
 let step_index=i64::try_from(r.epoch).map_err(|_|bad())?;
 // Historical ready is not group completion or live status. Leave journal
 // in-progress until a future recovery owner explicitly resolves it.
 let value=serde_json::to_string(&r).map_err(|_|bad())?;if value.len()>131072{return Err(bad())}
 if t.execute("UPDATE operation_journal SET step_index=?,detail_json=?,updated_at=datetime('now') WHERE id=? AND operation_type=? AND status='in_progress' AND step_index=?",params![step_index,value,id,OP,i64::try_from(expected).map_err(|_|bad())?])?!=1{return Err(stale())}
 t.commit()?;Ok(r)
}
/// History/diagnostics only. Nothing in this DTO authorizes I/O.
fn diagnostic(r:&Run)->Value{
 json!({"epoch":r.epoch,"execution_supported":false,"steps":r.order.iter().map(|id|{
  let n=&r.nodes[id];let message=match &n.phase{
   Phase::Pending=>"等待依赖与本轮身份核验",
   Phase::Reserved=>"已预留但未核实启动结果；禁止重复启动",
   Phase::Owned{..}=>"已记录本轮身份；等待可信就绪",
   Phase::Ready{reused:true,..}=>"曾观察到共享入口就绪，继续前须重新核实；不重启",
   Phase::Ready{reused:false,..}=>"曾观察到本轮入口就绪，继续前须重新核实",
   Phase::FailedClean=>"失败，已核实本轮清理；可单独重试",
   Phase::Unverified=>"启动或子进程状态不明；禁止重试或启动下游",
  };
  json!({"step":id,"attempts":n.attempts,"message":message,"historical_phase":phase_code(&n.phase),"live_ready_verified":false})
 }).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests{
 use super::*;
 fn schema(c:&Connection){
  c.execute_batch(include_str!("../../../migrations/001.sql")).unwrap();
  c.execute_batch("PRAGMA foreign_keys=ON; INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('a','a','Inert fixture','project','now','now'); INSERT INTO deployments(id,asset_id,label,delivery_form,created_at,updated_at) VALUES('d','a','Synthetic','unknown','now','now'); INSERT INTO launch_groups(id,name,created_at) VALUES('g','Model API Front','now');").unwrap();
  for (id,step,dep,order,reuse) in [("model","m","[]",1,1),("api","b","[\"m\"]",2,0),("front","f","[\"b\"]",3,0)]{
   c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,created_by,created_at,updated_at) VALUES(?,'d',?,'primary','executable','inert-do-not-run','user','now','now')",[id,id]).unwrap();
   c.execute("INSERT INTO launch_group_steps(id,group_id,entrypoint_id,step_order,depends_on_json,reuse_if_ready) VALUES(?,'g',?,?,?,?)",params![step,id,order,dep,reuse]).unwrap();
  }
 }
 fn birth(pid:u32)->Birth{Birth{pid,start:42+pid as u64,cmdline_sha256:"a".repeat(64)}}
 fn ready(id:&str,r:&Run,step:&str,b:Birth)->ReadyNow{ReadyNow{run:id.into(),epoch:r.epoch,step:step.into(),entry:r.nodes[step].entry.clone(),birth:b}}
 fn reserve(id:&str,r:&Run)->Event{Event::Reserve{absence_run:id.into(),absence_epoch:r.epoch}}
 fn counts(c:&Connection)->(i64,i64){(c.query_row("SELECT count(*) FROM runtime_instances",[],|r|r.get(0)).unwrap(),c.query_row("SELECT count(*) FROM launch_logs",[],|r|r.get(0)).unwrap())}
 #[test]fn runtime_group_scheduler_real_sql_dag(){ 
  // Separate connections on actual SQLite file demonstrate persistence; never
  // start any executable. Keep fixture for evidence outside original roots.
  let root=std::env::var("PANDIAN_GROUP_EVIDENCE_DIR").unwrap_or_else(|_|std::env::temp_dir().to_string_lossy().into_owned());
  let path=Path::new(&root).join(format!("pd-group-{}.sqlite3",migration::fresh_id().unwrap()));
  let mut c=Connection::open(&path).unwrap();schema(&c);let start=rev(&c).unwrap();let id=create(&mut c,"g",start).unwrap();
  let mut r=load(&c,&id).unwrap();let m=birth(20);let b=birth(30);let f=birth(40);
  assert!(create(&mut c,"g",start).is_err());
  assert!(apply(&mut c,&id,r.epoch,"f",reserve(&id,&r),&[]).is_err()); 
  let mp=ready(&id,&r,"m",m.clone());r=apply(&mut c,&id,r.epoch,"m",Event::Reuse(mp.clone()),&[]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"b",reserve(&id,&r),&[mp.clone()]).is_err()); // prior epoch
  assert!(apply(&mut c,&id,r.epoch,"b",reserve(&id,&r),&[ready(&id,&r,"m",birth(99))]).is_err());
  r=apply(&mut c,&id,r.epoch,"b",reserve(&id,&r),&[ready(&id,&r,"m",m.clone())]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"b",Event::Attach(m.clone()),&[]).is_err()); // cannot reuse the shared PID as the new backend
  r=apply(&mut c,&id,r.epoch,"b",Event::Attach(b.clone()),&[]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"b",Event::OwnedCleanupVerified(f.clone()),&[]).is_err());
  r=apply(&mut c,&id,r.epoch,"b",Event::OwnedCleanupVerified(b.clone()),&[]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"f",reserve(&id,&r),&[ready(&id,&r,"m",m.clone())]).is_err());
  assert!(apply(&mut c,&id,r.epoch,"m",Event::Retry,&[]).is_err());
  drop(c);let mut c=Connection::open(&path).unwrap();r=load(&c,&id).unwrap();assert_eq!(r.nodes["b"].phase,Phase::FailedClean);
  r=apply(&mut c,&id,r.epoch,"b",Event::Retry,&[]).unwrap();
  r=apply(&mut c,&id,r.epoch,"b",reserve(&id,&r),&[ready(&id,&r,"m",m.clone())]).unwrap();
  let replacement=birth(31);r=apply(&mut c,&id,r.epoch,"b",Event::Attach(replacement.clone()),&[]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"b",Event::Ready(ready(&id,&r,"b",b.clone())),&[]).is_err());
  r=apply(&mut c,&id,r.epoch,"b",Event::Ready(ready(&id,&r,"b",replacement.clone())),&[]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"f",reserve(&id,&r),&[ready(&id,&r,"b",replacement.clone())]).is_err()); // transitive dependency
  r=apply(&mut c,&id,r.epoch,"f",reserve(&id,&r),&[ready(&id,&r,"m",m.clone()),ready(&id,&r,"b",replacement.clone())]).unwrap();
  r=apply(&mut c,&id,r.epoch,"f",Event::Attach(f.clone()),&[]).unwrap();
  r=apply(&mut c,&id,r.epoch,"f",Event::Ready(ready(&id,&r,"f",f)),&[]).unwrap();
  assert_eq!(r.nodes["m"].attempts,0);assert_eq!(r.nodes["m"].phase,Phase::Ready{birth:m,reused:true});
  assert_eq!(r.nodes["b"].attempts,2);assert_eq!(r.nodes["f"].attempts,1);
  assert_eq!(r.history.iter().filter(|e|e.step=="m").count(),1);
  assert_eq!(r.history.iter().filter(|e|e.step=="b"&&e.to=="reserved").count(),2);
  assert_eq!(r.history.iter().filter(|e|e.step=="b"&&e.to=="failed_clean").count(),1);
  assert_eq!(counts(&c),(0,0));
  println!("real sqlite persisted/reopened, model reused0 starts, backend2, frontend1, stale/incorrect identity and transitive missing readiness denied: {}",diagnostic(&r));
  println!("evidence: {}",path.display());
 }
 #[test]fn runtime_group_scheduler_unverified_crash_and_graph_change(){
  let root=std::env::var("PANDIAN_GROUP_EVIDENCE_DIR").unwrap_or_else(|_|std::env::temp_dir().to_string_lossy().into_owned());
  let path=Path::new(&root).join(format!("pd-group-{}.sqlite3",migration::fresh_id().unwrap()));
  let mut c=Connection::open(&path).unwrap();schema(&c);let start=rev(&c).unwrap();let id=create(&mut c,"g",start).unwrap();
  let mut r=load(&c,&id).unwrap();r=apply(&mut c,&id,r.epoch,"m",reserve(&id,&r),&[]).unwrap();
  drop(c);let mut c=Connection::open(&path).unwrap();r=load(&c,&id).unwrap();
  assert_eq!(r.nodes["m"].phase,Phase::Reserved);
  assert!(apply(&mut c,&id,r.epoch,"m",reserve(&id,&r),&[]).is_err());assert!(apply(&mut c,&id,r.epoch,"m",Event::Retry,&[]).is_err());
  let old_epoch=r.epoch;
  r=apply(&mut c,&id,r.epoch,"m",Event::HoldUnverified,&[]).unwrap();
  assert!(apply(&mut c,&id,old_epoch,"m",Event::NoSpawnVerified,&[]).is_err());
  assert!(apply(&mut c,&id,r.epoch,"m",Event::NoSpawnVerified,&[]).is_err());
  assert!(apply(&mut c,&id,r.epoch,"b",reserve(&id,&r),&[ready(&id,&r,"m",birth(60))]).is_err());
  assert!(create(&mut c,"g",start).is_err());assert_eq!(counts(&c),(0,0));
  fresh(&c,&r).unwrap();
  c.execute("UPDATE entrypoints SET requires_review=1 WHERE id='api'",[]).unwrap();
  assert!(fresh(&c,&r).is_err());
  assert!(apply(&mut c,&id,r.epoch,"m",Event::Retry,&[]).is_err());
  c.execute("UPDATE entrypoints SET requires_review=0,args_json='[1]' WHERE id='api'",[]).unwrap();
  assert!(fresh(&c,&r).is_err());c.execute("UPDATE entrypoints SET args_json='[]' WHERE id='api'",[]).unwrap();
  fresh(&c,&r).unwrap();
  c.execute("UPDATE launch_group_steps SET step_order=70 WHERE id='f'",[]).unwrap();
  assert!(fresh(&c,&r).is_err());
  assert!(apply(&mut c,&id,r.epoch,"m",Event::Retry,&[]).is_err());
  assert_eq!(load(&c,&id).unwrap().epoch,r.epoch);
  println!("unresolved owned/spawn/crash holds, stale graph/lock denied, actual journals preserved: {}; evidence {}",diagnostic(&r),path.display());
 }
 #[test]fn runtime_group_scheduler_no_reuse_unauthorized_and_retry_before_spawn(){
  let root=std::env::var("PANDIAN_GROUP_EVIDENCE_DIR").unwrap_or_else(|_|std::env::temp_dir().to_string_lossy().into_owned());
  let path=Path::new(&root).join(format!("pd-group-{}.sqlite3",migration::fresh_id().unwrap()));
  let mut c=Connection::open(&path).unwrap();schema(&c);
  c.execute("UPDATE launch_group_steps SET reuse_if_ready=0 WHERE id='m'",[]).unwrap();
  let rev=rev(&c).unwrap();let id=create(&mut c,"g",rev).unwrap();let mut r=load(&c,&id).unwrap();
  let p=ready(&id,&r,"m",birth(80));
  assert!(apply(&mut c,&id,r.epoch,"m",Event::Reuse(p),&[]).is_err());
  assert!(apply(&mut c,&id,r.epoch,"m",Event::Reserve{absence_run:"wrong-run".into(),absence_epoch:r.epoch},&[]).is_err());
  r=apply(&mut c,&id,r.epoch,"m",reserve(&id,&r),&[]).unwrap();
  r=apply(&mut c,&id,r.epoch,"m",Event::NoSpawnVerified,&[]).unwrap();
  assert!(apply(&mut c,&id,r.epoch,"b",reserve(&id,&r),&[]).is_err());
  r=apply(&mut c,&id,r.epoch,"m",Event::Retry,&[]).unwrap();
  assert_eq!(r.nodes["m"].phase,Phase::Pending);assert_eq!(r.nodes["m"].attempts,1);
  assert_eq!(r.nodes["b"].attempts,0);assert_eq!(r.nodes["f"].attempts,0);assert_eq!(counts(&c),(0,0));
  println!("reuse denied when unchecked, wrong-run proof denied, confirmed no-spawn failure only explicit local retry: {} ; evidence {}",diagnostic(&r),path.display());
 }

}

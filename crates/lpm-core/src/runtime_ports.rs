//! V97 explicit user-declared loopback TCP parameter mapping and safe port
//! observation. This does not authenticate arbitrary third-party bind behavior.
use super::*;
fn binding_error()->CoreError{err("ERR_PORT_BINDING_UNVERIFIED","端口能力未明确核对。仅支持TCP字面127.0.0.1或::1，用户明确声明实际地址与数字参数位置且原值一致。不会猜测或改真实配置。")}
fn port_number(v:&Value)->R<u16>{v.as_u64().filter(|n|(1..=65535).contains(n)).map(|n|n as u16).ok_or_else(binding_error)}
pub(super)fn validate(v:&Value,args:&Value,expected:Option<i64>)->R<Value>{
 keys(v,&["protocol","address","port","port_arg_index","address_arg_index","allow_override","user_declared"])?;
 let address=v["address"].as_str().filter(|x|matches!(*x,"127.0.0.1"|"::1")).ok_or_else(binding_error)?;
 let port=port_number(&v["port"])?;
 if v["protocol"]!="tcp"||v["allow_override"]!=true||v["user_declared"]!=true||expected.is_some_and(|x|x!=i64::from(port)){return Err(binding_error())}
 let a=args.as_array().ok_or_else(binding_error)?;
 let pi=v["port_arg_index"].as_u64().filter(|x|*x<a.len() as u64).ok_or_else(binding_error)? as usize;
 let ai=v["address_arg_index"].as_u64().filter(|x|*x<a.len() as u64).ok_or_else(binding_error)? as usize;
 if pi==ai||a[pi].as_str()!=Some(port.to_string().as_str())||a[ai].as_str()!=Some(address){return Err(binding_error())}
 Ok(json!({"protocol":"tcp","address":address,"port":port,"port_arg_index":pi,"address_arg_index":ai,"allow_override":true,"user_declared":true}))
}
/// Only this exact digit slot may change; address, every other arg, entry and
/// all physical receipts are preserved. Script argv has one explicit prefix.
pub(super)fn changed_plan(base:&Value,new_port:&Value,temporary:bool)->R<Value>{
 let p=port_number(new_port)?;let old=validate(&base["port_binding"],&base["args"],None)?;
 let orig=port_number(&old["port"])?;if orig==p{return Err(err("ERR_VALIDATION","新端口和已保存端口相同；直接使用原端口预览。"))}
 let mut new=base.clone();let pi=old["port_arg_index"].as_u64().unwrap() as usize;let ai=old["address_arg_index"].as_u64().unwrap() as usize;
 let args=base["args"].as_array().ok_or_else(binding_error)?;let argv=base["argv"].as_array().ok_or_else(binding_error)?;
 let offset=argv.len().checked_sub(args.len()).filter(|x|*x<=1).ok_or_else(binding_error)?;
 if argv[offset..]!=args[..]||argv[offset+pi].as_str()!=Some(orig.to_string().as_str())||argv[offset+ai]!=old["address"]{return Err(binding_error())}
 new["args"][pi]=json!(p.to_string());new["argv"][offset+pi]=json!(p.to_string());new["port_binding"]=old;new["port_binding"]["port"]=json!(p);
 if temporary{new["port_override"]=json!({"temporary":true,"original_port":orig,"effective_port":p,"argv_index":offset+pi});}
 Ok(new)
}
#[derive(Clone,Debug)]enum Observation{Available,Conflict(Option<u16>),Unknown(i32),Unsupported}
fn observe_with(port:u16,address:&str,mut bind:impl FnMut(&str,u16)->Result<u16,i32>)->Observation{
 match bind(address,port){Ok(n) if n==port=>Observation::Available,Err(10048)=>Observation::Conflict(bind(address,0).ok().filter(|p|*p!=0&&*p!=port)),Err(n)=>Observation::Unknown(n),_=>Observation::Unknown(0)}
}
fn observation(plan:&Value)->R<Observation>{
 let binding=validate(&plan["port_binding"],&plan["args"],None)?;
 let port=port_number(&binding["port"])?;let address=binding["address"].as_str().ok_or_else(binding_error)?;
 #[cfg(windows)]{Ok(observe_with(port,address,lpm_os_win::port_probe::exclusive_bind))}
 #[cfg(not(windows))]{let _=(port,address);Ok(Observation::Unsupported)}
}
fn observation_json(o:Observation)->Value{
 match o{
  Observation::Available=>json!({"state":"available_at_probe","can_attempt":true,"reserved":false,"message":"此刻本回环TCP地址可独占绑定；探测已释放，不保证实际启动。"}),
  Observation::Conflict(p)=>json!({"state":"conflict","code":"ERR_PORT_CONFLICT","os_error":10048,"can_attempt":false,"suggested_port":p,"reserved":false,"choices":["temporary","permanent","cancel"],"message":"此刻端口被占用或尚未释放；不会启动或停止任何原占用者。建议端口未预留，可选择临时换口、永久记录或取消。"}),
  Observation::Unknown(e)=>json!({"state":"unknown","code":"ERR_PORT_BIND_UNVERIFIED","os_error":e,"can_attempt":false,"reserved":false,"message":"端口无法核实独占绑定（可能是保留、权限或其他原因）。未推断占用者，不会启动。"}),
  Observation::Unsupported=>json!({"state":"platform_unavailable","can_attempt":false,"reserved":false,"message":"本平台不具备Windows独占端口探测，不代表端口占用或可用。"}),
 }
}
pub(super)fn probe(plan:&Value)->R<Value>{
 if plan["port_binding"].is_null(){return Ok(json!({"state":"not_configured","can_attempt":true}))}
 Ok(observation_json(observation(plan)?))
}
pub(super)fn require_free(plan:&Value)->R<()>{
 let p=probe(plan)?;
 match p["state"].as_str(){
  Some("not_configured"|"available_at_probe")=>Ok(()),
  Some("conflict")=>Err(err("ERR_PORT_CONFLICT",&format!("端口被占用或尚未释放；未启动未监管程序，未干预原占用者。建议端口：{}（未保留）；选择临时/永久换口或取消。",p["suggested_port"].as_u64().map(|x|x.to_string()).unwrap_or("未取得".into())))),
  _=>Err(err("ERR_PORT_BIND_UNVERIFIED","端口独占绑定无法核实；没有允许入口继续执行。"))
 }
}
fn permanent_plan(c:&Connection,data:&Path,p:&Value,undo:bool)->R<(i64,Value,Value,Option<String>)>{
 let id=token(&p["entrypoint_id"])?;let r=rev(c)?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let old=checked(c,data,id)?;super::supervised::active(c,id)?;
 let (new_port,undo_id,old_hash)=if undo{
  let j=token(&p["journal_id"])?;let raw:String=c.query_row("SELECT detail_json FROM operation_journal WHERE id=? AND operation_type='runtime.port_change' AND status='completed'",[j],|v|v.get(0)).optional()?.ok_or_else(||err("ERR_NOT_FOUND","没有可撤回的端口修改"))?;
  let a=json_field(raw)?;if a["entrypoint_id"]!=id||a["after_revision"].as_i64()!=Some(r)||a["after_plan_hash"]!=hash(&old)||a["undone"]==true{return Err(stale())}
  (a["old_port"].clone(),Some(j.to_owned()),Some(a["before_plan_hash"].as_str().ok_or_else(bad)?.to_owned()))
 }else{(p["new_port"].clone(),None,None)};
 let new=changed_plan(&old,&new_port,false)?;if old_hash.is_some_and(|h|h!=hash(&new)){return Err(stale())}Ok((r,old,new,undo_id))
}
pub(super)fn permanent(data:&Path,p:&Value,apply:bool,undo:bool)->R<Value>{
 if undo{keys(p,&["entrypoint_id","expected_revision","journal_id","digest","confirm"])?}else{keys(p,&["entrypoint_id","expected_revision","new_port","digest","confirm"])?}
 if apply&&p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先预览并明确确认台账端口修改，不会启动或编辑真实配置。"))}
 let mut c=connection(data,apply)?;current(&c)?;let t=c.transaction_with_behavior(if apply{TransactionBehavior::Immediate}else{TransactionBehavior::Deferred})?;
 let(r,old,new,undo_id)=permanent_plan(&t,data,p,undo)?;
 let digest=hash(&json!(["runtime_port_ledger_v97",r,old,new,undo_id]));
 if !apply{return Ok(json!({"revision":r,"digest":digest,"before":old,"after":new,"will_launch":false,"will_edit_disk":false,"port_reserved":false}))}
 if p["digest"]!=digest{return Err(stale())}let id=old["entrypoint_id"].as_str().ok_or_else(bad)?;
 if t.execute("UPDATE entrypoints SET expected_port=?,args_json=?,updated_at=datetime('now') WHERE id=?",params![new["port_binding"]["port"].as_i64(),new["args"].to_string(),id])?!=1{return Err(stale())}
 if t.execute("UPDATE entry_runtime_intent SET review_json=?,reviewed_at=datetime('now') WHERE entrypoint_id=?",params![new.to_string(),id])?!=1{return Err(stale())}
 let n=r.checked_add(1).ok_or_else(bad)?;let j=migration::fresh_id()?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[n])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,?,1,'completed',?,datetime('now'),datetime('now'))",params![j,if undo{"runtime.port_undo"}else{"runtime.port_change"},json!({"entrypoint_id":id,"old_port":old["port_binding"]["port"],"new_port":new["port_binding"]["port"],"before_plan_hash":hash(&old),"after_plan_hash":hash(&new),"after_revision":n,"undo_of":undo_id,"will_launch":false,"will_edit_disk":false}).to_string()])?;
 if let Some(old)=undo_id{if t.execute("UPDATE operation_journal SET detail_json=json_set(detail_json,'$.undone',json('true')),updated_at=datetime('now') WHERE id=? AND operation_type='runtime.port_change'",[old])?!=1{return Err(stale())}}
 t.commit()?;Ok(json!({"journal_id":j,"revision":n,"entrypoint_id":id,"port":new["port_binding"]["port"],"will_launch":false,"will_edit_disk":false,"port_reserved":false}))
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn observation_distinguishes_conflict_permission_unknown_and_suggestion(){
  let mut calls=vec![];let result=observe_with(7860,"127.0.0.1",|a,p|{calls.push((a.to_owned(),p));if p==7860{Err(10048)}else{Ok(43210)}});
  assert!(matches!(result,Observation::Conflict(Some(43210))));assert_eq!(calls,[("127.0.0.1".into(),7860),("127.0.0.1".into(),0)]);
  let result=observation_json(observe_with(7860,"::1",|_,p|{assert_eq!(p,7860);Err(10013)}));assert_eq!(result["state"],"unknown");assert_eq!(result["code"],"ERR_PORT_BIND_UNVERIFIED");assert_eq!(result["os_error"],10013);
  assert!(matches!(observe_with(1234,"127.0.0.1",|_,p|Ok(p)),Observation::Available));
  assert!(matches!(observe_with(1234,"127.0.0.1",|_,_|Err(10049)),Observation::Unknown(10049)));
 }
 #[cfg(target_os="linux")]
 #[test]fn actual_self_owned_loopback_bind_no_network_data(){
  use std::net::{TcpListener,Ipv4Addr};
  fn unix_bind(port:u16)->Result<u16,i32>{
   use std::{mem::{size_of,zeroed},os::fd::{FromRawFd,OwnedFd,AsRawFd}};
   let fd=unsafe{libc::socket(libc::AF_INET,libc::SOCK_STREAM|libc::SOCK_CLOEXEC,libc::IPPROTO_TCP)};
   if fd<0{return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))}
   let fd=unsafe{OwnedFd::from_raw_fd(fd)};
   let mut a:libc::sockaddr_in=unsafe{zeroed()};a.sin_family=libc::AF_INET as u16;a.sin_port=port.to_be();a.sin_addr.s_addr=u32::from_ne_bytes([127,0,0,1]);
   if unsafe{libc::bind(fd.as_raw_fd(),(&a as *const libc::sockaddr_in).cast(),size_of::<libc::sockaddr_in>() as libc::socklen_t)}<0{return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))}
   let mut len=size_of::<libc::sockaddr_in>() as libc::socklen_t;
   if unsafe{libc::getsockname(fd.as_raw_fd(),(&mut a as *mut libc::sockaddr_in).cast(),&mut len)}<0{return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))}
   Ok(u16::from_be(a.sin_port))
  }
  let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();let p=listener.local_addr().unwrap().port();
  assert_eq!(unix_bind(p),Err(libc::EADDRINUSE));let suggestion=unix_bind(0).unwrap();assert_ne!(suggestion,p);assert_ne!(suggestion,0);assert_eq!(listener.local_addr().unwrap().port(),p);
  assert_eq!(unix_bind(p),Err(libc::EADDRINUSE));drop(listener);assert_eq!(unix_bind(p),Ok(p));
  println!("actual POSIX owned loopback listener conflict/release and ephemeral suggestion; no network data; NOT Windows SO_EXCLUSIVEADDRUSE");
 }
}

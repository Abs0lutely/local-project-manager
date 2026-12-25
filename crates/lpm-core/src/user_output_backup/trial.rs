//! Narrow true isolated trial copy from a registered verified project-file
//! backup. Distinct operation receipt and API, not catalog restore or cleanup.
use super::*;
const KIND:&str="pandian_project_file_trial_v110";
const TRIAL_OP:&str="project_file_trial_v110";
const TOKEN_OP:&str="restore";
fn dig(v:&Value)->String{hash(&json!([KIND,v]).to_string())}
fn valid_id(v:&Value)->R<&str>{v.as_str().filter(|s|s.len()==32&&s.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c))).ok_or_else(invalid)}
fn valid_digest(v:&Value)->R<&str>{v.as_str().filter(|s|s.len()==64&&s.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c))).ok_or_else(invalid)}
fn request(p:&Value)->R<Value>{
 scan_jobs::object(p,&["backup_id","receipt_digest","target_parent","target_name","expected_revision","confirm_read"])?;
 if p["confirm_read"]!=true{return Err(conf())}valid_id(&p["backup_id"])?;valid_digest(&p["receipt_digest"])?;parent(&p["target_parent"])?;leaf(&p["target_name"])?;expected(p)?;
 Ok(p.clone())
}
fn observe(data:&Path,p:&Value,except:Option<&str>)->R<Value>{
 let id=valid_id(&p["backup_id"])?;let rev=expected(p)?;let target=Path::new(parent(&p["target_parent"])?);let name=leaf(&p["target_name"])?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;
 if active(&t,except)?||stopped(&t,except)||space_analysis::revision(&t)?!=rev{return Err(stale())}
 let (m,_,trial)=receipt(&t,id)?;
 if trial||hash(&m.to_string())!=valid_digest(&p["receipt_digest"])?{return Err(stale())}
 let (_,_,_,original)=super::read(&t,id)?;let oldroot=original["plan"]["deployment"]["path"].as_str().ok_or_else(stale)?;
 let oldid=&original["plan"]["source"]["source_chain"]["chain"].as_array().and_then(|x|x.last()).ok_or_else(stale)?;
 let target_path=target.join(name).to_string_lossy().replace('\\',"/");
 // No target within/above the original recorded deployment. Its current
 // location need not be readable; an original file is never opened.
 if inside(&target_path,oldroot)||inside(oldroot,target.to_str().ok_or_else(invalid)?){return Err(denied())}
 dest_guard(&t,&target_path,None)?;t.commit()?;drop(c);
 let from=&m["target"];let from_parent=Path::new(parent(&from["parent"])?);
 let size=from["proof"]["size_bytes"].as_u64().filter(|n|*n<=copy::MAX_BYTES as u64).ok_or_else(stale)?;
 let target_id=pandian_scanner::observe_item_identity(target).ok_or_else(denied)?;
 scope(data,target,target_id["volume_id"].as_str().ok_or_else(denied)?,from_parent)?;
 let to=copy::observe_trial_target(target,name,size).map_err(|_|denied())?;
 if to["parent_identity"]!=target_id||to["parent_chain"]["chain"].as_array().is_none_or(|a|a.contains(oldid)){return Err(stale())}
 let f=json!({"stamp":from["stamp"],"physical":{"identity":from["stamp"]["identity"],"size_bytes":size,"link_count":1}});
 let c=connection(data,false)?;let from_ob=copy::observe_trial_source(from_parent,leaf(&from["leaf"])?,&f,&from["parent_chain"],&from["proof"],|_|stopped(&c,except)).map_err(|_|stale())?;drop(c);
 if from_ob["file"]["stamp"]!=from["stamp"]||from_ob["proof"]!=from["proof"]{return Err(stale())}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;
 let (again,_,trial)=receipt(&t,id)?;
 if trial||again!=m||active(&t,except)?||stopped(&t,except)||space_analysis::revision(&t)?!=rev{return Err(stale())}
 dest_guard(&t,&target_path,Some(&to["parent_chain"]["chain"]))?;t.commit()?;
 Ok(json!({"format":KIND,"request":p,"backup_manifest":m,"source_file":f,"source":from_ob,"target":{"parent_chain":to["parent_chain"],"parent_identity":target_id,"leaf":name,"require_empty":true,"required_minimum":to["required_minimum"]},"destination":target_path,"same_volume":target_id["volume_id"]==from["stamp"]["identity"]["volume_id"],"available_at_preview":to["available_bytes"],"physical_disk_independence_verified":false}))
}
pub fn preview(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 let req=request(p)?;let _g=crate::metadata_guard::acquire(data)?;let observed=observe(data,&req,None)?;let plan=stable(&observed);if plan.to_string().len()>256*1024{return Err(invalid())}let rev=expected(&req)?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if active(&t,None)?||space_analysis::revision(&t)?!=rev||receipt(&t,valid_id(&req["backup_id"])?)?.2{return Err(stale())}
 let mut bytes=[0u8;32];getrandom::getrandom(&mut bytes).map_err(|_|denied())?;let tk=bytes.iter().map(|x|format!("{x:02x}")).collect::<String>();
 t.execute("INSERT INTO confirm_tokens(token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,created_at) VALUES(?,?,?,?,?,?,?,datetime('now','+900 seconds'),datetime('now'))",params![hash(&tk),TOKEN_OP,actor.as_str(),std::process::id(),dig(&plan),rev,plan.to_string()])?;t.commit()?;
 Ok(json!({"confirm_token":tk,"preview":observed,"expires_in_seconds":900,"actual_trial_completed":false,"no_target_written":true,"not_catalog_restore":true,"no_original_restore":true}))
}
fn validated(c:&Connection,h:&str)->R<Value>{
 let raw:Option<(String,String,i64)>=c.query_row("SELECT preview_summary_json,payload_hash,preview_revision FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now') AND length(CAST(preview_summary_json AS BLOB))<=262144",params![h,TOKEN_OP],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
 let (p,hash,rev)=raw.ok_or_else(conf)?;let v:Value=serde_json::from_str(&p).map_err(|_|conf())?;
 if v["format"]!=KIND||dig(&v)!=hash||v["request"]["expected_revision"].as_i64()!=Some(rev){return Err(conf())}request(&v["request"])?;Ok(v)
}
pub fn discard(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["confirm_token"])?;let h=hash(token(p)?);let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 validated(&t,&h)?;if t.execute("UPDATE confirm_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now')",params![h,TOKEN_OP])?!=1{return Err(conf())}
 t.commit()?;Ok(json!({"discarded":true,"target_written":false,"task_created":false}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["confirm_token"])?;let h=hash(token(p)?);let _g=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;let old=validated(&c,&h)?;drop(c);let obs=observe(data,&old["request"],None)?;if stable(&obs)!=old{return Err(stale())}
 let id=scan_jobs::fresh_id()?;let rev=expected(&old["request"])?;let bid=valid_id(&old["request"]["backup_id"])?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if validated(&t,&h)?!=old||space_analysis::revision(&t)?!=rev||active(&t,None)?||receipt(&t,bid)?.2{return Err(stale())}
 if t.execute("UPDATE confirm_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now')",params![h,TOKEN_OP])?!=1{return Err(conf())}
 let cp=json!({"kind":KIND,"plan":old,"plan_hash":dig(&old),"token_hash":h,"result":null,"reason":null,"cancel_checkpoint_bytes":null});
 t.execute("INSERT INTO tasks(id,task_type,status,progress_done,progress_total,checkpoint_json,started_at) VALUES(?,'backup','queued',0,?,?,datetime('now'))",params![id,old["source"]["proof"]["size_bytes"].as_u64().ok_or_else(stale)?,cp.to_string()])?;
 let j=json!({"plan":old,"plan_hash":cp["plan_hash"],"backup_id":bid,"actual_trial":false,"no_original_restore":true});
 t.execute("INSERT INTO operation_journal(id,task_id,operation_type,step_index,target_path,dest_path,status,detail_json,created_at,updated_at) VALUES(?,?,?,1,?,?,'pending',?,datetime('now'),datetime('now'))",params![id,id,TRIAL_OP,old["backup_manifest"]["target"]["path"].as_str(),old["destination"].as_str(),j.to_string()])?;
 t.commit()?;status(data,&json!({"task_id":id}))
}
fn read(c:&Connection,id:&str)->R<(String,bool,usize,Value)>{
 let row:Option<(String,bool,usize,String)>=c.query_row("SELECT status,cancel_requested,progress_done,checkpoint_json FROM tasks WHERE id=? AND task_type='backup' AND length(CAST(checkpoint_json AS BLOB))<=524288",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
 let (state,cancel,done,p)=row.ok_or_else(invalid)?;let v:Value=serde_json::from_str(&p).map_err(|_|invalid())?;
 if v["kind"]!=KIND||v["plan"]["format"]!=KIND||v["plan_hash"]!=dig(&v["plan"]){return Err(stale())}request(&v["plan"]["request"])?;Ok((state,cancel,done,v))
}
fn journal(c:&Connection,id:&str,v:&Value,state:&str)->R<Value>{
 let row:Option<(String,String,String,String)>=c.query_row("SELECT status,detail_json,target_path,dest_path FROM operation_journal WHERE id=? AND task_id=? AND operation_type=? AND length(CAST(detail_json AS BLOB))<=524288",params![id,id,TRIAL_OP],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
 let (s,raw,src,dst)=row.ok_or_else(stale)?;let j:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
 let h=valid_digest(&v["token_hash"])?;let tk:Option<(String,String,i64)>=c.query_row("SELECT payload_hash,preview_summary_json,preview_revision FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NOT NULL AND length(CAST(preview_summary_json AS BLOB))<=262144",params![h,TOKEN_OP],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
 let count:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='backup' AND json_valid(checkpoint_json) AND json_extract(checkpoint_json,'$.token_hash')=?",[h],|r|r.get(0))?;
 if s!=state||count!=1||j["plan"]!=v["plan"]||j["plan_hash"]!=v["plan_hash"]||j["backup_id"]!=v["plan"]["request"]["backup_id"]||j["no_original_restore"]!=true||v["plan"]["backup_manifest"]["target"]["path"]!=src||v["plan"]["destination"]!=dst||
 !tk.is_some_and(|(hash,p,rev)|json!(hash)==v["plan_hash"]&&serde_json::from_str::<Value>(&p).ok().as_ref()==Some(&v["plan"])&&v["plan"]["request"]["expected_revision"].as_i64()==Some(rev)){return Err(stale())}Ok(j)
}
fn success_result(plan:&Value,r:&Value,done:usize)->R<()>{
 let p=&r["proof"];let f=&plan["backup_manifest"]["target"];let original=&plan["backup_manifest"]["source"];
 let n=f["proof"]["size_bytes"].as_u64().ok_or_else(stale)?;
 if r["state"]!="verified"||r["target_created"]!=true||r["bytes_written"].as_u64()!=Some(n)||done as u64!=n||p["source"]!=f["proof"]||p["target"]!=f["proof"]||
 p["target_stamp"]["size"].as_u64()!=Some(n)||p["target_stamp"]["identity"].is_null()||p["target_stamp"]["identity"]==f["stamp"]["identity"]||p["target_stamp"]["identity"]==original["stamp"]["identity"]||p["target_stamp"]["identity"]["volume_id"]!=plan["target"]["parent_identity"]["volume_id"]||
 p["target_distinct_physical"]!=true||p["target_single_link"]!=true||p["direct_byte_equality"]!=true||p["unnamed_data_stream_only"]!=true||p["file_sync_all"]!=true||p["metadata_and_acl_copied"]!=false{return Err(stale())}Ok(())
}
/// A flag can be true only with an exact historically completed task,
/// prior receipt and consumed domain-specific token; never a bare SQL flag.
/// No filesystem check on history listing, and no recursion into receipt().
pub(super) fn historical_success(c:&Connection,bid:&str,manifest:&Value)->R<Value>{
 let mut q=c.prepare("SELECT id FROM operation_journal WHERE operation_type=? AND status='completed' AND target_path=? AND json_valid(detail_json) AND json_extract(detail_json,'$.backup_id')=? LIMIT 2")?;
 let ids=q.query_map(params![TRIAL_OP,manifest["target"]["path"].as_str(),bid],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [id]=ids.as_slice()else{return Err(stale())};
 let (s,can,done,v)=read(c,id)?;let j=journal(c,id,&v,"completed")?;
 if s!="completed"||can||v["reason"]!="verified"||v["plan"]["request"]["backup_id"]!=bid||v["plan"]["request"]["receipt_digest"]!=hash(&manifest.to_string())||v["plan"]["backup_manifest"]!=*manifest||j["actual_trial"]!=true||j["outcome"]!=v["result"]||j["no_cleanup"]!=true{return Err(stale())}
 success_result(&v["plan"],&v["result"],done)?;
 let at:String=c.query_row("SELECT updated_at FROM operation_journal WHERE id=? AND operation_type=? AND status='completed'",params![id,TRIAL_OP],|r|r.get(0))?;
 Ok(json!({"task_id":id,"trial_at_utc":at,"destination":v["plan"]["destination"],"historical_verified":true,"current_trial_file_not_checked":true,"original_restored":false}))
}
pub(super) fn no_unaccounted_success(c:&Connection,bid:&str)->R<()>{
 let found:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM operation_journal WHERE operation_type=? AND status='completed' AND json_valid(detail_json) AND json_extract(detail_json,'$.backup_id')=?) OR EXISTS(SELECT 1 FROM tasks WHERE task_type='backup' AND status='completed' AND json_valid(checkpoint_json) AND json_extract(checkpoint_json,'$.kind')=? AND json_extract(checkpoint_json,'$.plan.request.backup_id')=?)",params![TRIAL_OP,bid,KIND,bid],|r|r.get(0))?;
 if found{return Err(stale())}Ok(())
}
fn terminal(tx:&Connection,id:&str,v:&mut Value,state:&str,reason:&str,result:Value,done:usize,jstate:&str)->R<()>{
 v["reason"]=json!(reason);v["result"]=result;let actual=state=="completed"&&v["result"]["state"]=="verified";
 let bid=valid_id(&v["plan"]["request"]["backup_id"])?;
 if actual{
  success_result(&v["plan"],&v["result"],done)?;
  let (m,_,trial)=receipt(tx,bid)?;if trial||m!=v["plan"]["backup_manifest"]||hash(&m.to_string())!=valid_digest(&v["plan"]["request"]["receipt_digest"])?{return Err(stale())}
 }
 if tx.execute("UPDATE tasks SET status=?,progress_done=?,checkpoint_json=?,error_message=?,finished_at=datetime('now') WHERE id=? AND task_type='backup'",params![state,done,v.to_string(),if actual{None}else{Some(reason)},id])?!=1{return Err(stale())}
 let j=json!({"plan":v["plan"],"plan_hash":v["plan_hash"],"backup_id":bid,"outcome":v["result"],"actual_trial":actual,"no_original_restore":true,"no_cleanup":true});
 if tx.execute("UPDATE operation_journal SET status=?,detail_json=?,error_message=?,updated_at=datetime('now') WHERE id=? AND task_id=? AND operation_type=? AND status=?",params![if actual{"completed"}else{"failed"},j.to_string(),if actual{None}else{Some(reason)},id,id,TRIAL_OP,jstate])?!=1{return Err(stale())}
 if actual{
  if tx.execute("UPDATE backup_records SET trial_restore_ok=1 WHERE id=? AND backup_scope='project_files' AND trial_restore_ok=0",[bid])?!=1{return Err(stale())}
  historical_success(tx,bid,&v["plan"]["backup_manifest"])?;
 }
 Ok(())
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let c=connection(data,false)?;let (state,cancel,done,v)=read(&c,id)?;
 let completed=state=="completed"&&v["result"]["state"]=="verified"&&receipt(&c,valid_id(&v["plan"]["request"]["backup_id"])?)?.2;
 Ok(json!({"task_id":id,"status":state,"cancel_requested":cancel,"bytes_progress":done,"total_bytes":v["plan"]["source"]["proof"]["size_bytes"],"cancel_checkpoint_bytes":v["cancel_checkpoint_bytes"],"destination":v["plan"]["destination"],"backup_id":v["plan"]["request"]["backup_id"],"reason":v["reason"],"result":v["result"],"actual_trial_completed":completed,"historical_only":true,"original_restored":false,"no_cleanup_authorized":true}))
}
pub fn cancel(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (s,_,done,mut v)=read(&t,id)?;
 if s=="queued"{v["cancel_checkpoint_bytes"]=json!(done);journal(&t,id,&v,"pending")?;t.execute("UPDATE tasks SET cancel_requested=1 WHERE id=?",[id])?;terminal(&t,id,&mut v,"canceled","canceled_before_start",json!({"state":"not_started","target_created":false}),done,"pending")?;}
 else if s=="running"{v["cancel_checkpoint_bytes"]=json!(done);t.execute("UPDATE tasks SET status='canceling',cancel_requested=1,checkpoint_json=? WHERE id=?",params![v.to_string(),id])?;}
 t.commit()?;status(data,p)
}
pub fn run(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let guard=crate::metadata_guard::acquire(data)?;let mut c=connection(data,true)?;
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let (s,_,_,mut v)=read(&t,id)?;if s!="queued"{return Err(invalid())}journal(&t,id,&v,"pending")?;
 let rev=expected(&v["plan"]["request"])?;let bid=valid_id(&v["plan"]["request"]["backup_id"])?;
 let unexpired:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NOT NULL AND expires_at>datetime('now'))",params![v["token_hash"].as_str(),TOKEN_OP],|r|r.get(0))?;
 let stable=receipt(&t,bid).ok().is_some_and(|(m,_,trial)|!trial&&m==v["plan"]["backup_manifest"]);
 if !unexpired||!stable||active(&t,Some(id))?||space_analysis::revision(&t)?!=rev{terminal(&t,id,&mut v,"failed",if !unexpired{"ERR_CONFIRM_REQUIRED"}else{"ERR_STALE_REVISION"},json!({"state":"not_started","target_created":false}),0,"pending")?;t.commit()?;return status(data,p)}
 v["lease"]=json!({"protocol":"metadata-v1","identity":guard.digest()});
 t.execute("UPDATE tasks SET status='running',checkpoint_json=? WHERE id=?",params![v.to_string(),id])?;
 t.execute("UPDATE operation_journal SET status='in_progress',updated_at=datetime('now') WHERE id=? AND status='pending'",[id])?;t.commit()?;
 let plan=v["plan"].clone();let rq=&plan["request"];let source=&plan["backup_manifest"]["target"];
 let obs=observe(data,rq,Some(id));
 let result=if obs.as_ref().is_ok_and(|x|super::stable(x)==plan){
  let mut stop=|done:usize|->bool{let r=(||->R<bool>{let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let(s,can,_,_)=read(&t,id)?;if s!="running"||can||space_analysis::revision(&t)?!=rev{return Ok(true)}t.execute("UPDATE tasks SET progress_done=? WHERE id=? AND status='running'",params![done,id])?;t.commit()?;Ok(false)})();r.unwrap_or(true)};
  copy::copy(Path::new(parent(&source["parent"])?),leaf(&source["leaf"])?,&plan["source_file"],&plan["source"],Path::new(parent(&rq["target_parent"])?),leaf(&rq["target_name"])?,&plan["target"],&mut stop)
 }else{json!({"state":"unverified","phase":"reobserve_before_write","target_created":false,"bytes_written":0,"error_code":obs.err().map(|e|e.code).unwrap_or("ERR_STALE_REVISION"),"proof":null})};
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let(s,can,_,mut v)=read(&t,id)?;journal(&t,id,&v,"in_progress")?;
 let fresh=space_analysis::revision(&t)?==rev&&receipt(&t,valid_id(&rq["backup_id"])?).ok().is_some_and(|(m,_,trial)|!trial&&m==plan["backup_manifest"]);
 let done=result["bytes_written"].as_u64().unwrap_or(0) as usize;
 let (end,reason)=if can||s=="canceling"{("canceled","canceled_requested")}else if !fresh{("failed","ERR_STALE_REVISION")}else if result["state"]=="verified"&&success_result(&plan,&result,done).is_ok(){("completed","verified")}else{("failed",result["error_code"].as_str().unwrap_or("ERR_IO_PERMISSION"))};
 let reason=reason.to_owned();let result=if end=="completed"{result}else{let mut r=result;r["state"]=json!("unverified");r["proof"]=Value::Null;r["target_may_be_partial_or_unaccepted"]=json!(r["target_created"]==true);r};
 terminal(&t,id,&mut v,end,&reason,result,done,"in_progress")?;t.commit()?;status(data,p)
}
pub fn recover(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","confirm"])?;if p["confirm"]!=true{return Err(conf())}
 let id=scan_jobs::task_id(p)?;let guard=crate::metadata_guard::acquire(data)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (s,_,done,mut v)=read(&t,id)?;if !matches!(s.as_str(),"running"|"canceling")||v["lease"]!=json!({"protocol":"metadata-v1","identity":guard.digest()})||!v["result"].is_null(){return Err(stale())}
 journal(&t,id,&v,"in_progress")?;terminal(&t,id,&mut v,"failed","worker_outcome_unknown",json!({"state":"unverified","target_created":null,"target_may_be_partial_or_unaccepted":true,"process_termination_verified":false}),done,"in_progress")?;t.commit()?;status(data,&json!({"task_id":id}))
}
pub fn list(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&[])?;let c=connection(data,false)?;let mut q=c.prepare("SELECT id,status FROM tasks WHERE task_type='backup' AND json_valid(checkpoint_json) AND json_extract(checkpoint_json,'$.kind')=? ORDER BY rowid DESC LIMIT 20")?;
 let items=q.query_map([KIND],|r|Ok(json!({"task_id":r.get::<_,String>(0)?,"status":r.get::<_,String>(1)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;Ok(json!({"items":items,"historical_only":true,"automatic_retry":false}))
}
pub(crate) fn is_trial(c:&Connection,id:&str)->R<bool>{Ok(c.query_row("SELECT coalesce(json_extract(checkpoint_json,'$.kind')=?,0) FROM tasks WHERE id=? AND task_type='backup'",params![KIND,id],|r|r.get(0)).optional()?.unwrap_or(false))}

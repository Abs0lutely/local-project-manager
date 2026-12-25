//! Narrow, explicit one-file real backup. Not a cleanup, RestorePoint,
//! whole-project backup, or actual recovery. All evidence is current only.
use super::*;
pub(super) mod trial;
use pandian_scanner::backup_copy as copy;
const OP:&str="user_output_backup";const MARK:&str="pandian_user_output_backup_v108";
fn stale()->CoreError{err("ERR_STALE_REVISION","源、保护决定、目标位置或台账证据已改变；未允许旧备份计划")}
fn invalid()->CoreError{err("ERR_VALIDATION","请选择当前明确保护的一个顶层普通文件，以及新的独立备份文件位置")}
fn denied()->CoreError{err("ERR_IO_PERMISSION","备份位置、空间或普通文件身份无法安全核验；不会覆盖或清理")}
fn conf()->CoreError{err("ERR_CONFIRM_REQUIRED","需要本次独立成果备份的有效一次性确认令牌")}
fn hash(v:&str)->String{format!("{:x}",Sha256::digest(v.as_bytes()))}
fn payload(v:&Value)->String{hash(&json!([OP,v]).to_string())}
fn token(p:&Value)->R<&str>{p["confirm_token"].as_str().filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))).ok_or_else(conf)}
fn expected(p:&Value)->R<i64>{p["expected_revision"].as_i64().filter(|r|*r>0).ok_or_else(invalid)}
fn leaf(v:&Value)->R<&str>{v.as_str().filter(|v|copy::leaf(v)).ok_or_else(invalid)}
fn parent(v:&Value)->R<&str>{v.as_str().filter(|v|v.len()<=8192&&!v.chars().any(char::is_control)&&Path::new(v).is_absolute()).ok_or_else(invalid)}
fn inside(a:&str,b:&str)->bool{
 let a=a.replace('\\',"/");let b=b.replace('\\',"/");
 #[cfg(windows)]let(a,b)=(a.to_lowercase(),b.to_lowercase());
 a==b||a.strip_prefix(b.trim_end_matches('/')).is_some_and(|tail|tail.starts_with('/'))
}
fn active(c:&Connection,except:Option<&str>)->R<bool>{Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type IN ('scan','space_analyze','backup') AND status IN ('queued','running','canceling','paused') AND (? IS NULL OR id<>?))",params![except,except],|r|r.get(0))?)}
fn protection(c:&Connection,d:&Value,path:&str,file:&Value)->R<Value>{
 let did=d["id"].as_str().ok_or_else(stale)?;
 let mut q=c.prepare("SELECT id,volume_id,file_index,relative_path,size_bytes,category,is_user_protected,link_count,last_seen_scan_id FROM deployment_files WHERE deployment_id=? AND relative_path=? LIMIT 2")?;
 let rows=q.query_map(params![did,path],|r|Ok(json!({"id":r.get::<_,String>(0)?,"volume":r.get::<_,String>(1)?,"file_index":r.get::<_,String>(2)?,"path":r.get::<_,String>(3)?,"bytes":r.get::<_,u64>(4)?,"category":r.get::<_,String>(5)?,"protected":r.get::<_,bool>(6)?,"links":r.get::<_,u64>(7)?,"last_seen":r.get::<_,Option<String>>(8)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [r]=rows.as_slice()else{return Err(invalid())};
 if r["category"]!="user_output"||r["protected"]!=true||r["volume"]!=d["volume"]||r["volume"]!=file["physical"]["identity"]["volume_id"]||r["file_index"]!=file["physical"]["identity"]["file_id"]||r["bytes"]!=file["physical"]["size_bytes"]||r["links"]!=file["physical"]["link_count"]{return Err(stale())}Ok(r.clone())
}
fn scope(data:&Path,p:&Path,vol:&str,source:&Path)->R<()>{
 let exe=std::env::current_exe().map_err(|_|denied())?;let prog=exe.parent().ok_or_else(denied)?;
 let a=pandian_scanner::simulation_scope(p,data,vol).map_err(|_|denied())?;
 if pandian_scanner::simulation_scope(p,prog,vol).map_err(|_|denied())?!=a||pandian_scanner::simulation_scope(p,source,vol).map_err(|_|denied())?!=a{return Err(denied())}Ok(())
}
fn dest_guard(c:&Connection,dest:&str,chain:Option<&Value>)->R<()>{
 let mut q=c.prepare("SELECT canonical_path,volume_id,root_dir_file_id FROM deployments WHERE is_archived=0 AND canonical_path IS NOT NULL LIMIT 20001")?;
 let mut rs=q.query([])?;let mut count=0;let mut bytes=0usize;
 while let Some(r)=rs.next()?{let p:String=r.get(0)?;let vol:Option<String>=r.get(1)?;let id:Option<String>=r.get(2)?;count+=1;bytes=bytes.saturating_add(p.len());let physical=chain.and_then(Value::as_array).is_some_and(|v|vol.as_ref().zip(id.as_ref()).is_some_and(|(vol,id)|v.iter().any(|x|x["volume_id"]==*vol&&x["file_id"]==*id)));if count>20_000||bytes>16*1024*1024||inside(dest,&p)||physical{return Err(denied())}}
 Ok(())
}
fn req(p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","expected_revision","inventory_digest","path","target_parent","target_name","confirm_read"])?;
 if p["confirm_read"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确同意读取本次选择的保护文件并计算哈希"))}
 let _=scan_jobs::task_id(p)?;expected(p)?;leaf(&p["path"])?;leaf(&p["target_name"])?;parent(&p["target_parent"])?;
 let s=p["inventory_digest"].as_str().filter(|v|v.len()==64).ok_or_else(invalid)?;
 Ok(json!({"task_id":p["task_id"],"expected_revision":p["expected_revision"],"inventory_digest":s,"path":p["path"],"target_parent":p["target_parent"],"target_name":p["target_name"],"confirm_read":true}))
}
fn stopped(c:&Connection,id:Option<&str>)->bool{
 let Some(id)=id else{return false};
 c.query_row("SELECT status<>'running' OR cancel_requested<>0 FROM tasks WHERE id=? AND task_type='backup'",[id],|r|r.get::<_,bool>(0)).unwrap_or(true)
}
fn observe(data:&Path,p:&Value,except:Option<&str>)->R<Value>{
 let id=scan_jobs::task_id(p)?;let rev=expected(p)?;let path=leaf(&p["path"])?;let name=leaf(&p["target_name"])?;let target=Path::new(parent(&p["target_parent"])?);
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;
 if active(&tx,except)?||stopped(&tx,except){return Err(crate::metadata_guard::busy_error())}
 let (d,v)=space_analysis::protection_context(&tx,id,rev)?;if d["delivery_form"]=="single_file"{return Err(invalid())}
 let inv=&v["result"]["file_inventory"];if inv["inventory_digest"]!=p["inventory_digest"]{return Err(stale())}
 let i=inv["items"].as_array().ok_or_else(stale)?.iter().find(|i|i["relative_path"]==path).ok_or_else(invalid)?;
 if i["size_bytes"].as_u64().is_none_or(|n|n>copy::MAX_BYTES as u64){return Err(invalid())}
 let source=Path::new(d["path"].as_str().ok_or_else(stale)?);
 let dest=target.join(name).to_string_lossy().replace('\\',"/");dest_guard(&tx,&dest,None)?;tx.commit()?;drop(c);
 let m=if except.is_some(){
  let c=connection(data,false)?;let exe=std::env::current_exe().map_err(|_|denied())?;
  let m=pandian_scanner::size_measure::measure_inventory(source,data,exe.parent().ok_or_else(denied)?,d["volume"].as_str().ok_or_else(stale)?,d["identity"].as_str().ok_or_else(stale)?,false,space_analysis::CAP,space_analysis::MS,&mut |_|stopped(&c,except));
  if m["state"]!="complete"||stopped(&c,except){return Err(stale())}m
 }else{crate::output_protection::inventory_budget(data,&d,space_analysis::CAP,space_analysis::MS)?};
 if m["inventory_digest"]!=p["inventory_digest"]{return Err(stale())}
 let f=m["files"].as_array().ok_or_else(stale)?.iter().find(|r|r["relative_path"]==path).ok_or_else(stale)?.clone();
 if f["physical"]["identity"]["file_id"]!=i["file_index"]||f["physical"]["size_bytes"]!=i["size_bytes"]||f["physical"]["link_count"]!=i["link_count"]{return Err(stale())}
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let (again,_)=space_analysis::protection_context(&tx,id,rev)?;
 if again!=d||active(&tx,except)?||stopped(&tx,except){return Err(stale())}
 let record=protection(&tx,&d,path,&f)?;dest_guard(&tx,&dest,None)?;tx.commit()?;
 let target_id=pandian_scanner::observe_item_identity(target).ok_or_else(denied)?;
 scope(data,target,target_id["volume_id"].as_str().ok_or_else(denied)?,source)?;
 let target_proof=copy::observe_target(target,name,f["physical"]["size_bytes"].as_u64().ok_or_else(stale)?).map_err(|_|denied())?;
 if target_proof["parent_identity"]!=target_id{return Err(stale())}
 let rootid=json!({"volume_id":d["volume"],"file_id":d["identity"]});
 let cc=connection(data,false)?;let src=copy::observe_source(source,path,&f,&rootid,|_|stopped(&cc,except)).map_err(|_|stale())?;drop(cc);
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let (again,_)=space_analysis::protection_context(&tx,id,rev)?;
 if again!=d||protection(&tx,&d,path,&f)?!=record||active(&tx,except)?||stopped(&tx,except){return Err(stale())}dest_guard(&tx,&dest,Some(&target_proof["parent_chain"]["chain"]))?;tx.commit()?;
 // available bytes is an observation only and can legitimately fluctuate;
 // bind the required minimum and physical parent, not an exact free count.
 Ok(json!({"request":p,"deployment":d,"protection":record,"current_file":f,"source":src,"target":{"parent_chain":target_proof["parent_chain"],"parent_identity":target_proof["parent_identity"],"required_minimum":target_proof["required_minimum"],"leaf":name},"destination":dest,"same_volume":target_id["volume_id"]==rootid["volume_id"],"available_at_preview":target_proof["available_bytes"],"physical_disk_independence_verified":false}))
}
fn stable(v:&Value)->Value{let mut v=v.clone();if let Some(o)=v.as_object_mut(){o.remove("available_at_preview");}v}
pub fn preview(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 let request=req(p)?;let _g=crate::metadata_guard::acquire(data)?;
 let observed=observe(data,&request,None)?;let plan=stable(&observed);let rev=expected(&request)?;
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if space_analysis::revision(&tx)?!=rev||active(&tx,None)?{return Err(stale())}
 let mut random=[0u8;32];getrandom::getrandom(&mut random).map_err(|_|denied())?;let tok=random.iter().map(|n|format!("{n:02x}")).collect::<String>();
 tx.execute("INSERT INTO confirm_tokens(token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,created_at) VALUES(?,?,?,?,?,?,?,datetime('now','+900 seconds'),datetime('now'))",params![hash(&tok),OP,actor.as_str(),std::process::id(),payload(&plan),rev,plan.to_string()])?;tx.commit()?;
 Ok(json!({"confirm_token":tok,"expires_in_seconds":900,"preview":observed,"no_target_written":true,"no_cleanup_token":true,"actual_backup_verified":false}))
}
fn validated(c:&Connection,h:&str)->R<Value>{
 let raw:Option<(String,String,i64)>=c.query_row("SELECT preview_summary_json,payload_hash,preview_revision FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now')",params![h,OP],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
 let (text,digest,rev)=raw.ok_or_else(conf)?;if text.len()>128*1024{return Err(conf())}
 let p:Value=serde_json::from_str(&text).map_err(|_|conf())?;if payload(&p)!=digest||p["request"]["expected_revision"].as_i64()!=Some(rev){return Err(conf())}Ok(p)
}
pub fn discard(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["confirm_token"])?;let h=hash(token(p)?);let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;validated(&t,&h)?;
 if t.execute("UPDATE confirm_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now')",params![h,OP])?!=1{return Err(conf())}
 t.commit()?;Ok(json!({"discarded":true,"target_written":false,"task_created":false}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["confirm_token"])?;let h=hash(token(p)?);let _g=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;let old=validated(&c,&h)?;drop(c);
 let obs=observe(data,&old["request"],None)?;if stable(&obs)!=old{return Err(stale())}
 let rev=expected(&old["request"])?;let id=scan_jobs::fresh_id()?;
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if validated(&tx,&h)?!=old||space_analysis::revision(&tx)?!=rev||active(&tx,None)?{return Err(stale())}
 if tx.execute("UPDATE confirm_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now')",params![h,OP])?!=1{return Err(conf())}
 let cp=json!({"kind":MARK,"plan":old,"plan_hash":payload(&old),"token_hash":h,"result":null,"reason":null,"cancel_checkpoint_bytes":null});
 tx.execute("INSERT INTO tasks(id,task_type,status,progress_done,progress_total,checkpoint_json,started_at) VALUES(?,'backup','queued',0,?,?,datetime('now'))",params![id,old["source"]["proof"]["size_bytes"].as_u64().ok_or_else(stale)?,cp.to_string()])?;
 let src=Path::new(old["deployment"]["path"].as_str().ok_or_else(stale)?).join(leaf(&old["request"]["path"])?).to_string_lossy().into_owned();
 tx.execute("INSERT INTO operation_journal(id,task_id,operation_type,step_index,target_path,dest_path,status,detail_json,created_at,updated_at) VALUES(?,?,?,1,?,?,'pending',?,datetime('now'),datetime('now'))",params![id,id,OP,src,old["destination"].as_str(),json!({"plan":old,"plan_hash":cp["plan_hash"],"actual_file_backup":false,"no_cleanup":true}).to_string()])?;
 tx.commit()?;status(data,&json!({"task_id":id}))
}
fn read(c:&Connection,id:&str)->R<(String,bool,usize,Value)>{
 let (state,cancel,done,raw):(String,bool,usize,String)=c.query_row("SELECT status,cancel_requested,progress_done,checkpoint_json FROM tasks WHERE id=? AND task_type='backup' AND length(CAST(checkpoint_json AS BLOB))<=262144",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or_else(invalid)?;
 if raw.len()>256*1024{return Err(invalid())}let v:Value=serde_json::from_str(&raw).map_err(|_|invalid())?;
 if v["kind"]!=MARK||v["plan_hash"]!=payload(&v["plan"]){return Err(invalid())}Ok((state,cancel,done,v))
}
fn journal(c:&Connection,id:&str,v:&Value,expected_status:&str)->R<()>{
 let row:Option<(String,String)>=c.query_row("SELECT status,detail_json FROM operation_journal WHERE id=? AND task_id=? AND operation_type=? AND length(CAST(detail_json AS BLOB))<=262144",params![id,id,OP],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
 let (state,raw)=row.ok_or_else(stale)?;let j:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
 let token:Option<(String,String)>=c.query_row("SELECT payload_hash,preview_summary_json FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NOT NULL AND length(CAST(preview_summary_json AS BLOB))<=131072",params![v["token_hash"].as_str(),OP],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
 let count:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='backup' AND json_extract(checkpoint_json,'$.token_hash')=?", [v["token_hash"].as_str()], |r|r.get(0))?;if count!=1||state!=expected_status||j["plan"]!=v["plan"]||j["plan_hash"]!=v["plan_hash"]||!token.is_some_and(|(h,p)|json!(h)==v["plan_hash"]&&serde_json::from_str::<Value>(&p).ok().as_ref()==Some(&v["plan"])){return Err(stale())}Ok(())
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let c=connection(data,false)?;let(state,cancel,done,v)=read(&c,id)?;
 Ok(json!({"task_id":id,"status":state,"cancel_requested":cancel,"bytes_progress":done,"cancel_checkpoint_bytes":v["cancel_checkpoint_bytes"],"total_bytes":v["plan"]["source"]["proof"]["size_bytes"],"destination":v["plan"]["destination"],"source":v["plan"]["request"]["path"],"reason":v["reason"],"result":v["result"],"actual_file_backup_verified":state=="completed"&&v["result"]["state"]=="verified","no_cleanup_authorized":true,"not_restore_point_only":true,"historical_receipt_only":true}))
}
fn terminal(tx:&Connection,id:&str,v:&mut Value,state:&str,reason:&str,result:Value,done:usize,jstate:&str)->R<()>{
 v["reason"]=json!(reason);v["result"]=result;
 let actual=state=="completed"&&v["result"]["state"]=="verified";
 if tx.execute("UPDATE tasks SET status=?,progress_done=?,checkpoint_json=?,error_message=?,finished_at=datetime('now') WHERE id=?",params![state,done,v.to_string(),if actual{None}else{Some(reason)},id])?!=1{return Err(stale())}
 let j=json!({"plan":v["plan"],"plan_hash":v["plan_hash"],"outcome":v["result"],"actual_file_backup":actual,"no_cleanup":true,"not_restore_point":true});
 if tx.execute("UPDATE operation_journal SET status=?,detail_json=?,error_message=?,updated_at=datetime('now') WHERE id=? AND task_id=? AND operation_type=? AND status=?",params![if actual{"completed"}else{"failed"},j.to_string(),if actual{None}else{Some(reason)},id,id,OP,jstate])?!=1{return Err(stale())}
 // Only the same transaction which commits the actual verified write creates
 // a project_files history row. Failure/cancel and V108 historical tasks
 // have no such record; never reconstruct it automatically.
 if actual{
  let m=history_manifest(id,v)?;let bytes=m["target"]["proof"]["size_bytes"].as_u64().ok_or_else(stale)?;
  tx.execute("INSERT INTO backup_records(id,backup_scope,target_path,physical_disk_id,is_encrypted,size_bytes,manifest_json,trial_restore_ok,created_at) VALUES(?,'project_files',?,NULL,0,?,?,0,datetime('now'))",params![id,v["plan"]["destination"].as_str().ok_or_else(stale)?,bytes,m.to_string()])?;
 }
 Ok(())
}
pub fn cancel(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,_,done,mut v)=read(&t,id)?;
 if state=="queued"{v["cancel_checkpoint_bytes"]=json!(done);journal(&t,id,&v,"pending")?;t.execute("UPDATE tasks SET cancel_requested=1 WHERE id=?",[id])?;terminal(&t,id,&mut v,"canceled","canceled_before_start",json!({"state":"not_started","target_created":false}),done,"pending")?;}
 else if state=="running"{v["cancel_checkpoint_bytes"]=json!(done);t.execute("UPDATE tasks SET status='canceling',cancel_requested=1,checkpoint_json=? WHERE id=?",params![v.to_string(),id])?;}
 t.commit()?;status(data,p)
}
pub fn run(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id"])?;let id=scan_jobs::task_id(p)?;let guard=crate::metadata_guard::acquire(data)?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,_,_,mut v)=read(&t,id)?;if state!="queued"{return Err(invalid())}
 journal(&t,id,&v,"pending")?;let rev=expected(&v["plan"]["request"])?;
 let unexpired:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NOT NULL AND expires_at>datetime('now'))",params![v["token_hash"].as_str(),OP],|r|r.get(0))?;
 if !unexpired{terminal(&t,id,&mut v,"failed","ERR_CONFIRM_REQUIRED",json!({"state":"not_started","target_created":false}),0,"pending")?;t.commit()?;return status(data,p)}
 if active(&t,Some(id))?||space_analysis::revision(&t)?!=rev{terminal(&t,id,&mut v,"failed","ERR_STALE_REVISION",json!({"state":"not_started","target_created":false}),0,"pending")?;t.commit()?;return status(data,p)}
 v["lease"]=json!({"protocol":"metadata-v1","identity":guard.digest()});
 t.execute("UPDATE tasks SET status='running',checkpoint_json=? WHERE id=?",params![v.to_string(),id])?;t.execute("UPDATE operation_journal SET status='in_progress',updated_at=datetime('now') WHERE id=? AND status='pending'",[id])?;t.commit()?;
 let plan=v["plan"].clone();let request=&plan["request"];
 let obs=observe(data,request,Some(id));
 let result=if obs.as_ref().is_ok_and(|o|stable(o)==plan){
  let mut stop=|done:usize|->bool{
   let r=(||->R<bool>{let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let (state,cancel,_,_)=read(&t,id)?;if state!="running"||cancel||space_analysis::revision(&t)?!=rev{return Ok(true)}t.execute("UPDATE tasks SET progress_done=? WHERE id=? AND status='running'",params![done,id])?;t.commit()?;Ok(false)})();r.unwrap_or(true)
  };
  copy::copy(Path::new(plan["deployment"]["path"].as_str().ok_or_else(stale)?),leaf(&request["path"])?,&plan["current_file"],&plan["source"],Path::new(parent(&request["target_parent"])?),leaf(&request["target_name"])?,&plan["target"],&mut stop)
 }else{json!({"state":"unverified","phase":"reobserve_before_write","target_created":false,"bytes_written":0,"error_code":obs.err().map(|e|e.code).unwrap_or("ERR_STALE_REVISION"),"proof":null})};
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let (s,can,_,mut v)=read(&t,id)?;journal(&t,id,&v,"in_progress")?;
 let done=result["bytes_written"].as_u64().unwrap_or(0) as usize;
 let fresh=space_analysis::revision(&t)?==rev&&space_analysis::dep(&t,plan["deployment"]["id"].as_str().ok_or_else(stale)?).ok().as_ref()==Some(&plan["deployment"])&&protection(&t,&plan["deployment"],leaf(&request["path"])?,&plan["current_file"]).ok().as_ref()==Some(&plan["protection"]);
 let (end,reason)=if can||s=="canceling"{("canceled","canceled_requested")}else if !fresh{("failed","ERR_STALE_REVISION")}else if result["state"]=="verified"{("completed","verified")}else{("failed",result["error_code"].as_str().unwrap_or("ERR_IO_PERMISSION"))};
 let reason=reason.to_owned();let result=if end=="completed"{result}else{let mut r=result;r["state"]=json!("unverified");r["proof"]=Value::Null;r["target_may_be_partial_or_unaccepted"]=json!(r["target_created"]==true);r};
 terminal(&t,id,&mut v,end,&reason,result,done,"in_progress")?;t.commit()?;status(data,p)
}
pub fn active_list(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&[])?;let c=connection(data,false)?;let mut q=c.prepare("SELECT id,status FROM tasks WHERE task_type='backup' AND json_extract(checkpoint_json,'$.kind')=? ORDER BY rowid DESC LIMIT 20")?;
 let rows=q.query_map([MARK],|r|Ok(json!({"task_id":r.get::<_,String>(0)?,"status":r.get::<_,String>(1)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;Ok(json!({"items":rows,"historical_only":true,"automatic_retry":false}))
}
pub fn recover(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","confirm"])?;if p["confirm"]!=true{return Err(conf())}
 let id=scan_jobs::task_id(p)?;let guard=crate::metadata_guard::acquire(data)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let (state,_,done,mut v)=read(&t,id)?;if !matches!(state.as_str(),"running"|"canceling")||v["lease"]!=json!({"protocol":"metadata-v1","identity":guard.digest()})||!v["result"].is_null(){return Err(stale())}
 journal(&t,id,&v,"in_progress")?;terminal(&t,id,&mut v,"failed","worker_outcome_unknown",json!({"state":"unverified","target_created":null,"target_may_be_partial_or_unaccepted":true,"process_termination_verified":false,"automatic_retry":false}),done,"in_progress")?;t.commit()?;status(data,&json!({"task_id":id}))
}

// Project-file receipt version is separate from the catalog SQLite schema.
// The existing schema already includes project_files. No migration or
// retrospective fabrication of V108 task-only history.
const HISTORY_FORMAT:&str="pandian_project_file_backup_v1";
fn history_manifest(id:&str,v:&Value)->R<Value>{
 let p=&v["plan"];let r=&v["result"];let w=&r["proof"];let target=&w["target_stamp"];let s=&p["source"];let q=&p["request"];
 let bytes=s["proof"]["size_bytes"].as_u64().filter(|n|*n<=copy::MAX_BYTES as u64).ok_or_else(stale)?;
 let hash_ok=|x:&Value|x.as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c)));
 if r["state"]!="verified"||r["target_created"]!=true||r["bytes_written"].as_u64()!=Some(bytes)||w["source"]!=s["proof"]||w["target"]!=s["proof"]||!hash_ok(&s["proof"]["sha256"])||!hash_ok(&s["proof"]["blake3"])||
 target["size"].as_u64()!=Some(bytes)||target["identity"].is_null()||target["identity"]==s["file"]["stamp"]["identity"]||target["identity"]["volume_id"]!=p["target"]["parent_identity"]["volume_id"]||
 w["target_distinct_physical"]!=true||w["target_single_link"]!=true||w["direct_byte_equality"]!=true||w["unnamed_data_stream_only"]!=true||w["file_sync_all"]!=true||w["metadata_and_acl_copied"]!=false||w["same_volume"]!=p["same_volume"]||p["physical_disk_independence_verified"]!=false{return Err(stale())}
 let d=p["deployment"]["path"].as_str().ok_or_else(stale)?;let src=Path::new(d).join(leaf(&q["path"])?).to_string_lossy().into_owned();
 let dst=Path::new(parent(&q["target_parent"])?).join(leaf(&q["target_name"])?).to_string_lossy().replace('\\',"/");
 if p["destination"]!=dst||p["target"]["leaf"]!=q["target_name"]||p["target"]["parent_chain"]["chain"].as_array().and_then(|x|x.last())!=Some(&p["target"]["parent_identity"]){return Err(stale())}
 Ok(json!({"format":HISTORY_FORMAT,"task_id":id,"operation":OP,"plan_hash":v["plan_hash"],"source":{"path":src,"deployment_id":p["deployment"]["id"],"protection_id":p["protection"]["id"],"stamp":s["file"]["stamp"],"proof":s["proof"]},"target":{"path":dst,"parent":q["target_parent"],"leaf":q["target_name"],"parent_chain":p["target"]["parent_chain"],"stamp":target,"proof":w["target"]},"written_and_readback_verified":true,"same_volume":p["same_volume"],"physical_disk_independence_verified":false,"permissions_preserved":false,"target_directory_permissions_apply":true,"default_stream_only":true,"encrypted":false,"file_sync_all":true,"directory_sync_attested":w["directory_sync_attested"],"actual_trial_restore":false,"cleanup_authorized":false}))
}
fn receipt(c:&Connection,id:&str)->R<(Value,String,bool)>{
 let raw:Option<(String,i64,String,i64,i64,Option<String>,String)>=c.query_row("SELECT target_path,size_bytes,manifest_json,is_encrypted,trial_restore_ok,physical_disk_id,created_at FROM backup_records WHERE id=? AND backup_scope='project_files' AND length(CAST(manifest_json AS BLOB))<=262144 AND length(CAST(target_path AS BLOB))<=16384",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional()?;
 let (path,bytes,text,encrypted,trial,disk,at)=raw.ok_or_else(||err("ERR_NOT_FOUND","找不到对应正式成果备份；V108旧任务记录不会自动补建"))?;
 let m:Value=serde_json::from_str(&text).map_err(|_|stale())?;
 let (status,cancel,progress,v)=read(c,id)?;
 if status!="completed"||cancel||v["reason"]!="verified"||v["result"]["state"]!="verified"||v["result"]["bytes_written"].as_u64()!=Some(progress as u64)||encrypted!=0||!(0..=1).contains(&trial)||disk.is_some()||at.is_empty()||m!=history_manifest(id,&v)?||m["target"]["path"]!=path||m["target"]["proof"]["size_bytes"].as_i64()!=Some(bytes){return Err(stale())}
 // The originating actual completed operation and consumed binding must
 // still match, not merely a caller-supplied historical path or digest.
 journal(c,id,&v,"completed")?;
 let (j,src,dst): (String,String,String)=c.query_row("SELECT detail_json,target_path,dest_path FROM operation_journal WHERE id=? AND task_id=? AND operation_type=? AND status='completed' AND length(CAST(detail_json AS BLOB))<=262144",params![id,id,OP],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
 let j:Value=serde_json::from_str(&j).map_err(|_|stale())?;
 if j["outcome"]!=v["result"]||j["actual_file_backup"]!=true||j["no_cleanup"]!=true||j["not_restore_point"]!=true||m["source"]["path"]!=src||m["target"]["path"]!=dst{return Err(stale())}
 if trial==1{trial::historical_success(c,id,&m)?;}else{trial::no_unaccounted_success(c,id)?;}
 Ok((m,at,trial==1))
}
pub fn history_list(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["offset"])?;
 let offset=p.get("offset").map_or(Some(0),Value::as_u64).filter(|v|*v<=20_000).ok_or_else(invalid)?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;
 let mut q=tx.prepare("SELECT id,created_at FROM backup_records WHERE backup_scope='project_files' ORDER BY created_at DESC,id LIMIT 21 OFFSET ?")?;
 let rows=q.query_map([offset],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;drop(q);
 let has_more=rows.len()>20;let mut items=Vec::new();
 for(id,at)in rows.into_iter().take(20){
  let entry=if let Ok((m,_,trial))=receipt(&tx,&id){json!({"backup_id":id,"created_at":at,"state":"written_verified_at_creation","current_state":"not_checked","receipt_digest":hash(&m.to_string()),"source":m["source"]["path"],"destination":m["target"]["path"],"size_bytes":m["target"]["proof"]["size_bytes"],"same_volume":m["same_volume"],"trial_restore_ok":trial,"trial_history":if trial{trial::historical_success(&tx,&id,&m)?}else{Value::Null},"encrypted":false})}
   else{json!({"backup_id":id,"created_at":at,"state":"unavailable_receipt","current_state":"unknown","trial_restore_ok":false})};
  items.push(entry);
 }let rev=space_analysis::revision(&tx)?;tx.commit()?;
 Ok(json!({"revision":rev,"items":items,"has_more":has_more,"next_offset":if has_more&&offset<20_000{Some(offset+20)}else{None},"bounded_history":true,"historical_only":true,"content_read":false}))
}
pub fn history_verify(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["backup_id","receipt_digest","confirm_read"])?;
 if p["confirm_read"]!=true{return Err(conf())}
 let id=p["backup_id"].as_str().filter(|v|v.len()==32&&v.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c))).ok_or_else(invalid)?;
 let _guard=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;if active(&t,None)?{return Err(crate::metadata_guard::busy_error())}
 let (m,at,trial)=receipt(&t,id)?;if p["receipt_digest"]!=hash(&m.to_string()){return Err(stale())}t.commit()?;drop(c);
 let target=&m["target"];
 let observation=copy::reverify(Path::new(parent(&target["parent"])?),leaf(&target["leaf"])?,&target["parent_chain"],&target["stamp"],&target["proof"]);
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;
 if active(&t,None)?||receipt(&t,id)?!=(m.clone(),at.clone(),trial){return Err(stale())}
 let checked_at:String=t.query_row("SELECT datetime('now')",[],|r|r.get(0))?;t.commit()?;
 Ok(json!({"backup_id":id,"created_at":at,"checked_at_utc":checked_at,"historical_write_verified":true,"current":observation,"trial_restore_ok":trial,"restore_performed":false,"source_read":false,"file_write":false,"cleanup_authorized":false,"physical_disk_independence_verified":false,"current_check_persisted":false}))
}

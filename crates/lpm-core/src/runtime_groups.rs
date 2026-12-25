//! V98 launch group configuration only. No process observation, port probe,
//! shell, readiness claim, or group execution. Existing V1 schema is reused.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX_STEPS:usize=64;
const MAX_EDGES:usize=256;
const MAX_GRAPH_BYTES:usize=131_072;
const MAX_VERIFY_BYTES:u64=256*1024*1024;
fn group_error(msg:&str)->CoreError{err("ERR_GROUP_VALIDATION",msg)}
fn unavailable()->CoreError{err("ERR_RUNTIME_POLICY_UNAVAILABLE","组合启动尚未开放：缺少长期监管、真实就绪证据和共享服务重试协调。只保存配置，不启动或停止任何入口。")}
fn text(v:&Value,max:usize,empty:bool)->R<String>{
 let s=v.as_str().ok_or_else(bad)?;
 if s.len()>max||(!empty&&s.trim().is_empty())||s.chars().any(char::is_control){return Err(group_error("组名称或说明无效或过长。"))}
 Ok(s.trim().to_owned())
}
fn revision(c:&Connection,p:&Value)->R<i64>{let r=rev(c)?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}Ok(r)}
// Raw historical graph for exact digest and safe deletion even when invalid.
// An old malformed dependency is exposed as invalid, not reconstructed.
pub(super) fn load(c:&Connection,id:&str)->R<Value>{
 let (name,description,created):(String,String,String)=c.query_row("SELECT name,description,created_at FROM launch_groups WHERE id=? AND length(CAST(name AS BLOB))<=512 AND length(CAST(description AS BLOB))<=4096 AND length(CAST(created_at AS BLOB))<=128",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","组合组不存在或超出读取上限。"))?;
 let n:i64=c.query_row("SELECT count(*) FROM launch_group_steps WHERE group_id=?",[id],|r|r.get(0))?;
 if n>MAX_STEPS as i64{return Err(group_error("历史组超过64步上限，不能默默截断或覆盖。"))}
 let bytes:i64=c.query_row("SELECT COALESCE(sum(length(CAST(depends_on_json AS BLOB))),0) FROM launch_group_steps WHERE group_id=?",[id],|r|r.get(0))?;
 if bytes>MAX_GRAPH_BYTES as i64{return Err(group_error("历史依赖记录超过字节读取预算。"))}
 let oversized:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM launch_group_steps WHERE group_id=? AND (length(CAST(id AS BLOB))>128 OR length(CAST(entrypoint_id AS BLOB))>128))",[id],|r|r.get(0))?;if oversized{return Err(group_error("历史步骤或入口ID超过读取上限，不能静默截断。"))}
 let mut q=c.prepare("SELECT id,entrypoint_id,step_order,depends_on_json,reuse_if_ready FROM launch_group_steps WHERE group_id=? ORDER BY id")?;
 let steps=q.query_map([id],|r|{
 let raw:String=r.get(3)?;let depends=serde_json::from_str::<Value>(&raw).ok();
 let reuse:i64=r.get(4)?;
 Ok(json!({"id":r.get::<_,String>(0)?,"entrypoint_id":r.get::<_,String>(1)?,"step_order":r.get::<_,i64>(2)?,"depends_on":depends,"reuse_if_ready":if reuse==0||reuse==1{json!(reuse==1)}else{Value::Null},"stored_depends_raw":raw,"stored_reuse_raw":reuse}))
 })?.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(json!({"group_id":id,"name":name,"description":description,"created_at":created,"steps":steps}))
}
pub(super) fn clean_steps(v:&Value)->R<Vec<Value>>{
 let a=v.as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_STEPS).ok_or_else(||group_error("组合组必须包含1–64个明确入口。"))?;
 if v.to_string().len()>MAX_GRAPH_BYTES{return Err(group_error("组配置超出读取预算。"))}
 let mut ids=BTreeSet::new();let mut entries=BTreeSet::new();let mut steps=Vec::new();let mut edges=0usize;
 for s in a{
  keys(s,&["id","entrypoint_id","step_order","depends_on","reuse_if_ready"])?;
  let id=token(&s["id"])?;let entry=token(&s["entrypoint_id"])?;
  if !ids.insert(id.to_owned())||!entries.insert(entry.to_owned()){return Err(group_error("同一组的步骤ID或入口重复；共享上游只保留一个节点。"))}
  let order=s["step_order"].as_i64().filter(|v|(0..=10_000).contains(v)).ok_or_else(||group_error("步骤顺序须为0–10000的整数。"))?;
  let reuse=s["reuse_if_ready"].as_bool().ok_or_else(bad)?;
  let deps=s["depends_on"].as_array().ok_or_else(||group_error("依赖必须是本组步骤ID数组。"))?;
  edges=edges.checked_add(deps.len()).ok_or_else(bad)?;if edges>MAX_EDGES{return Err(group_error("最多256条依赖边。"))}
  let mut d=BTreeSet::new();
  for x in deps{let x=token(x)?;if x==id||!d.insert(x.to_owned()){return Err(group_error("依赖不能指向自身或重复。"))}}
  steps.push(json!({"id":id,"entrypoint_id":entry,"step_order":order,"depends_on":d,"reuse_if_ready":reuse}))
 }
 for s in &steps{for dep in s["depends_on"].as_array().ok_or_else(bad)?{if !ids.contains(token(dep)?){return Err(group_error("依赖步骤不存在于本组；不能引用其他组、资产或入口ID。"))}}}
 steps.sort_by(|a,b|a["id"].as_str().cmp(&b["id"].as_str()));Ok(steps)
}
pub(super) fn topology(steps:&[Value])->R<Vec<String>>{
 let mut pending:BTreeMap<String,(i64,BTreeSet<String>)>=BTreeMap::new();
 for s in steps{pending.insert(token(&s["id"])?.to_owned(),(s["step_order"].as_i64().ok_or_else(bad)?,s["depends_on"].as_array().ok_or_else(bad)?.iter().map(|v|token(v).map(str::to_owned)).collect::<R<_>>()?));}
 let mut order=Vec::new();
 while !pending.is_empty(){
  let next=pending.iter().filter(|(_,(_,d))|d.is_empty()).min_by(|(a,(o,_)),(b,(p,_))|o.cmp(p).then(a.cmp(b))).map(|(id,_)|id.clone()).ok_or_else(||group_error("依赖出现循环，不能确定安全顺序。"))?;
  pending.remove(&next);for (_,deps) in pending.values_mut(){deps.remove(&next);}order.push(next)
 }
 Ok(order)
}
// Never use old persisted ready evidence as a reusable process. Pure metadata.
fn active_count(c:&Connection,id:&str)->R<i64>{Ok(c.query_row("SELECT count(*) FROM runtime_instances WHERE entrypoint_id=? AND (status NOT IN('exited','failed') OR ended_at IS NULL OR EXISTS(SELECT 1 FROM operation_journal j WHERE j.id=runtime_instances.id AND j.operation_type='runtime.start' AND CASE WHEN json_valid(j.detail_json) THEN json_extract(j.detail_json,'$.recovery.root_exit_only')=1 ELSE 0 END))",[id],|r|r.get(0))?)}
fn verified_budget(old:&Value,left:&mut u64)->R<()>{
 let paths=[(&old["program"],&old["target"]["receipt"]),(&old["environment"]["interpreter"],&old["environment"]["interpreter_receipt"]["receipt"])];
 for (p,r) in paths{if p.is_null(){continue}let n=r["bytes"].as_u64().filter(|n|*n<=128*1024*1024).ok_or_else(bad)?;
  *left=left.checked_sub(n).ok_or_else(||group_error("组合组已审核文件凭据预计超过256MiB；请缩小组范围。"))?;
  let path=abs(p.as_str().ok_or_else(bad)?)?;
  // Cheap check before the exact re-opening and digest in checked().
  // This is a declared receipt budget, not a global hard read bound
  // against concurrent file changes. checked() separately bounds each file. 
  if fs::symlink_metadata(path).map(|m|m.len()).ok()!=Some(n){return Err(locked("已审核入口或解释器长度发生变化；请重新审核。"))}
 }
 Ok(())
}
fn verify(c:&Connection,data:&Path,group:Option<&str>,steps:&[Value])->R<Value>{
 let order=topology(steps)?;let mut ports=BTreeSet::new();let mut physical=BTreeSet::new();let mut nodes=Vec::new();let mut left=MAX_VERIFY_BYTES;
 for id in &order{
  let s=steps.iter().find(|s|s["id"]==id.as_str()).ok_or_else(bad)?;
  let sid=token(&s["id"])?;let eid=token(&s["entrypoint_id"])?;
  let owner:Option<String>=c.query_row("SELECT group_id FROM launch_group_steps WHERE id=?",[sid],|r|r.get(0)).optional()?;
  if owner.as_deref().is_some_and(|x|Some(x)!=group){return Err(group_error("步骤ID已属于另一个组，禁止夺取或覆盖。"))}
  let e=row(c,eid)?;
  let old=intent(c,eid)?.ok_or_else(||locked("组内入口尚无明确审核。"))?;
  if e["locked"]!=false||old["review"].is_null(){return Err(locked("组内入口尚待审核。"))}
  verified_budget(&old["review"],&mut left)?;
  // Reuses full production physical, environment, role and hook checks.
  let plan=checked(c,data,eid)?;
  let vol=plan["target"]["identity"]["volume_id"].as_str().ok_or_else(bad)?;
  let fid=plan["target"]["identity"]["file_id"].as_str().ok_or_else(bad)?;
  if !physical.insert((vol.to_owned(),fid.to_owned())){return Err(group_error("组内不同入口指向同一实际文件；尚不能证明可独立并行，请保留单一共享节点。"))}
  let port=&plan["port_binding"];
  if !port.is_null(){let addr=port["address"].as_str().ok_or_else(bad)?;let n=port["port"].as_u64().ok_or_else(bad)?;if !ports.insert((addr.to_owned(),n)){return Err(group_error("多个入口声明同一TCP回环地址和端口；请先明确各自配置，不猜测或自动换口。"))}}
  let count=active_count(c,eid)?;
  nodes.push(json!({"step_id":sid,"entrypoint_id":eid,"entrypoint_name":e["name"],"program":plan["program"],"deployment_id":plan["deployment_id"],"depends_on":s["depends_on"],"reuse_if_ready":s["reuse_if_ready"],"exit_policy":plan["exit_policy"],"port_binding":port,"review_hash":hash(&plan),"recorded_active_or_unverified_count":count,"readiness":"not_verified","can_reuse_now":false,"ready_required_for_dependents":true,"readiness_probe_supported":false,"execution_blocked":true}));
 }
 Ok(json!({"topology":order,"nodes":nodes,"review_receipt_estimated_bytes":MAX_VERIFY_BYTES-left,"receipt_precheck_limit_bytes":MAX_VERIFY_BYTES,"actual_read_hard_cap_per_file_bytes":128*1024*1024,"execution_supported":false,"will_launch":false,"will_stop":false,"reason":unavailable().message}))
}
fn config(c:&Connection,data:&Path,p:&Value)->R<(i64,Value,Value,Value)>{
 let r=revision(c,p)?;
 let act=p["action"].as_str().ok_or_else(bad)?;
 let gid=if act=="create"{if !p["group_id"].is_null(){return Err(bad())}None}else{Some(token(&p["group_id"])?)};
 if !matches!(act,"create"|"edit"|"delete"){return Err(bad())}
 let before=gid.map(|g|load(c,g)).transpose()?.unwrap_or(Value::Null);
 if act=="delete"{
  if p.get("name").is_some()||p.get("description").is_some()||p.get("steps").is_some(){return Err(bad())}
  return Ok((r,before,Value::Null,json!({"will_launch":false,"will_stop":false,"execution_supported":false,"reason":"只删除组合组和它的步骤配置；不会删除入口、资产或部署，也不会触碰运行中的进程。"})))
 }
 let name=text(&p["name"],256,false)?;let description=text(p.get("description").unwrap_or(&json!("")),2048,true)?;
 let steps=clean_steps(&p["steps"])?;
 let plan=verify(c,data,gid,&steps)?;
 Ok((r,before,json!({"group_id":gid,"name":name,"description":description,"steps":steps}),plan))
}
pub(super)fn change(data:&Path,p:&Value,apply:bool,actor:ActorKind)->R<Value>{
 keys(p,&["action","group_id","name","description","steps","expected_revision","digest","confirm"])?;
 if apply&&p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先预览组配置，再明确确认；未启动或停止任何程序。"))}
 let mut c=connection(data,apply)?;current(&c)?;
 let t=c.transaction_with_behavior(if apply{TransactionBehavior::Immediate}else{TransactionBehavior::Deferred})?;
 let (r,before,after,plan)=config(&t,data,p)?;
 // Both graph and each verified reviewed entry hash, topology, runtime unknown evidence, and revision.
 let digest=hash(&json!(["launch_group_config_v98",r,p["action"],before,after,plan]));
 if !apply{return Ok(json!({"revision":r,"digest":digest,"before":before,"after":after,"plan":plan,"will_launch":false,"will_stop":false,"execution_supported":false}))}
 if p["digest"]!=digest{return Err(stale())}
 let act=p["action"].as_str().ok_or_else(bad)?;
 let gid=if act=="create"{migration::fresh_id()?}else{token(&p["group_id"])?.to_owned()};
 if act=="delete"{if t.execute("DELETE FROM launch_groups WHERE id=?",[&gid])?!=1{return Err(stale())}}
 else{
  if act=="create"{t.execute("INSERT INTO launch_groups(id,name,description,created_at) VALUES(?,?,?,datetime('now'))",params![gid,after["name"].as_str(),after["description"].as_str()])?;}
  else{if t.execute("UPDATE launch_groups SET name=?,description=? WHERE id=?",params![after["name"].as_str(),after["description"].as_str(),gid])?!=1{return Err(stale())}t.execute("DELETE FROM launch_group_steps WHERE group_id=?",[&gid])?;}
  for s in after["steps"].as_array().ok_or_else(bad)?{t.execute("INSERT INTO launch_group_steps(id,group_id,entrypoint_id,step_order,depends_on_json,reuse_if_ready) VALUES(?,?,?,?,?,?)",params![token(&s["id"])?,gid,token(&s["entrypoint_id"])?,s["step_order"].as_i64(),s["depends_on"].to_string(),s["reuse_if_ready"].as_bool()])?;}
 }
 let n=r.checked_add(1).ok_or_else(bad)?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[n])?;
 let journal=migration::fresh_id()?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'runtime.group_config',1,'completed',?,datetime('now'),datetime('now'))",params![journal,json!({"actor":actor.as_str(),"group_id":gid,"action":act,"before":before,"after":after,"receipt_digest":digest,"revision":n,"will_launch":false,"will_stop":false}).to_string()])?;
 t.commit()?;
 Ok(json!({"group_id":gid,"journal_id":journal,"revision":n,"action":act,"will_launch":false,"will_stop":false,"execution_supported":false}))
}
pub(super)fn get(data:&Path,p:&Value,plan:bool)->R<Value>{
 keys(p,if plan{&["group_id","expected_revision"]}else{&["group_id"]})?;
 let mut c=connection(data,false)?;current(&c)?;let t=c.transaction_with_behavior(TransactionBehavior::Deferred)?;
 let id=token(&p["group_id"])?;let r=if plan{revision(&t,p)?}else{rev(&t)?};let g=load(&t,id)?;
 if !plan{return Ok(json!({"revision":r,"group":g,"execution_supported":false}))}
 let mut raw=g["steps"].clone();
 for s in raw.as_array_mut().ok_or_else(bad)?{let o=s.as_object_mut().ok_or_else(bad)?;o.remove("stored_depends_raw");o.remove("stored_reuse_raw");}
 let steps=clean_steps(&raw)?;
 let plan=verify(&t,data,Some(id),&steps)?;
 Ok(json!({"revision":r,"group":g,"plan":plan,"execution_supported":false,"will_launch":false,"will_stop":false}))
}
pub(super)fn list(data:&Path,p:&Value)->R<Value>{
 keys(p,&["page"])?;
 let page=p.get("page").map(|v|v.as_i64().filter(|n|(0..=10_000).contains(n)).ok_or_else(bad)).transpose()?.unwrap_or(0);
 let mut c=connection(data,false)?;current(&c)?;let t=c.transaction_with_behavior(TransactionBehavior::Deferred)?;
 let mut q=t.prepare("SELECT substr(id,1,129),substr(name,1,256),substr(description,1,2048),(SELECT count(*) FROM launch_group_steps s WHERE s.group_id=g.id) FROM launch_groups g ORDER BY name,id LIMIT 51 OFFSET ?")?;
 let mut rows=q.query_map([page*50],|r|Ok(json!({"group_id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"description":r.get::<_,String>(2)?,"step_count":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.iter().any(|v|token(&v["group_id"]).is_err()){return Err(group_error("历史组合组ID超出格式范围；未截断展示。"))}
 let more=rows.len()>50;rows.truncate(50);
 Ok(json!({"revision":rev(&t)?,"groups":rows,"page":page,"has_more":more,"execution_supported":false}))
}
pub(super)fn choices(data:&Path,p:&Value)->R<Value>{
 keys(p,&["page"])?;
 let page=p.get("page").map(|v|v.as_i64().filter(|n|(0..=10_000).contains(n)).ok_or_else(bad)).transpose()?.unwrap_or(0);
 let mut c=connection(data,false)?;current(&c)?;let t=c.transaction_with_behavior(TransactionBehavior::Deferred)?;
 let mut q=t.prepare("SELECT substr(e.id,1,129),substr(e.name,1,256),substr(a.display_name,1,256),substr(d.label,1,256),e.role,e.requires_review,EXISTS(SELECT 1 FROM entry_runtime_intent i WHERE i.entrypoint_id=e.id AND i.review_json IS NOT NULL) FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id JOIN assets a ON a.id=d.asset_id WHERE d.is_archived=0 AND a.archive_status='active' AND e.role IN('primary','secondary','api','cli','train') ORDER BY a.display_name,d.label,e.name,e.id LIMIT 101 OFFSET ?")?;
 let mut rows=q.query_map([page*100],|r|Ok(json!({"entrypoint_id":r.get::<_,String>(0)?,"entrypoint_name":r.get::<_,String>(1)?,"asset":r.get::<_,String>(2)?,"deployment":r.get::<_,String>(3)?,"role":r.get::<_,String>(4)?,"stored_review_present":r.get::<_,bool>(6)?&&!r.get::<_,bool>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.iter().any(|v|token(&v["entrypoint_id"]).is_err()){return Err(group_error("历史入口ID超出格式范围；未截断展示。"))}
 let more=rows.len()>100;rows.truncate(100);
 Ok(json!({"revision":rev(&t)?,"entries":rows,"page":page,"has_more":more,"execution_supported":false,"requires_revalidation":true}))
}
pub(super)fn start_refused(p:&Value)->R<Value>{keys(p,&["group_id","expected_revision","digest","confirm"])?;token(&p["group_id"])?;Err(unavailable())}

//! Metadata-only, explicitly confirmed environment registration. Never runs or changes target files.
use super::*;
use std::collections::BTreeSet;
fn bad()->CoreError{err("ERR_VALIDATION","环境登记参数无效")}
fn stale()->CoreError{err("ERR_STALE_REVISION","环境观察或台账已变化，请重新完整扫描及预览")}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn sha(v:&str)->String{format!("{:x}",Sha256::digest(v.as_bytes()))}
fn uid()->R<String>{let mut b=[0u8;32];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn tok(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn rel(p:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&p.len()<=2048}
fn pathkey(s:&str)->String{if cfg!(windows){s.replace('\\',"/").to_lowercase()}else{s.into()}}
fn under(a:&Path,b:&Path)->bool{let a=pathkey(&a.to_string_lossy());let b=pathkey(&b.to_string_lossy());a==b||a.strip_prefix(b.trim_end_matches('/')).is_some_and(|v|v.starts_with('/'))}
fn ident(v:&Value,vol:&str)->bool{v["volume_id"]==vol&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn decode(s:&str)->R<Value>{if s.len()>528384{return Err(bad())}serde_json::from_str(s).map_err(|_|bad())}
fn keys(p:&Value,k:&[&str])->R<()>{if p.as_object().is_none_or(|x|x.len()!=k.len()||x.keys().any(|s|!k.contains(&s.as_str()))){Err(bad())}else{Ok(())}}
struct Current{root:String,volume:String,receipt:Value,available:bool}
fn current(c:&Connection,rid:&str,sid:&str)->R<Current>{
 let (root,volume,enabled,baseline,depth,exclude):(String,Option<String>,bool,Option<String>,u8,String)=c.query_row("SELECT path,volume_id,is_enabled,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","未找到扫描根"))?;
 let (status,raw):(String,Option<String>)=c.query_row("SELECT s.status,CASE WHEN length(CAST(json_extract(s.summary_json,'$.environment_evidence_v65') AS BLOB))<=528384 THEN json_extract(s.summary_json,'$.environment_evidence_v65') ELSE NULL END FROM scan_sessions s WHERE s.id=?1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?2)",params![sid,rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","本轮不属于所选扫描范围"))?;
 let receipt=match raw{Some(x)=>decode(&x)?,None=>Value::Null};
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 let volume=volume.unwrap_or_default();let ex_ok=serde_json::from_str::<Vec<String>>(&exclude).map_or(false,|v|v.is_empty());
 let active:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')",[],|r|r.get(0))?;
 let enabled_rules:i64=c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get(0))?;
 let available=active==0&&enabled_rules==0&&enabled&&Path::new(&root).is_absolute()&&!volume.is_empty()&&baseline.as_deref()==Some(sid)&&latest.as_deref()==Some(sid)&&status=="completed"&&receipt["version"]==1&&receipt["source"]=="same_scan_environment_markers"&&matches!(receipt["state"].as_str(),Some("complete"|"partial"))&&ident(&receipt["root_identity"],&volume)&&receipt["scan_depth"]==depth&&ex_ok;
 Ok(Current{root,volume,receipt,available})
}
struct Entry{id:String,name:String,kind:String,path:String,metadata:Value}
fn entries(c:&Connection)->R<Vec<Entry>>{
 let mut st=c.prepare("SELECT id,name,env_type,root_path,CASE WHEN length(CAST(metadata_json AS BLOB))<=16384 THEN metadata_json ELSE NULL END FROM environments ORDER BY id LIMIT 4097")?;
 let rows=st.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>4096{return Err(err("ERR_VALIDATION","运行环境台账超出当前安全审查范围"))}
 Ok(rows.into_iter().map(|(id,name,kind,path,raw)|Entry{id,name,kind,path,metadata:raw.and_then(|s|serde_json::from_str(&s).ok()).unwrap_or(Value::Null)}).collect())
}
fn abs(root:&str,path:&str)->std::path::PathBuf{if path=="."{Path::new(root).to_path_buf()}else{Path::new(root).join(path)}}
fn fields(row:&Value)->R<(&str,&str,&str)>{let p=row["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;let m=row["marker"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;let k=row["environment_kind"].as_str().filter(|v|matches!(*v,"venv"|"conda")).ok_or_else(bad)?;
 let suffix=if k=="venv"{"pyvenv.cfg"}else{"conda-meta/history"};let expected=if p=="."{suffix.to_owned()}else{format!("{p}/{suffix}")};if m!=expected{return Err(bad())}Ok((p,m,k))}
fn classify(rows:&[Entry],ctx:&Current,row:&Value)->R<(&'static str,Option<String>)>{let (p,_,k)=fields(row)?;let a=abs(&ctx.root,p).to_string_lossy().to_string();let matches=rows.iter().filter(|e|pathkey(&e.path)==pathkey(&a)||e.metadata["directory_identity"]==row["identity"]).collect::<Vec<_>>();
 if matches.is_empty(){return Ok(("unregistered",None))}
 if matches.len()==1{let e=matches[0];if pathkey(&e.path)==pathkey(&a)&&e.kind==k&&e.metadata["source"]=="observed_environment_v66"&&e.metadata["directory_identity"]==row["identity"]&&e.metadata["marker_identity"]==row["marker_identity"]&&e.metadata["root_identity"]==ctx.receipt["root_identity"]{return Ok(("registered",Some(e.id.clone())))}}
 Ok(("conflict",None))}
fn alias(sid:&str,p:&str)->String{sha(&format!("scope-location\0{sid}\0{p}"))}
fn obs(ctx:&Current)->R<&[Value]>{if ctx.receipt.is_null(){return Ok(&[])}ctx.receipt["items"].as_array().filter(|v|v.len()<=256).map(|v|v.as_slice()).ok_or_else(bad)}
pub fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;let rid=tok(&p["root_id"])?;let sid=tok(&p["session_id"])?;let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let revision=rev(&tx)?;let ctx=current(&tx,rid,sid)?;let rows=entries(&tx)?;let labels=p["include_local_labels"]==true&&Path::new(&ctx.root).is_absolute();
 let mut states=Vec::new();let mut seen=BTreeSet::new();
 for row in obs(&ctx)?{let (path,_,_)=fields(row)?;let (mut state,id)=classify(&rows,&ctx,row)?;if !ctx.available{state="historical"}if let Some(id)=id.as_ref(){if state=="registered"{seen.insert(id.clone());}}states.push(json!({"location_ref":alias(sid,path),"status":state,"environment_id":if state=="registered"{id}else{None}}));}
 let history:Vec<_>=rows.iter().filter(|e|e.metadata["source"]=="observed_environment_v66"&&e.metadata["root_id"]==rid&&!seen.contains(&e.id)).map(|e|json!({"environment_id":e.id,"display_name":if labels{Some(e.name.as_str())}else{None},"environment_kind":e.kind,"status":"unknown_current_scope"})).collect();
 Ok(json!({"revision":revision,"can_register":ctx.available,"items":states,"historical":history,"registered_total_for_root":rows.iter().filter(|e|e.metadata["source"]=="observed_environment_v66"&&e.metadata["root_id"]==rid).count(),"disks_modified":false}))
}
fn select(c:&Connection,p:&Value)->R<(i64,String,String,Current,Value)>{
 let rid=tok(&p["root_id"])?;let sid=tok(&p["session_id"])?;let id=tok(&p["location_ref"])?;let revision=rev(c)?;if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 let ctx=current(c,rid,sid)?;if !ctx.available{return Err(stale())}
 let r=obs(&ctx)?.iter().find(|r|r["path"].as_str().is_some_and(|s|alias(sid,s)==id)).cloned().ok_or_else(||err("ERR_NOT_FOUND","未找到同轮环境"))?;
 if classify(&entries(c)?,&ctx,&r)?.0!="unregistered"{return Err(err("ERR_STALE_REVISION","已登记或存在同路径、身份冲突；不会覆盖原记录"))}
 let (_,marker,_)=fields(&r)?;if !ident(&r["identity"],&ctx.volume)||!ident(&r["marker_identity"],&ctx.volume)||r["identity"]==r["marker_identity"]||marker.split('/').count()>ctx.receipt["scan_depth"].as_u64().unwrap_or(0) as usize+1{return Err(stale())}
 Ok((revision,rid.into(),sid.into(),ctx,r))
}
fn disk(data:&Path,ctx:&Current,row:&Value)->R<()>{
 let (path,marker,k)=fields(row)?;let root=Path::new(&ctx.root);let a=abs(&ctx.root,path);let b=abs(&ctx.root,marker);
 if under(&a,data)||under(data,&a)||under(&b,data)||!a.is_dir()||!b.is_file(){return Err(stale())}
 for (p,i) in [(root,&ctx.receipt["root_identity"]),(a.as_path(),&row["identity"]),(b.as_path(),&row["marker_identity"])]{
   if pandian_scanner::observe_item_identity(p).as_ref()!=Some(i){return Err(stale())}
 }
 // Marker types must not have become ambiguous since scan, including reparse parents.
 let opposite=if k=="venv"{a.join("conda-meta/history")}else{a.join("pyvenv.cfg")};
 if let Some(parent)=opposite.parent(){if link_like(parent){return Err(stale())}}
 match fs::symlink_metadata(&opposite){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},_=>return Err(stale())}Ok(())
}
fn digest(r:i64,rid:&str,sid:&str,ctx:&Current,row:&Value)->String{sha(&json!(["environment_register_v66",r,rid,sid,ctx.root,ctx.receipt["root_identity"],row]).to_string())}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","location_ref","expected_revision"])?;let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let(r,rid,sid,ctx,row)=select(&tx,p)?;disk(data,&ctx,&row)?;
 Ok(json!({"digest":digest(r,&rid,&sid,&ctx,&row),"revision":r,"new_environment_count":1,"new_asset_count":0,"environment_kind":row["environment_kind"],"disk_mutation":false}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","location_ref","expected_revision","digest","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先预览并明确确认登记"))}
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let(r,rid,sid,ctx,row)=select(&tx,p)?;if p["digest"]!=digest(r,&rid,&sid,&ctx,&row){return Err(stale())}disk(data,&ctx,&row)?;
 let (path,marker,k)=fields(&row)?;let full=abs(&ctx.root,path);let name=full.file_name().and_then(|s|s.to_str()).filter(|s|!s.is_empty()&&s.len()<=1024&&!s.chars().any(char::is_control)).ok_or_else(bad)?;
 let full=full.to_str().ok_or_else(bad)?;let id=uid()?;let batch=uid()?;let next=r.checked_add(1).ok_or_else(bad)?;
 let meta=json!({"source":"observed_environment_v66","root_id":rid,"source_session_id":sid,"relative_path":path,"marker_relative":marker,"root_identity":ctx.receipt["root_identity"],"directory_identity":row["identity"],"marker_identity":row["marker_identity"],"explicit_user_confirmation":true,"runtime_verified":false,"exclusive_owner_known":false});
 tx.execute("INSERT INTO environments(id,name,env_type,root_path,managed_by,metadata_json,created_at,updated_at) VALUES(?,?,?,?,'user',?,datetime('now'),datetime('now'))",params![id,name,k,full,meta.to_string()])?;
 tx.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,r,next,json!({"operation":"environment_register_v66","id":id,"metadata":meta,"name":name,"kind":k,"path":full}).to_string()])?;
 tx.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",params![next])?;
 tx.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'environment.register',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"environment_id":id,"disk_mutation":false}).to_string()])?;
 tx.commit()?;Ok(json!({"environment_id":id,"batch_id":batch,"global_revision":next,"new_assets":0,"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认撤销环境记录（不碰磁盘）"))}
 let id=tok(&p["batch_id"])?;let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let r=rev(&tx)?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=tx.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[id],|x|Ok((x.get(0)?,x.get(1)?,x.get(2)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","未找到撤销批次"))?;
 let v=decode(&raw)?;if v["operation"]!="environment_register_v66"||undone||after!=r{return Err(stale())}
 let e=tok(&v["id"])?;let foreign:i64=tx.query_row("SELECT (SELECT count(*) FROM entrypoints WHERE env_id=?1)+(SELECT count(*) FROM asset_relations WHERE target_env_id=?1)",[e],|x|x.get(0))?;
 if foreign!=0{return Err(stale())}
 if tx.execute("DELETE FROM environments WHERE id=? AND name=? AND env_type=? AND root_path=? AND metadata_json=? AND managed_by='user' AND interpreter_path IS NULL AND version IS NULL AND needs_rebuild=0",params![e,v["name"].as_str(),v["kind"].as_str(),v["path"].as_str(),v["metadata"].to_string()])?!=1{return Err(stale())}
 let next=r.checked_add(1).ok_or_else(bad)?;tx.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;tx.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 tx.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'environment.undo',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":id,"environment_id":e,"disk_mutation":false}).to_string()])?;tx.commit()?;Ok(json!({"undone_batch":id,"restored_environments":1,"global_revision":next,"disk_mutation":false}))
}

/// Same V66 classifier and observed-marker disk proof; selected suite only.
pub(crate) fn suite_check(data:&Path,c:&Connection,rid:&str,sid:&str,path:&str)->R<Value>{
 let ctx=current(c,rid,sid)?;if !ctx.available{return Err(stale())}
 let row=obs(&ctx)?.iter().find(|v|v["path"]==path).ok_or_else(stale)?;
 let (state,id)=classify(&entries(c)?,&ctx,row)?;if state=="conflict"{return Err(stale())}disk(data,&ctx,row)?;
 Ok(json!({"row":row,"existing_id":id,"root":ctx.root,"root_identity":ctx.receipt["root_identity"],"volume":ctx.volume}))
}
pub(crate) fn suite_insert(data:&Path,c:&Connection,rid:&str,sid:&str,path:&str)->R<(String,bool)>{
 let x=suite_check(data,c,rid,sid,path)?;if let Some(id)=x["existing_id"].as_str(){return Ok((id.into(),false))}
 let row=&x["row"];let (p,marker,k)=fields(row)?;let full=abs(x["root"].as_str().ok_or_else(bad)?,p);let name=full.file_name().and_then(|s|s.to_str()).ok_or_else(bad)?;let full=full.to_str().ok_or_else(bad)?;let id=uid()?;
 let meta=json!({"source":"observed_environment_v66","root_id":rid,"source_session_id":sid,"relative_path":p,"marker_relative":marker,"root_identity":x["root_identity"],"directory_identity":row["identity"],"marker_identity":row["marker_identity"],"explicit_user_confirmation":true,"runtime_verified":false,"exclusive_owner_known":false});
 c.execute("INSERT INTO environments(id,name,env_type,root_path,managed_by,metadata_json,created_at,updated_at) VALUES(?,?,?,?,'user',?,datetime('now'),datetime('now'))",params![id,name,k,full,meta.to_string()])?;
 Ok((id,true))
}

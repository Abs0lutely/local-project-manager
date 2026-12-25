//! R12: explicitly selected observed single-file script, represented by the formal
//! schema's cli_tool + single_file + script entrypoint. Never executes files.
use super::*;
fn invalid()->CoreError{err("ERR_VALIDATION","只支持在已完整扫描的登记范围内人工登记单文件脚本")}
fn stale()->CoreError{err("ERR_STALE_REVISION","文件、范围或台账已变化，请重新扫描或预览")}
fn revision(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn hash(s:&str)->String{format!("{:x}",Sha256::digest(s.as_bytes()))}
fn uid()->R<String>{let mut bytes=[0u8;16];getrandom::getrandom(&mut bytes).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;Ok(bytes.iter().map(|v|format!("{v:02x}")).collect())}
fn norm(s:&str)->String{if cfg!(windows){s.replace('\\',"/").to_lowercase()}else{s.into()}}
fn inside(p:&str,r:&str)->bool{let p=norm(p);let r=norm(r);p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|v|v.starts_with('/'))}
fn clean(s:&str)->bool{let path=Path::new(s);path.is_absolute()&&s.len()<=32767&&!s.chars().any(char::is_control)&&!path.components().any(|x|matches!(x,std::path::Component::ParentDir|std::path::Component::CurDir))}
fn ident(v:&Value,volume:&str)->bool{v["volume_id"]==volume&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn member(p:&str)->bool{p!="."&&pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&matches!(Path::new(p).extension().and_then(|v|v.to_str()).map(|s|s.to_ascii_lowercase()).as_deref(),Some("py"|"js"|"sh"|"ps1"|"bat"|"cmd"))}
fn validate(p:&Value,apply:bool)->R<(&str,&str)>{
 let core=["display_name","kind","delivery_form","root_path","entrypoint"];let extra=["expected_revision","digest","confirm"];
 if p.as_object().is_none_or(|v|v.keys().any(|k|!core.contains(&k.as_str())&&!(apply&&extra.contains(&k.as_str())))){return Err(invalid())}
 let name=p["display_name"].as_str().filter(|s|!s.trim().is_empty()&&s.len()<=1024&&!s.chars().any(char::is_control)).ok_or_else(invalid)?;
 let path=p["root_path"].as_str().filter(|v|clean(v)).ok_or_else(invalid)?;
 if p["kind"]!="cli_tool"||p["delivery_form"]!="single_file"||(!p["entrypoint"].is_null()&&p["entrypoint"].as_str().is_none_or(|s|!clean(s)||norm(s)!=norm(path))){return Err(invalid())}
 Ok((name,path))
}
#[derive(Clone)]struct Plan{revision:i64,path:String,root:String,root_identity:Value,identity:Value,bytes:Value,sid:String,name:String}
impl Plan{fn digest(&self)->String{hash(&json!(["manual_script_register_v67",self.revision,self.path,self.root,self.root_identity,self.identity,self.bytes,self.sid,self.name]).to_string())}}
fn plan(data:&Path,c:&Connection,p:&Value,apply:bool)->R<Plan>{
 let (name,target)=validate(p,apply)?;let rev=revision(c)?;if apply&&p["expected_revision"].as_i64()!=Some(rev){return Err(stale())}
 let data_path=data.to_str().ok_or_else(invalid)?;if inside(target,data_path){return Err(invalid())}
 let active:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')",[],|r|r.get(0))?;if active!=0{return Err(stale())}
 let enabled_rules:i64=c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get(0))?;if enabled_rules!=0{return Err(stale())}
 let mut q=c.prepare("SELECT id,path,volume_id,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE is_enabled=1 LIMIT 101")?;
 let roots=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,u8>(4)?,r.get::<_,String>(5)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if roots.len()>100{return Err(invalid())}
 let candidates:Vec<_>=roots.iter().filter(|(_,r,..)|inside(target,r)&&norm(target)!=norm(r)).collect();
 let [only]=candidates.as_slice() else{return Err(invalid())};let (rid,root,Some(volume),Some(sid),depth,ex)=*only else{return Err(stale())};
 if !clean(root)||serde_json::from_str::<Vec<String>>(ex).map_or(true,|v|!v.is_empty()){return Err(stale())}
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 if latest.as_ref()!=Some(sid){return Err(stale())}
 let (raw,anchor):(Option<String>,Option<String>)=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END, CASE WHEN length(CAST(json_extract(summary_json,'$.environment_evidence_v65') AS BLOB))<=528384 THEN json_extract(summary_json,'$.environment_evidence_v65') END FROM scan_sessions WHERE id=? AND status='completed'",[sid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
 let doc:Value=serde_json::from_str(&raw.ok_or_else(stale)?).map_err(|_|stale())?;let anchor:Value=serde_json::from_str(&anchor.ok_or_else(stale)?).map_err(|_|stale())?;
 if anchor["scan_depth"]!=*depth||!ident(&anchor["root_identity"],volume)||pandian_scanner::observe_item_identity(Path::new(root)).as_ref()!=Some(&anchor["root_identity"]){return Err(stale())}
 let rows=doc["items"].as_array().filter(|v|v.len()<=4096).ok_or_else(stale)?;
 let matches:Vec<_>=rows.iter().filter(|v|v["path"].as_str().is_some_and(|s|member(s)&&Path::new(root).join(s).to_str().is_some_and(|s|norm(s)==norm(target)))).collect();
 let [row]=matches.as_slice()else{return Err(invalid())};let rel=row["path"].as_str().ok_or_else(invalid)?;
 let absolute=Path::new(root).join(rel);let path=absolute.to_str().ok_or_else(invalid)?.replace('\\',"/");
 if norm(&path)!=norm(target)||inside(&path,data_path)||!ident(&row["identity"],volume)||!absolute.is_file(){return Err(stale())}
 let bytes=pandian_scanner::observe_file_receipt(&absolute,2*1024*1024).ok_or_else(stale)?;
 if bytes["identity"]!=row["identity"]{return Err(stale())}
 let fid=row["identity"]["file_id"].as_str().ok_or_else(stale)?;
 let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM deployments WHERE canonical_path=? OR (volume_id=? AND root_dir_file_id=?)) OR EXISTS(SELECT 1 FROM entrypoints WHERE target_file_id=? AND program_path=?)",params![path,volume,fid,fid,path],|r|r.get(0))?;
 // SQLite's default collation is not a Windows path comparison. Refuse
 // alternate spelling of existing paths too, even after replacement.
 let mut paths=c.prepare("SELECT canonical_path FROM deployments WHERE canonical_path IS NOT NULL LIMIT 4097")?;
 let known=paths.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if known.len()>4096{return Err(invalid())}
 if exists||known.iter().any(|v|norm(v)==norm(&path)){return Err(err("ERR_STALE_REVISION","同一位置或物理文件已经登记，不会重复或覆盖原记录"))}

 // Explicitly selected file only. Do not claim independent usage automatically.
 Ok(Plan{revision:rev,path,root:root.clone(),root_identity:anchor["root_identity"].clone(),identity:row["identity"].clone(),bytes,sid:sid.clone(),name:name.trim().into()})
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(data,&t,p,false)?;
 Ok(json!({"digest":x.digest(),"expected_revision":x.revision,"display_name":x.name,"kind":"cli_tool","delivery_form":"single_file","entrypoint_kind":"script","new_assets":1,"launch_locked":true,"disk_mutation":false}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请先预览并明确确认登记单文件"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let expected=plan(data,&t,p,true)?;if p["digest"]!=expected.digest(){return Err(stale())}drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let x=plan(data,&t,p,true)?;
 if p["digest"]!=x.digest(){return Err(stale())}
 let restore_ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,x.revision],|r|r.get(0))?;if !restore_ok{return Err(stale())}
 let aid=uid()?;let did=uid()?;let eid=uid()?;let batch=uid()?;let next=x.revision.checked_add(1).ok_or_else(invalid)?;let work=Path::new(&x.path).parent().and_then(|p|p.to_str()).ok_or_else(invalid)?;
 let src=json!({"source":"manual_single_file_v67","source_session_id":x.sid,"root_identity":x.root_identity,"file_identity":x.identity,"observed_bytes_sha256":x.bytes["sha256"],"explicit_user_confirmation":true,"runtime_verified":false});
 t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,'cli_tool',datetime('now'),datetime('now'))",params![aid,format!("item-{aid}"),x.name])?;
 t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,source_origin_json,last_seen_scan_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'single_file',?,?,datetime('now'),datetime('now'))",params![did,aid,x.name,x.path,x.path,x.identity["volume_id"].as_str(),x.identity["file_id"].as_str(),src.to_string(),x.sid])?;
 t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,working_dir,requires_review,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,'primary','script',?,?,1,?,'user',datetime('now'),datetime('now'))",params![eid,did,x.name,x.path,work,x.identity["file_id"].as_str()])?;
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,x.revision,next,json!({"operation":"manual_script_register_v67","asset_id":aid,"deployment_id":did,"entrypoint_id":eid,"source":src}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'assets.create_manual',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"asset_id":aid,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"asset_id":aid,"deployment_id":did,"entrypoint_id":eid,"batch_id":batch,"global_revision":next,"restore_point_id":restore,"launch_locked":true,"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认仅撤销台账登记"))}
 let id=p["batch_id"].as_str().ok_or_else(invalid)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let r=revision(&t)?;
 if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if after!=r||undone||v["operation"]!="manual_script_register_v67"{return Err(stale())}
 let aid=v["asset_id"].as_str().ok_or_else(stale)?;let did=v["deployment_id"].as_str().ok_or_else(stale)?;let eid=v["entrypoint_id"].as_str().ok_or_else(stale)?;
 let valid:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.id=?1 AND a.kind='cli_tool' AND a.revision=1 AND d.id=?2 AND d.revision=1 AND d.source_origin_json=?4 AND d.delivery_form='single_file' AND e.id=?3 AND e.kind='script' AND e.requires_review=1 AND e.created_by='user') AND (SELECT count(*) FROM deployments WHERE asset_id=?1)=1 AND (SELECT count(*) FROM entrypoints WHERE deployment_id=?2)=1 AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1)",params![aid,did,eid,v["source"].to_string()],|r|r.get(0))?;
 if !valid{return Err(stale())}
 if t.execute("DELETE FROM assets WHERE id=? AND revision=1",[aid])?!=1{return Err(stale())}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":id,"count":1,"manual_asset":true,"disk_mutation":false}).to_string()])?;t.commit()?;Ok(json!({"undone_batch":id,"restored_manual_assets":1,"global_revision":next,"disk_mutation":false}))
}

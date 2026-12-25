//! Explicit selected physical component assignment; no ownership inferred or execution.
use super::*;
fn invalid()->CoreError{err("ERR_VALIDATION","请选择本轮已观察文件及已登记父项目")}
fn stale()->CoreError{err("ERR_STALE_REVISION","文件、范围或台账已经变化，请重新扫描核对")}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn digest(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn strv<'a>(v:&'a Value,k:&str)->R<&'a str>{v[k].as_str().filter(|v|!v.is_empty()).ok_or_else(invalid)}
fn keys(p:&Value,ks:&[&str])->R<()>{if p.as_object().is_none_or(|m|m.keys().any(|k|!ks.contains(&k.as_str()))){Err(invalid())}else{Ok(())}}
fn norm(x:&str)->String{if cfg!(windows){x.replace('\\',"/").to_lowercase()}else{x.into()}}
fn inside(p:&str,r:&str)->bool{let(p,r)=(norm(p),norm(r));p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|x|x.starts_with('/'))}
fn below(p:&str,r:&str)->bool{norm(p)!=norm(r)&&inside(p,r)}
fn clean(p:&str)->bool{Path::new(p).is_absolute()&&!p.starts_with("//")&&!p.starts_with("\\\\")&&!p.chars().any(char::is_control)&&p.len()<=32760&&!Path::new(p).components().any(|x|matches!(x,std::path::Component::ParentDir|std::path::Component::CurDir))}
fn no_scan(c:&Connection)->R<()>{let busy:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get(0))?;if busy{Err(stale())}else{Ok(())}}
pub(crate) fn no_lock(c:&Connection,p:&str,id:&Value,aid:Option<&str>)->R<()>{
 let scoped=format!("{}:{}",strv(id,"volume_id")?,strv(id,"file_id")?);
 let mut q=c.prepare("SELECT scope_type,scope_value,payload_json FROM user_overrides LIMIT 4097")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>4096{return Err(invalid())}
 for(k,v,raw)in rows{let x:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if (k=="file_id"&&v==scoped)||(k=="canonical_path"&&norm(&v)==norm(p))||(k=="asset"&&aid==Some(v.as_str()))||x["identity"]==*id||x["path"].as_str().is_some_and(|v|norm(v)==norm(p)){return Err(err("ERR_STALE_REVISION","已有人工分类决定，不覆盖原锁"))}}
 Ok(())
}
fn scope(data:&Path,c:&Connection,p:&Value)->R<Value>{
 no_scan(c)?;let sid=strv(p,"scan_id")?;let rel=strv(p,"relative_path")?;
 if rel=="."||!rel.to_ascii_lowercase().ends_with(".exe")||!pandian_native_catalog_bridge::relation_evidence::relation_path(rel){return Err(invalid())}
 let mut q=c.prepare("SELECT id,path,volume_id,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE is_enabled=1 LIMIT 101")?;
 let roots=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,u8>(4)?,r.get::<_,String>(5)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if roots.len()>100{return Err(invalid())}
 let sel:Vec<_>=roots.iter().filter(|r|r.3.as_deref()==Some(sid)).collect();let [one]=sel.as_slice()else{return Err(stale())};
 let(rid,root,Some(vol),_,depth,ex)=*one else{return Err(stale())};
 if !clean(root)||serde_json::from_str::<Vec<String>>(ex).map_or(true,|v|!v.is_empty()){return Err(stale())}
 let path=Path::new(root).join(rel).to_str().ok_or_else(invalid)?.replace('\\',"/");
 if !below(&path,root)||inside(&path,data.to_str().ok_or_else(invalid)?)||roots.iter().filter(|r|inside(&path,&r.1)).count()!=1{return Err(stale())}
 let last:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 if last.as_deref()!=Some(sid){return Err(stale())}
 let bad:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=? AND root_id=? AND status!='completed')",params![sid,rid],|r|r.get(0))?;if bad{return Err(stale())}
 let(raw,ar):(Option<String>,Option<String>)=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END, CASE WHEN length(CAST(json_extract(summary_json,'$.environment_evidence_v65') AS BLOB))<=528384 THEN json_extract(summary_json,'$.environment_evidence_v65') END FROM scan_sessions WHERE id=? AND status='completed'",[sid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
 let obs:Value=serde_json::from_str(&raw.ok_or_else(stale)?).map_err(|_|stale())?;let anchor:Value=serde_json::from_str(&ar.ok_or_else(stale)?).map_err(|_|stale())?;
 if anchor["scan_depth"]!=*depth||anchor["root_identity"]["volume_id"]!=*vol||pandian_scanner::observe_item_identity(Path::new(root)).as_ref()!=Some(&anchor["root_identity"]){return Err(stale())}
 let matches:Vec<_>=obs["items"].as_array().filter(|v|v.len()<=4096).ok_or_else(stale)?.iter().filter(|v|v["path"]==rel).collect();let [row]=matches.as_slice()else{return Err(invalid())};
 let target=row["id"].as_str().ok_or_else(stale)?;
 crate::root_review_v124::target_guard(c,sid,target)?;
 let stamp=pandian_scanner::observe_component_stamp(Path::new(&path)).ok_or_else(stale)?;
 if stamp["identity"]!=row["identity"]||stamp["identity"]["volume_id"]!=*vol||stamp["link_count"]!=1{return Err(stale())}
 no_lock(c,&path,&stamp["identity"],None)?;
 Ok(json!({"scan_id":sid,"root_id":rid,"root":root,"root_identity":anchor["root_identity"],"file_path":path,"relative_path":rel,"identity":row["identity"],"stamp":stamp}))
}
fn parents(c:&Connection,s:&Value)->R<Vec<Value>>{
 let mut q=c.prepare("SELECT a.id,a.display_name,a.revision,d.id,d.canonical_path,d.volume_id,d.root_dir_file_id FROM assets a JOIN deployments d ON d.asset_id=a.id WHERE a.kind='project' AND a.archive_status='active' AND d.is_archived=0 AND d.canonical_path IS NOT NULL AND NOT EXISTS (SELECT 1 FROM asset_relations WHERE target_asset_id=a.id AND relation_type IN ('parent_child','bundled_component')) LIMIT 4097")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,Option<String>>(6)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>4096{return Err(invalid())}
 let mut out=vec![];
 for(a,n,r,d,path,v,f)in rows{let(Some(v),Some(f))=(v,f)else{continue};
 if !clean(&path)||!inside(&path,strv(s,"root")?)||!below(strv(s,"file_path")?,&path)||s["identity"]["volume_id"]!=v{continue}
 let id=json!({"volume_id":v,"file_id":f});
 if Path::new(&path).is_dir()&&pandian_scanner::observe_item_identity(Path::new(&path)).as_ref()==Some(&id){out.push(json!({"asset_id":a,"asset_revision":r,"name":n,"deployment_id":d,"path":path,"identity":id}))}
 }Ok(out)
}
fn existing(c:&Connection,s:&Value)->R<Value>{
 let path=strv(s,"file_path")?;let id=&s["identity"];let vol=strv(id,"volume_id")?;let fid=strv(id,"file_id")?;
 let mut q=c.prepare("SELECT d.id,d.asset_id,d.canonical_path,d.volume_id,d.root_dir_file_id,d.source_origin_json,a.revision,a.kind FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.canonical_path IS NOT NULL LIMIT 4097")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?,r.get::<_,i64>(6)?,r.get::<_,String>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>4096{return Err(invalid())}
 let matches:Vec<_>=rows.iter().filter(|x|norm(&x.2)==norm(path)||x.3.as_deref()==Some(vol)&&x.4.as_deref()==Some(fid)).collect();
 let entry:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM entrypoints WHERE target_file_id=? OR program_path=?)",params![fid,path],|r|r.get(0))?;
 if matches.is_empty(){if entry{return Err(stale())}return Ok(Value::Null)}
 let [x]=matches.as_slice()else{return Err(stale())};let src:Value=serde_json::from_str(&x.5).map_err(|_|stale())?;
 if norm(&x.2)!=norm(path)||x.3.as_deref()!=Some(vol)||x.4.as_deref()!=Some(fid)||src["source"]!="explicit_component_v76"||src["file_identity"]!=*id||x.7!="cli_tool"{return Err(err("ERR_STALE_REVISION","同位置或文件已有登记或换物，不覆盖原台账"))}
 no_lock(c,path,id,Some(&x.1))?;
 let conflict:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1) OR (SELECT count(*) FROM deployments WHERE asset_id=?1)!=1 OR (SELECT count(*) FROM entrypoints WHERE deployment_id=?2 AND target_file_id=?3 AND requires_review=1)!=1 OR (SELECT count(*) FROM entrypoints WHERE deployment_id=?2)!=1",params![x.1,x.0,fid],|r|r.get(0))?;
 if conflict{return Err(err("ERR_STALE_REVISION","已有归属或其他关系，不多父、不覆盖"))}
 Ok(json!({"asset_id":x.1,"deployment_id":x.0,"asset_revision":x.6}))
}
pub fn choices(data:&Path,p:&Value)->R<Value>{
 keys(p,&["scan_id","relative_path"])?;let c=connection(data,false)?;let s=scope(data,&c,p)?;let prior=existing(&c,&s)?;
 Ok(json!({"choices":parents(&c,&s)?,"expected_revision":rev(&c)?,"ownership_inferred":false,"relative_path":s["relative_path"],"existing":prior}))
}
fn relation(c:&Connection,id:&str)->R<Value>{
 let row=c.query_row("SELECT id,source_asset_id,target_asset_id,evidence_json,created_at FROM asset_relations WHERE id=? AND relation_type='bundled_component' AND link_mechanism='explicit' AND created_by='user'",[id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"parent_asset_id":r.get::<_,String>(1)?,"child_asset_id":r.get::<_,String>(2)?,"raw":r.get::<_,String>(3)?,"created_at":r.get::<_,String>(4)?}))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(strv(&row,"raw")?).map_err(|_|stale())?;if v["format"]!="explicit_component_v76"||v["parent"]["asset_id"]!=row["parent_asset_id"]||v["child_asset_id"]!=row["child_asset_id"]{return Err(stale())}Ok(row)
}
fn plan(data:&Path,c:&Connection,p:&Value,apply:bool)->R<Value>{
 let a=strv(p,"action")?;let mut ks=if a=="mark_bundled"{vec!["action","scan_id","relative_path","parent_asset_id","parent_deployment_id"]}else if a=="unassign_parent"{vec!["action","relation_id"]}else{return Err(invalid())};
 if apply{ks.extend(["confirm","expected_revision","digest"])}keys(p,&ks)?;no_scan(c)?;let r=rev(c)?;if apply&&p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 if a=="unassign_parent"{return Ok(json!({"action":a,"revision":r,"relation":relation(c,strv(p,"relation_id")?)?}))}
 let scope=scope(data,c,p)?;let prior=existing(c,&scope)?;let opts=parents(c,&scope)?;let selected:Vec<_>=opts.iter().filter(|x|x["asset_id"]==p["parent_asset_id"]&&x["deployment_id"]==p["parent_deployment_id"]).collect();let [parent]=selected.as_slice()else{return Err(invalid())};
 Ok(json!({"action":a,"revision":r,"scope":scope,"parent":parent,"existing":prior}))
}
pub fn preview(data:&Path,p:&Value)->R<Value>{let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(data,&t,p,false)?;Ok(json!({"expected_revision":x["revision"],"digest":digest(&x),"action":x["action"],"parent":x["parent"],"file_path":x["scope"]["file_path"],"creates_child":x["action"]=="mark_bundled"&&x["existing"].is_null(),"disk_mutation":false,"ownership_inferred":false}))}
fn insert_relation(t:&Connection,row:&Value)->R<()>{
 t.execute("INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'bundled_component','explicit',?,'user',?)",params![strv(row,"id")?,strv(row,"parent_asset_id")?,strv(row,"child_asset_id")?,strv(row,"raw")?,strv(row,"created_at")?])?;Ok(())
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","预览并明确确认后才变更台账，不执行文件"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(data,&t,p,true)?;if p["digest"]!=digest(&x){return Err(stale())}drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let x=plan(data,&t,p,true)?;if p["digest"]!=digest(&x){return Err(stale())}
 let r=x["revision"].as_i64().ok_or_else(stale)?;let next=r.checked_add(1).ok_or_else(stale)?;
 let safe:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,r],|r|r.get(0))?;if !safe{return Err(stale())}
 let batch=uid()?;let row;let mut created=Value::Null;
 if x["action"]=="unassign_parent"{row=x["relation"].clone();if t.execute("DELETE FROM asset_relations WHERE id=? AND evidence_json=?",params![strv(&row,"id")?,strv(&row,"raw")?])?!=1{return Err(stale())}}
 else{
  let s=&x["scope"];let id=&s["identity"];let path=strv(s,"file_path")?;let name=Path::new(path).file_name().and_then(|v|v.to_str()).ok_or_else(invalid)?;let work=Path::new(path).parent().and_then(|s|s.to_str()).ok_or_else(invalid)?;
  let(a,d)=if x["existing"].is_null(){let a=uid()?;let d=uid()?;let e=uid()?;
   let src=json!({"source":"explicit_component_v76","file_identity":id,"source_session_id":s["scan_id"],"path":path,"runtime_verified":false});
   t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,'cli_tool',datetime('now'),datetime('now'))",params![a,format!("item-{a}"),name])?;
   t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,source_origin_json,last_seen_scan_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'single_file',?,?,datetime('now'),datetime('now'))",params![d,a,name,path,path,strv(id,"volume_id")?,strv(id,"file_id")?,src.to_string(),strv(s,"scan_id")?])?;
   t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,working_dir,requires_review,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,'primary','executable',?,?,1,?,'user',datetime('now'),datetime('now'))",params![e,d,name,path,work,strv(id,"file_id")?])?;
   created=json!({"asset":a,"deployment":d,"entry":e,"source":src});(a,d)
  }else{(strv(&x["existing"],"asset_id")?.to_owned(),strv(&x["existing"],"deployment_id")?.to_owned())};
  let rel=uid()?;let time:String=t.query_row("SELECT datetime('now')",[],|r|r.get(0))?;
  let evidence=json!({"format":"explicit_component_v76","parent":x["parent"],"child_asset_id":a,"child_deployment_id":d,"scope":s,"basis":"explicit_user_selection","runtime_verified":false});
  row=json!({"id":rel,"parent_asset_id":x["parent"]["asset_id"],"child_asset_id":a,"raw":evidence.to_string(),"created_at":time});
  insert_relation(&t,&row)?;
 }
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,r,next,json!({"operation":"component_relation_v76","action":x["action"],"relation":row,"created":created}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'assets.adjust_relation',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"relation_id":row["id"],"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"relation_id":row["id"],"child_asset_id":row["child_asset_id"],"parent_asset_id":row["parent_asset_id"],"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认仅撤销台账关系"))}
 let batch=strv(p,"batch_id")?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;no_scan(&t)?;let r=rev(&t)?;
 if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let(after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if after!=r||undone||v["operation"]!="component_relation_v76"{return Err(stale())}
 let row=&v["relation"];
 if v["action"]=="mark_bundled"{
  if relation(&t,strv(row,"id")?)?!=*row||t.execute("DELETE FROM asset_relations WHERE id=?",[strv(row,"id")?])?!=1{return Err(stale())}
  let created=&v["created"];if !created.is_null(){let a=strv(created,"asset")?;let d=strv(created,"deployment")?;let e=strv(created,"entry")?;
   let ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.id=?1 AND a.revision=1 AND d.id=?2 AND d.revision=1 AND d.source_origin_json=?4 AND e.id=?3 AND e.requires_review=1) AND (SELECT count(*) FROM deployments WHERE asset_id=?1)=1 AND (SELECT count(*) FROM entrypoints WHERE deployment_id=?2)=1 AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1)",params![a,d,e,created["source"].to_string()],|r|r.get(0))?;
   if !ok||t.execute("DELETE FROM assets WHERE id=? AND revision=1",[a])?!=1{return Err(stale())}
  }
 }else if v["action"]=="unassign_parent"{
  let child=strv(row,"child_asset_id")?;let parent=strv(row,"parent_asset_id")?;
  let free:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE id=?1) AND EXISTS(SELECT 1 FROM assets WHERE id=?2) AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1 OR target_asset_id=?2 AND relation_type IN ('parent_child','bundled_component'))",params![child,parent],|r|r.get(0))?;
  if !free{return Err(stale())}
  // Undo restores the original historical record, never a new object at that path.
  insert_relation(&t,row)?;
 }else{return Err(stale())}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"undone_batch":batch,"global_revision":next,"disk_mutation":false}))
}
pub fn attach(c:&Connection,id:&str,asset:&mut Value)->R<()>{
 let mut q=c.prepare("SELECT r.id,r.source_asset_id,r.target_asset_id,p.display_name,ch.display_name,r.evidence_json FROM asset_relations r JOIN assets p ON p.id=r.source_asset_id JOIN assets ch ON ch.id=r.target_asset_id WHERE r.relation_type='bundled_component' AND (r.source_asset_id=?1 OR r.target_asset_id=?1) ORDER BY r.id LIMIT 101")?;
 let rows=q.query_map([id],|r|{let raw:String=r.get(5)?;let e:Value=serde_json::from_str(&raw).unwrap_or(Value::Null);Ok(json!({"relation_id":r.get::<_,String>(0)?,"parent_asset_id":r.get::<_,String>(1)?,"child_asset_id":r.get::<_,String>(2)?,"parent_name":r.get::<_,String>(3)?,"child_name":r.get::<_,String>(4)?,"explicit_user":e["format"]=="explicit_component_v76","historical":true,"last_confirmed_path":e["scope"]["file_path"]}))})?.collect::<rusqlite::Result<Vec<_>>>()?;
 asset["component_relations"]=json!(rows.iter().take(100).collect::<Vec<_>>());asset["component_relations_truncated"]=json!(rows.len()>100);Ok(())
}

mod learning;
pub(crate) use learning::status as learning_status;

mod personal_drafts;
pub(crate) use personal_drafts::{preview as draft_preview,save as draft_save,list as draft_list,simulate as draft_simulate,withdraw_preview as draft_withdraw_preview,withdraw as draft_withdraw};

mod personal_advice;
pub(crate) use personal_advice::{active_receipt as advice_active_receipt,active_receipt_from_set as advice_active_receipt_from_set,toggle_preview as advice_toggle_preview,toggle as advice_toggle};

pub(crate) use personal_advice::{project as advice_project,read as advice_read};

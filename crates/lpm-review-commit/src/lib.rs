//! Explicit, reversible ledger registration. Does not read file contents or run a target.
//! Caller resolves filters server-side, reopens the initialized native ledger, creates a verified catalog
//! restore point, and supplies a read-only no-follow identity observer. Raw paths never come from the UI.
mod catalog_schema;
pub mod manual_pin;
use rusqlite::{params,Connection,OptionalExtension,TransactionBehavior};
use serde_json::{Value as V,json};
use sha2::{Digest,Sha256};
use std::{collections::BTreeSet,path::{Path,PathBuf,Component}};
pub type R<T>=Result<T,String>;
fn db(_:rusqlite::Error)->String{"ERR_REVIEW_STORAGE".into()}
fn invalid()->String{"ERR_VALIDATION".into()}
fn nonce()->R<String>{let mut b=[0;16];getrandom::getrandom(&mut b).map_err(|_|"ERR_RANDOM")?;Ok(b.iter().map(|n|format!("{n:02x}")).collect())}
fn tok(s:&str)->bool{!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b".:_-".contains(&b))}
fn relative(s:&str)->bool{s=="."||!s.is_empty()&&s.len()<=32760&&s.split('/').all(|part|!part.is_empty()&&part!="."&&part!=".."&&!part.contains([':', '\\','<','>','*','?','|','"'])&&!part.chars().any(char::is_control))}
fn current(c:&Connection)->R<i64>{
 if c.pragma_query_value(None,"foreign_keys",|r|r.get::<_,i64>(0)).map_err(db)?!=1{
    return Err("ERR_DB_INCOMPATIBLE".into())
 }
 let version=c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).map_err(db)?;
 match version {
    2..=10=>{},
    11..=24=>catalog_schema::verify(c,version)?,
    _=>return Err("ERR_DB_INCOMPATIBLE".into())
 }
 c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0)).map_err(db)
}
fn check(c:&Connection,expected:i64)->R<()> {if current(c)?!=expected||expected==i64::MAX{return Err("ERR_STALE_REVISION".into())}Ok(())}
fn bump(c:&Connection,old:i64)->R<()> {if c.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=datetime('now') WHERE id=1 AND global_revision=?",[old]).map_err(db)?!=1{return Err("ERR_STALE_REVISION".into())}Ok(())}
struct Item{id:String,state:String,change:String,prior:Option<String>,prop:V,root:String,volume:String,covered:bool,pinned_exe_mode:&'static str}
// Explicit user-pinned standalone CLI executable: not a guessed launch
// entry from a filename, and not a promoted discovery role. Only an exact
// ordinary file in this fresh covered scan with an active independent pin.
fn requests_pinned_exe(p:&V)->bool{
 p["kind"]=="cli_tool"&&p["delivery_form"]=="single_file"&&p["manual_decision"]["state"]=="retained_same_identity"&&p["manual_decision"]["kind"]=="cli_tool"&&p["manual_decision"]["independent"]==true&&p["manual_decision"]["identity"]==p["identity"]&&p["owner"].is_null()&&p["manual_non_independent"]!=true&&p["manual_bulk_kind"].as_str().is_none_or(|k|k=="cli_tool")&&p["entries"].as_array().is_some_and(Vec::is_empty)&&p["path"].as_str().is_some_and(|p|p!="."&&relative(p)&&p.to_ascii_lowercase().ends_with(".exe"))
}
fn pinned_exe_mode(c:&Connection,sid:&str,rid:&str,root:&str,volume:&str,p:&V,prior:Option<&str>)->R<&'static str>{
 if !requests_pinned_exe(p){return Ok("none")}
 if p["manual_projection_stale"]==true{return Ok("unverified")}
 let fresh:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM scan_roots r WHERE r.id=? AND r.is_enabled=1 AND r.last_baseline_scan_id=? AND r.volume_id=? AND r.last_baseline_scan_id=(SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage v WHERE s.id=v.scan_id AND v.root_id=r.id) ORDER BY s.rowid DESC LIMIT 1)) AND NOT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",params![rid,sid,volume],|r|r.get(0)).map_err(db)?;
 if !fresh{return Ok("unverified")}
 let raw:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1048576 THEN json_extract(summary_json,'$.manual_observations_v52') END FROM scan_sessions WHERE id=? AND status='completed'",[sid],|r|r.get(0)).optional().map_err(db)?.flatten();
 let Some(doc)=raw.and_then(|v|serde_json::from_str::<V>(&v).ok())else{return Ok("unverified")};
 if !matches!(doc["state"].as_str(),Some("complete"|"partial")){return Ok("unverified")}
 let digest=p["decision_evidence_digest"].as_str().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()));
 let seen=doc["items"].as_array().into_iter().flatten().filter(|r|r["path"]==p["path"]&&r["identity"]==p["identity"]&&r["decision_evidence_digest"].as_str()==digest).count();
 if digest.is_none()||seen!=1||p["identity"]["volume_id"]!=volume{return Ok("unverified")}
 let full=Path::new(root).join(p["path"].as_str().ok_or_else(invalid)?).to_string_lossy().replace('\\',"/");
 let Some(fid)=p["identity"]["file_id"].as_str().filter(|s|tok(s))else{return Ok("unverified")};
 let mut q=c.prepare("SELECT d.id,d.asset_id,d.canonical_path,d.volume_id,d.root_dir_file_id,d.delivery_form,a.kind FROM deployments d JOIN assets a ON d.asset_id=a.id WHERE d.canonical_path=? OR (d.volume_id=? AND d.root_dir_file_id=?) ORDER BY d.id LIMIT 2").map_err(db)?;
 let rows=q.query_map(params![full,volume,fid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?))).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
 match rows.as_slice(){
  [] if prior.is_none()=>Ok("new"),
  [(did,aid,Some(cp),Some(v),Some(f),delivery,kind)] if cp==&full&&v==volume&&f==fid&&delivery=="single_file"&&kind=="cli_tool"&&prior.is_none_or(|old|old==aid)=>{
    let count:i64=c.query_row("SELECT count(*) FROM entrypoints WHERE deployment_id=?",[did],|r|r.get(0)).map_err(db)?;
    if count==0{return Ok("repair")}
    let matching:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM entrypoints WHERE deployment_id=? AND replace(program_path,char(92),'/')=? AND target_file_id=? AND kind='executable' AND role IN ('primary','cli') AND requires_review=1 AND is_preferred=0)",params![did,full,fid],|r|r.get(0)).map_err(db)?;
    Ok(if matching{"already"}else{"conflict"})
  },
  _=>Ok("conflict")
 }
}
fn insert_locked_self(t:&Connection,did:&str,path:&Path,fid:&str)->R<String>{
 let label=path.file_name().and_then(|n|n.to_str()).filter(|s|!s.is_empty()&&s.len()<=1024).ok_or_else(invalid)?;
 let pathstr=path.to_str().ok_or_else(invalid)?.replace('\\',"/");let work=path.parent().and_then(Path::to_str).ok_or_else(invalid)?.replace('\\',"/");let eid=nonce()?;
 t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,working_dir,requires_review,is_preferred,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,'primary','executable',?,?,1,0,?,'user',datetime('now'),datetime('now'))",params![eid,did,label,pathstr,work,fid]).map_err(db)?;
 Ok(eid)
}
fn current_rule_receipt(c:&Connection,sid:&str)->R<()>{
 let (hash,raw):(String,Option<String>)=c.query_row("SELECT rule_engine_hash,json_extract(summary_json,'$.rule_snapshot_v85') FROM scan_sessions WHERE id=?",[sid],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 let receipt=match raw{Some(raw)=>serde_json::from_str::<V>(&raw).map_err(|_|"ERR_STALE_REVISION")?,None=>V::Null};
 // Exact transaction snapshot guard, shared with scan publication.
 // Personal sidecar entries are never actual generic review candidates.
 pandian_native_catalog_bridge::recheck_rules(c,&receipt,&hash).map_err(|_|"ERR_STALE_REVISION".into())
}

fn plan(c:&Connection,sid:&str,ids:&[String],action:&str,ver:i64,component_pin:bool)->R<(Vec<Item>,String)>{
 check(c,ver)?;
 if !tok(sid)||!matches!(action,"accept"|"reject")||ids.is_empty()||ids.len()>100_000{return Err(invalid())}
 let sorted:BTreeSet<_>=ids.iter().collect();if sorted.len()!=ids.len()||!sorted.iter().all(|id|tok(id)){return Err(invalid())}
 let status:Option<String>=c.query_row("SELECT status FROM scan_sessions WHERE id=?",[sid],|r|r.get(0)).optional().map_err(db)?;
 if status.as_deref()!=Some("completed"){return Err("ERR_REVIEW_SESSION".into())}
 if action=="accept"{current_rule_receipt(c,sid)?;}
 let mut roots=c.prepare("SELECT DISTINCT r.id,r.path,r.volume_id FROM scan_roots r JOIN scan_coverage v ON v.root_id=r.id WHERE v.scan_id=? ORDER BY r.id").map_err(db)?;
 let roots:std::collections::BTreeMap<String,(String,String)>=roots.query_map([sid],|r|Ok((r.get(0)?,(r.get(1)?,r.get(2)?)))).map_err(db)?.collect::<Result<_,_>>().map_err(db)?;
 // Every accepted registration must fall within an observed branch; incomplete siblings do not veto it.
 let mut cm=std::collections::BTreeMap::<(String,String),bool>::new();
 {let mut st=c.prepare("SELECT root_id,target_path,status FROM scan_coverage WHERE scan_id=?").map_err(db)?;let mut it=st.query([sid]).map_err(db)?;while let Some(rec)=it.next().map_err(db)?{let rid:Option<String>=rec.get(0).map_err(db)?;let path:String=rec.get(1).map_err(db)?;let status:String=rec.get(2).map_err(db)?;if let Some(rid)=rid{*cm.entry((rid,path.replace('\\',"/"))).or_insert(true)&=status=="completed";}}}
 let mut q=c.prepare("SELECT review_state,change_type,proposed_asset_json,target_asset_id,tier FROM discovery_candidates WHERE scan_id=? AND id=?").map_err(db)?;
 let mut all=Vec::with_capacity(ids.len());let mut digest=Sha256::new();digest.update(json!(["review.v1",ver,sid,action]).to_string());
 for id in sorted{let (state,change,raw,prior,tier):(String,String,String,Option<String>,String)=q.query_row(params![sid,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(db)?.ok_or("ERR_SELECTION_CHANGED")?;
 let mut prop:V=serde_json::from_str(&raw).map_err(|_|"ERR_DB_INCOMPATIBLE")?;
 if !matches!(state.as_str(),"unreviewed"|"deferred")||tier=="excluded_log"&&!(component_pin&&prop["kind"]=="component"&&(prop["verified_component_projection"]==true&&prop["owner"].is_string()||prop["verified_distribution_member_projection"]==true&&prop["distribution_owner"].is_string())){return Err("ERR_SELECTION_CHANGED".into())}
 let (rid,(root,volume))=match prop.get("root_id"){Some(V::String(rid))=>roots.get_key_value(rid),None|Some(V::Null) if roots.len()==1=>roots.first_key_value(),_=>None}.ok_or("ERR_AMBIGUOUS_SCOPE")?;
 if root.starts_with("pandian-local-anonymous:")||!Path::new(root).is_absolute()||Path::new(root).components().any(|x|matches!(x,Component::ParentDir|Component::CurDir)){return Err("ERR_SCOPE_UNAVAILABLE".into())}
 let covered=prop["path"].as_str().filter(|r|relative(r)).is_some_and(|r|{let plain=root.replace('\\',"/");let mut cursor=plain.clone();let mut seen=false;for segment in std::iter::once("").chain(r.split('/').filter(|v|*v!=".")){if !segment.is_empty(){cursor=format!("{}/{}",cursor.trim_end_matches('/'),segment);}if let Some(ok)=cm.get(&(rid.clone(),cursor.clone())){if !ok{return false}seen=true;}}seen});
 // A newly recorded/undone pin cannot be bypassed by registering an older projected candidate.
 if action=="accept" && manual_pin::projection_stale(c,&prop,root)? {prop["manual_projection_stale"]=json!(true);}
 if action=="accept"&&prop["source_declaration_state_v111"]=="local_statement"{
   let fresh:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM scan_roots r WHERE id=?2 AND is_enabled=1 AND volume_id=?3 AND last_baseline_scan_id=?1 AND last_baseline_scan_id=(SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND v.root_id=r.id) ORDER BY s.rowid DESC LIMIT 1)) AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status!='completed' AND NOT(status='excluded' AND reason_code='git_objects_not_traversed')) AND NOT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",params![sid,rid,volume],|r|r.get(0)).map_err(db)?;
   prop["source_declaration_stale_v111"]=json!(!fresh);digest.update(json!(["source_declaration_current_v111",fresh]).to_string());
 }
 let pinned_exe_mode=if action=="accept"{pinned_exe_mode(c,sid,rid,root,volume,&prop,prior.as_deref())?}else{"none"};
 digest.update(json!([id,state,change,prior,tier,raw,root,volume,covered,prop["manual_projection_stale"],pinned_exe_mode]).to_string()); all.push(Item{id:id.clone(),state,change,prior,prop,root:root.clone(),volume:volume.clone(),covered,pinned_exe_mode});
 }Ok((all,format!("{:x}",digest.finalize())))
}
fn shape(i:&Item)->Result<(&str,&str,PathBuf),&'static str>{
 if !i.covered{return Err("candidate_branch_not_fully_observed")}
 if i.prop["manual_projection_stale"]==true{return Err("manual_decision_requires_fresh_scan")}
 if i.prop["source_declaration_stale_v111"]==true{return Err("source_declaration_requires_fresh_scan")}
 if i.prop["scope_projection"]!="recognition_v1"{return Err("unverified_projection")}
 if i.pinned_exe_mode=="unverified"{return Err("pinned_executable_evidence_missing_or_stale")}
 if i.pinned_exe_mode=="conflict"{return Err("existing_entrypoint_needs_separate_review")}
 if matches!(i.change.as_str(),"conflict"|"reclassified"|"moved_hint"|"missing"|"offline"){return Err("existing_record_needs_separate_review")}
 if !i.prop["owner"].is_null()||i.prop["manual_non_independent"]==true{return Err("confirm_relationship_instead")}
 let management=|k:&str|matches!(k,"app"|"package"|"project"|"cli_tool"|"learning_collection"|"portable"|"resource_pack");
 let recognized=i.prop["kind"].as_str().filter(|k|management(k)).ok_or("choose_management_role_first")?;
 // Label edits cannot grant eligibility the rule projection did not establish (e.g. incomplete archives).
 let kind=i.prop["manual_bulk_kind"].as_str().unwrap_or(recognized);
 if !management(kind){return Err("choose_management_role_first")}
 let delivery=i.prop["delivery_form"].as_str().filter(|d|matches!(*d,"installed"|"portable"|"repack"|"self_deployed"|"source_archive"|"dev_repo"|"single_file"|"unknown")).ok_or("delivery_form_unsupported")?;
 let p=i.prop["path"].as_str().filter(|p|relative(p)).ok_or("unsafe_relative_path")?; let base=Path::new(&i.root);let path=if p=="."{base.to_owned()}else{base.join(p)};
 let fileid=i.prop["identity"]["file_id"].as_str().filter(|s|tok(s)).ok_or("physical_identity_missing")?;
 if i.prop["identity"]["volume_id"]!=i.volume||fileid.is_empty(){return Err("physical_identity_missing")}
 Ok((kind,delivery,path))
}
pub fn preview(c:&Connection,sid:&str,ids:&[String],action:&str,expected:i64)->R<V>{
 let t=c.unchecked_transaction().map_err(db)?;let (items,digest)=plan(&t,sid,ids,action,expected,false)?;
 let mut reasons=std::collections::BTreeMap::<&str,usize>::new(); let mut ready=0;let mut pinned_entries=0;let mut repaired_entries=0;
 for v in &items{if action=="reject"{ready+=1}else{match shape(v){Ok(_)=>{ready+=1;if v.pinned_exe_mode=="new"{pinned_entries+=1}if v.pinned_exe_mode=="repair"{repaired_entries+=1}},Err(r)=>*reasons.entry(r).or_default()+=1}}}
 t.commit().map_err(db)?;Ok(json!({"scan_id":sid,"action":action,"selected_count":items.len(),"eligible_before_disk_check":ready,"new_pinned_executable_entries":pinned_entries,"repair_missing_pinned_entries":repaired_entries,"not_eligible_reasons":reasons,"expected_global_revision":expected,"digest":digest,"will_not_launch_or_modify_files":true}))
}
pub fn apply(c:&mut Connection,sid:&str,ids:&[String],action:&str,expected:i64,digest:&str,restore:&str,observe:impl Fn(&Path)->Option<V>)->R<V>{
 apply_checked(c,sid,ids,action,expected,digest,restore,observe,|_|None)
}
pub fn apply_checked(c:&mut Connection,sid:&str,ids:&[String],action:&str,expected:i64,digest:&str,restore:&str,observe:impl Fn(&Path)->Option<V>,observe_regular:impl Fn(&Path)->Option<V>)->R<V>{
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
 let (items,actual)=plan(&t,sid,ids,action,expected,false)?;if actual!=digest{return Err("ERR_SELECTION_CHANGED".into())}
 if !tok(restore)||!t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,expected],|r|r.get::<_,bool>(0)).map_err(db)?{return Err("ERR_RESTORE_POINT_REQUIRED".into())}
 let batch=nonce()?;let mut succeeded=Vec::new();let mut failed=Vec::new();let mut undo=Vec::new();
 for i in items{let mut created=false;let mut target=i.prior.clone();let mut added_entry:Option<V>=None;let mut entry_created=false;
 if action=="accept"{
 let (kind,delivery,p)=match shape(&i){Ok(v)=>v,Err(reason)=>{failed.push(json!({"id":i.id,"reason":reason}));continue}};
 if observe(&p).as_ref()!=Some(&i.prop["identity"]){failed.push(json!({"id":i.id,"reason":"disk_identity_changed_or_unavailable"}));continue}
 if matches!(i.pinned_exe_mode,"new"|"repair"|"already")&&observe_regular(&p).as_ref()!=Some(&i.prop["identity"]){failed.push(json!({"id":i.id,"reason":"pinned_executable_regular_identity_changed"}));continue}
 // Physically corroborated installed entry receipts may not be silently replaced.
 let mut verified_entries=std::collections::BTreeMap::<String,String>::new();
 if kind=="app"&&delivery=="installed"{
   let mut changed=false;
   for e in i.prop["entries"].as_array().into_iter().flatten(){
     if e["identity"].is_null(){continue}
     let Some(rel)=e["path"].as_str().filter(|s|relative(s))else{changed=true;break};
     let ep=Path::new(&i.root).join(rel);
     let Some(fid)=e["identity"]["file_id"].as_str().filter(|s|tok(s))else{changed=true;break};
     let basis=e["source_basis"].as_str().unwrap_or("");
     let role=e["role"].as_str().unwrap_or("");
     let valid_role=matches!(role,"primary"|"cli")&&matches!(basis,"app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut"|"registry_pe_unique_under_complete_scope")||role=="maintenance"&&basis=="registry_pe_same_install_maintenance";
     if !ep.starts_with(&p)||e["identity"]["volume_id"]!=i.volume||!valid_role||observe(&ep).as_ref()!=Some(&e["identity"]){changed=true;break}
     verified_entries.insert(rel.into(),fid.into());
   }
   if changed{failed.push(json!({"id":i.id,"reason":"installed_entry_identity_changed"}));continue}
 }
 if i.prop["source_declaration_state_v111"]=="local_statement"&&i.prop["source_claim_v111"]["policy"]=="local_source_declaration_v111_r2"{
   let claim=&i.prop["source_claim_v111"];let mut changed=false;
   for m in claim["members"].as_array().into_iter().flatten().filter(|m|m["role"]=="entry"){
     let Some(rel)=m["path"].as_str().filter(|p|relative(p)&&*p!=".")else{changed=true;break};
     let ep=Path::new(&i.root).join(rel);let identity=&m["stamp"]["identity"];
     let Some(fid)=identity["file_id"].as_str().filter(|s|tok(s))else{changed=true;break};
     if identity["volume_id"]!=i.volume||ep.parent()!=Some(p.as_path())||!i.prop["entries"].as_array().is_some_and(|a|a.iter().any(|e|e["path"]==rel&&e["role"]=="primary"))||observe_regular(&ep).as_ref()!=Some(identity){changed=true;break}
     verified_entries.insert(rel.into(),fid.into());
   }
   if changed{failed.push(json!({"id":i.id,"reason":"source_declared_entry_identity_changed"}));continue}
 }
 if i.prop["rule_pack_proposal"]==true{
   let mut changed=false;
   for e in i.prop["entries"].as_array().into_iter().flatten(){
    let Some(rel)=e["path"].as_str().filter(|s|relative(s))else{changed=true;break};
    let ep=Path::new(&i.root).join(rel);
    let Some(id)=e["identity"]["file_id"].as_str().filter(|s|tok(s))else{changed=true;break};
    if e["created_by"]!="rule_pack"||e["identity"]["volume_id"]!=i.volume||!ep.starts_with(&p)||observe_regular(&ep).as_ref()!=Some(&e["identity"]){changed=true;break}
    verified_entries.insert(rel.into(),id.into());
   }
   if changed{failed.push(json!({"id":i.id,"reason":"rule_pack_entry_identity_changed"}));continue}
 }
 let pathname=p.to_str().ok_or_else(invalid)?.replace('\\',"/");let fid=i.prop["identity"]["file_id"].as_str().ok_or_else(invalid)?;
 let mut stmt=t.prepare("SELECT asset_id,canonical_path,volume_id,root_dir_file_id,id FROM deployments WHERE canonical_path=? OR (volume_id=? AND root_dir_file_id=?) ORDER BY id LIMIT 2").map_err(db)?;
 let matches=stmt.query_map(params![pathname,i.volume,fid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?))).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;drop(stmt);
 match matches.as_slice(){[(existing,Some(cp),Some(vol),Some(file),did)] if cp==&pathname&&vol==&i.volume&&file==fid&&i.prior.as_ref().is_none_or(|id|id==existing)=>{let existing_kind:String=t.query_row("SELECT kind FROM assets WHERE id=?",[existing],|r|r.get(0)).map_err(db)?;if existing_kind!=kind{failed.push(json!({"id":i.id,"reason":"existing_asset_classification_conflict"}));continue}if i.pinned_exe_mode=="repair"{
  let eid=insert_locked_self(&t,did,&p,fid)?;entry_created=true;
  added_entry=Some(json!({"id":eid,"deployment_id":did,"target_file_id":fid,"program_path":pathname,"working_dir":p.parent().and_then(Path::to_str).ok_or_else(invalid)?.replace('\\',"/"),"name":p.file_name().and_then(|n|n.to_str()).ok_or_else(invalid)?}));
 }target=Some(existing.clone())},
 [] if i.prior.is_none()=>{let aid=nonce()?;let did=nonce()?;let Some(name)=p.file_name().and_then(|n|n.to_str()).filter(|n|!n.is_empty()&&n.len()<=1024)else{failed.push(json!({"id":i.id,"reason":"name_needs_review"}));continue};
 t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,?,datetime('now'),datetime('now'))",params![aid,format!("item-{aid}"),name,kind]).map_err(db)?;
 let origin=if i.pinned_exe_mode=="new"{json!({"source":"explicit_pinned_single_executable_v74","pin_override_id":i.prop["manual_decision"]["override_id"],"source_session_id":sid,"physical_identity":i.prop["identity"],"explicit_user_confirmation":true,"runtime_verified":false})}else if i.prop["source_declaration_state_v111"]=="local_statement"&&i.prop["source_claim_v111"]["policy"]=="local_source_declaration_v111_r2"{json!({"source":"local_affirmative_readme_v111","fact":i.prop["source_claim_v111"]["fact"],"receipt_sha256":format!("{:x}",Sha256::digest(i.prop["source_claim_v111"].to_string().as_bytes())),"source_session_id":sid,"explicit_user_confirmation":true,"publisher_authenticated":false,"execution_verified":false})}else{json!({})};
 t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,last_seen_scan_id,source_origin_json,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,datetime('now'),datetime('now'))",params![did,aid,name,pathname,pathname,i.volume,fid,delivery,sid,origin.to_string()]).map_err(db)?;
 // Never promote a discovered entry to a tested/normal launch route. All remain locked for review.
 for e in i.prop["entries"].as_array().into_iter().flatten(){let Some(rel)=e["path"].as_str().filter(|s|relative(s))else{continue};let Some(role)=e["role"].as_str().filter(|s|matches!(*s,"primary"|"secondary"|"api"|"cli"|"train"|"maintenance"|"uninstall"|"installer"|"doc"))else{continue};
 let ep=Path::new(&i.root).join(rel);if !ep.starts_with(&p){continue}let ext=ep.extension().and_then(|e|e.to_str()).unwrap_or("").to_ascii_lowercase();let ek=match ext.as_str(){"exe"|"com"=>"executable","bat"|"cmd"|"ps1"|"py"|"sh"=>"script",_=>continue};
 let label=ep.file_name().and_then(|v|v.to_str()).unwrap_or("Entry");t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,is_preferred,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,1,0,?,?,datetime('now'),datetime('now'))",params![nonce()?,did,label,role,ek,ep.to_str().ok_or_else(invalid)?,verified_entries.get(rel),if e["created_by"]=="rule_pack"{"rule_pack"}else{"scan"}]).map_err(db)?;}
 if i.pinned_exe_mode=="new"{insert_locked_self(&t,&did,&p,fid)?;entry_created=true;}
 created=true;target=Some(aid)},
 _=>{failed.push(json!({"id":i.id,"reason":"occupied_path_or_identity_needs_review"}));continue}}}
 t.execute("UPDATE discovery_candidates SET review_state=?,target_asset_id=? WHERE id=?",params![if action=="accept"{"accepted"}else{"rejected"},target,i.id]).map_err(db)?;
 succeeded.push(json!({"id":i.id,"asset_id":target,"created_asset":created,"created_locked_pinned_entry":entry_created,"repaired_existing_entry":added_entry.is_some()}));undo.push(json!({"candidate":i.id,"state":i.state,"prior":i.prior,"created":if created{target}else{None},"added_locked_entry":added_entry}));
 }
 if succeeded.is_empty(){return Ok(json!({"batch_id":null,"succeeded":[],"failed":failed,"restore_point_id":restore,"global_revision":expected}))}
 bump(&t,expected)?;t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,expected,expected+1,json!({"version":if undo.iter().any(|v|!v["added_locked_entry"].is_null()){74}else{1},"changes":undo}).to_string()]).map_err(db)?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.apply',?,1,'completed',?,datetime('now'),datetime('now'))",params![batch,restore,json!({"count":succeeded.len(),"failed":failed.len(),"action":action,"new_locked_pinned_entries":succeeded.iter().filter(|r|r["created_locked_pinned_entry"]==true&&r["repaired_existing_entry"]!=true).count(),"repaired_existing_pinned_entries":succeeded.iter().filter(|r|r["repaired_existing_entry"]==true).count()}).to_string()]).map_err(db)?;
 t.commit().map_err(db)?;Ok(json!({"batch_id":batch,"succeeded":succeeded,"failed":failed,"restore_point_id":restore,"global_revision":expected+1}))
}
pub fn undo(c:&mut Connection,batch:&str,expected:i64)->R<V>{
 if !tok(batch){return Err(invalid())}let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;check(&t,expected)?;
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?.ok_or("ERR_NOT_FOUND")?;
 if after!=expected||undone{return Err("ERR_STALE_REVISION".into())}let data:V=serde_json::from_str(&raw).map_err(|_|"ERR_DB_INCOMPATIBLE")?;
 if data["version"]==55{return Err("ERR_VALIDATION".into())}
 if data["version"]==2{manual_pin::restore_pin(&t,&data)?;bump(&t,expected)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch]).map_err(db)?;t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![nonce()?,json!({"batch_id":batch,"restored_manual_decision":true}).to_string()]).map_err(db)?;t.commit().map_err(db)?;return Ok(json!({"undone_batch":batch,"restored_manual_decision":true,"global_revision":expected+1}))}
 if !matches!(data["version"].as_u64(),Some(1|74)){return Err("ERR_DB_INCOMPATIBLE".into())}
 let rows=data["changes"].as_array().ok_or("ERR_DB_INCOMPATIBLE")?;
 for o in rows.iter().rev(){let cid=o["candidate"].as_str().ok_or("ERR_DB_INCOMPATIBLE")?;let state=o["state"].as_str().ok_or("ERR_DB_INCOMPATIBLE")?;if !matches!(state,"unreviewed"|"deferred"){return Err("ERR_DB_INCOMPATIBLE".into())}
 if t.execute("UPDATE discovery_candidates SET review_state=?,target_asset_id=? WHERE id=? AND review_state IN ('accepted','rejected')",params![state,o["prior"].as_str(),cid]).map_err(db)?!=1{return Err("ERR_STALE_REVISION".into())}
 if let Some(id)=o["created"].as_str(){if t.execute("DELETE FROM assets WHERE id=? AND revision=1",[id]).map_err(db)?!=1{return Err("ERR_STALE_REVISION".into())}}
 if !o["added_locked_entry"].is_null(){
   if data["version"]!=74||!o["created"].is_null(){return Err("ERR_DB_INCOMPATIBLE".into())}
   let e=&o["added_locked_entry"];let id=e["id"].as_str().filter(|s|tok(s)).ok_or_else(invalid)?;let did=e["deployment_id"].as_str().filter(|s|tok(s)).ok_or_else(invalid)?;
   if t.execute("DELETE FROM entrypoints WHERE id=? AND deployment_id=? AND program_path=? AND working_dir=? AND name=? AND target_file_id=? AND role='primary' AND kind='executable' AND requires_review=1 AND is_preferred=0 AND created_by='user' AND args_json='[]' AND env_vars_json='{}' AND env_secret_keys_json='[]' AND env_id IS NULL AND pre_launch_hook IS NULL AND post_launch_hook IS NULL AND expected_port IS NULL AND readiness_probe_json='{}' AND exit_policy='detach_on_exit'",params![id,did,e["program_path"].as_str(),e["working_dir"].as_str(),e["name"].as_str(),e["target_file_id"].as_str()]).map_err(db)?!=1{return Err("ERR_STALE_REVISION".into())}
 }
 }
 bump(&t,expected)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch]).map_err(db)?;t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![nonce()?,json!({"batch_id":batch,"count":rows.len()}).to_string()]).map_err(db)?;
 t.commit().map_err(db)?;Ok(json!({"undone_batch":batch,"restored_candidates":rows.len(),"global_revision":expected+1}))
}

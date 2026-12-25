//! A narrow, retrospective suggestion, not an executable recognition rule.
//! One recent uninterrupted run of matching, live, explicitly confirmed V76
//! decisions in one exact selected scope. No inference from name similarity.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX_BATCHES:usize=512;
const MAX_JOURNAL:usize=1024;
const MAX_BYTES:usize=16*1024*1024;
const MAX_SAMPLES:usize=8;
fn exact(v:&Value,keys:&[&str])->bool{v.as_object().is_some_and(|m|m.len()==keys.len()&&keys.iter().all(|k|m.contains_key(*k)))}
fn token(v:&Value)->bool{v.as_str().is_some_and(|s|!s.is_empty()&&s.len()<=128&&!s.chars().any(char::is_control))}
fn id(v:&Value)->bool{exact(v,&["volume_id","file_id"])&&token(&v["volume_id"])&&token(&v["file_id"])}
fn generated(raw:&str)->R<Value>{
 let v:Value=serde_json::from_str(raw).map_err(|_|stale())?;
 // V76 history is produced exclusively by serde_json Value::to_string().
 // Do not bless noncanonical or duplicate-key altered historical payloads.
 if !v.is_object()||v.to_string()!=raw{return Err(stale())}Ok(v)
}
fn path_relative(path:&str,base:&str)->Option<String>{
 let p=Path::new(path).strip_prefix(Path::new(base)).ok()?;
 if p.as_os_str().is_empty(){return Some(".".into())}
 let s=p.to_str()?.replace('\\',"/");
 pandian_native_catalog_bridge::relation_evidence::relation_path(&s).then_some(s)
}
pub(super)fn history_shape(v:&Value)->R<Value>{
 let r=&v["relation"];let e=generated(strv(r,"raw")?)?;
 if !exact(v,&["operation","action","relation","created"])||v["operation"]!="component_relation_v76"||
  !matches!(v["action"].as_str(),Some("mark_bundled"|"unassign_parent"))||
  !exact(r,&["id","parent_asset_id","child_asset_id","raw","created_at"])||
  ![&r["id"],&r["parent_asset_id"],&r["child_asset_id"],&r["created_at"]].into_iter().all(token)||
  !exact(&e,&["format","parent","child_asset_id","child_deployment_id","scope","basis","runtime_verified"])||
  e["format"]!="explicit_component_v76"||e["basis"]!="explicit_user_selection"||e["runtime_verified"]!=false||
  e["child_asset_id"]!=r["child_asset_id"]||e["parent"]["asset_id"]!=r["parent_asset_id"]||
  !token(&e["child_deployment_id"])||
  !exact(&e["parent"],&["asset_id","asset_revision","name","deployment_id","path","identity"])||
  !token(&e["parent"]["deployment_id"])||!id(&e["parent"]["identity"])||
  !e["parent"]["asset_revision"].as_i64().is_some_and(|r|r>=1)||
  !exact(&e["scope"],&["scan_id","root_id","root","root_identity","file_path","relative_path","identity","stamp"])||
  !token(&e["scope"]["scan_id"])||!token(&e["scope"]["root_id"])||
  !id(&e["scope"]["identity"])||!id(&e["scope"]["root_identity"])||
  !exact(&e["scope"]["stamp"],&["identity","link_count","stamp","sha256"])||
  e["scope"]["stamp"]["identity"]!=e["scope"]["identity"]||e["scope"]["stamp"]["link_count"]!=1||
  e["parent"]["identity"]==e["scope"]["identity"]||
  ![&e["scope"]["root"],&e["scope"]["file_path"],&e["parent"]["path"]].into_iter().all(|x|x.as_str().is_some_and(clean)){return Err(stale())}
 if !v["created"].is_null(){
  let x=&v["created"];
  if v["action"]!="mark_bundled"||!exact(x,&["asset","deployment","entry","source"])||x["asset"]!=e["child_asset_id"]||x["deployment"]!=e["child_deployment_id"]||!token(&x["entry"])||x["source"]["source"]!="explicit_component_v76"||x["source"]["file_identity"]!=e["scope"]["identity"]||x["source"]["source_session_id"]!=e["scope"]["scan_id"]||x["source"]["path"]!=e["scope"]["file_path"]||x["source"]["runtime_verified"]!=false{return Err(stale())}
 }
 Ok(e)
}
fn response(p:&Value,r:i64,state:&str,reason:&str,n:usize,suggestion:Value)->Value{
 json!({"session_id":p["session_id"],"root_id":p["root_id"],"revision":r,"state":state,"reason":reason,
 "verified_distinct_corrections":n,"suggestion":suggestion,"history_window_max_batches":MAX_BATCHES,"history_window_max_journal_events":MAX_JOURNAL,
 "max_samples":MAX_SAMPLES,"pure_read":true,"writes_rules":false,"auto_enable_rule":false,"ownership_inferred":false,
 "rule_execution_supported":false,"proof":"explicit_v76_history_and_current_scoped_physical_observations_not_runtime_verification"})
}
// Exact, bounded registration proof. Historical all-purpose asset metadata
// isn't a current filesystem observation; require the parent independently
// recognized as a project in the *currently selected* candidate projection.
pub(super)fn project_entry_shape(observed:&Value,parent_relative:&str)->R<Value>{
 let mut entry_shape=BTreeSet::new();
 let entries=observed["entries"].as_array().filter(|v|!v.is_empty()&&v.len()<=4).ok_or_else(stale)?;
 for entry in entries{
  let role=entry["role"].as_str().filter(|v|matches!(*v,"primary"|"secondary")).ok_or_else(stale)?;
  let path=strv(entry,"path")?;
  let inside=if parent_relative=="."{path}else{path.strip_prefix(&format!("{parent_relative}/")).ok_or_else(stale)?};
  if inside=="."||!pandian_native_catalog_bridge::relation_evidence::relation_path(inside){return Err(stale())}
  if !entry_shape.insert((role,inside)){return Err(stale())}
 }
 if !entry_shape.iter().any(|(role,_)|*role=="primary"){return Err(stale())}
 Ok(json!(entry_shape))
}
fn current_sample(data:&Path,c:&Connection,p:&Value,root:&str,e:&Value,v:&Value)->R<Value>{
 let s=&e["scope"];let parent=&e["parent"];let pa=strv(parent,"asset_id")?;let pd=strv(parent,"deployment_id")?;let ca=strv(e,"child_asset_id")?;let cd=strv(e,"child_deployment_id")?;
 let parent_path=strv(parent,"path")?;let file=strv(s,"file_path")?;
 let relative=path_relative(file,root).filter(|s|s!=".").ok_or_else(stale)?;
 let parent_relative=path_relative(parent_path,root).ok_or_else(stale)?;
 let pattern=path_relative(file,parent_path).filter(|s|s!=".").ok_or_else(stale)?;
 if s["root"]!=root||s["relative_path"]!=relative||s["root_id"]!=p["root_id"]||s["identity"]["volume_id"]!=s["root_identity"]["volume_id"]||
 parent["identity"]["volume_id"]!=s["root_identity"]["volume_id"]||pa==ca||pd==cd{return Err(stale())}
 let row=relation(c,strv(&v["relation"],"id")?)?;if row!=v["relation"]{return Err(stale())}
 let d=c.query_row("SELECT p.kind,p.archive_status,d.is_archived,d.canonical_path,d.root_path,d.volume_id,d.root_dir_file_id,d.delivery_form,d.health_status FROM assets p JOIN deployments d ON d.asset_id=p.id WHERE p.id=? AND d.id=?",params![pa,pd],|r|Ok(json!({"kind":r.get::<_,String>(0)?,"archive":r.get::<_,String>(1)?,"dep_archive":r.get::<_,bool>(2)?,"path":r.get::<_,Option<String>>(3)?,"root":r.get::<_,Option<String>>(4)?,"identity":{"volume_id":r.get::<_,Option<String>>(5)?,"file_id":r.get::<_,Option<String>>(6)?},"delivery":r.get::<_,String>(7)?,"health":r.get::<_,String>(8)?}))).optional()?.ok_or_else(stale)?;
 if d["kind"]!="project"||d["archive"]!="active"||d["dep_archive"]!=false||d["path"]!=parent_path||d["root"]!=parent_path||d["identity"]!=parent["identity"]||!matches!(d["delivery"].as_str(),Some("dev_repo"|"self_deployed"|"portable"|"unknown"))||matches!(d["health"].as_str(),Some("offline"|"partial_missing"|"not_deployed"|"entry_broken"|"suspected_remnant")){return Err(stale())}
 let child=c.query_row("SELECT a.kind,a.archive_status,d.is_archived,d.canonical_path,d.root_path,d.volume_id,d.root_dir_file_id,d.delivery_form,CASE WHEN length(CAST(d.source_origin_json AS BLOB))<=262144 THEN d.source_origin_json END,d.health_status FROM assets a JOIN deployments d ON d.asset_id=a.id WHERE a.id=? AND d.id=?",params![ca,cd],|r|Ok(json!({"kind":r.get::<_,String>(0)?,"archive":r.get::<_,String>(1)?,"archived":r.get::<_,bool>(2)?,"path":r.get::<_,Option<String>>(3)?,"root":r.get::<_,Option<String>>(4)?,"identity":{"volume_id":r.get::<_,Option<String>>(5)?,"file_id":r.get::<_,Option<String>>(6)?},"delivery":r.get::<_,String>(7)?,"source":r.get::<_,Option<String>>(8)?,"health":r.get::<_,String>(9)?}))).optional()?.ok_or_else(stale)?;
 let src=generated(strv(&child,"source")?)?;
 if child["kind"]!="cli_tool"||child["archive"]!="active"||child["archived"]!=false||child["path"]!=file||child["root"]!=file||child["identity"]!=s["identity"]||child["delivery"]!="single_file"||
 matches!(child["health"].as_str(),Some("offline"|"partial_missing"|"not_deployed"|"entry_broken"|"suspected_remnant"))||
 src["source"]!="explicit_component_v76"||src["file_identity"]!=s["identity"]||src["path"]!=file||src["runtime_verified"]!=false{return Err(stale())}
 let safe:bool=c.query_row("SELECT (SELECT count(*) FROM deployments WHERE asset_id=?1)=1 AND (SELECT count(*) FROM deployments WHERE asset_id=?2)=1 AND (SELECT count(*) FROM asset_relations WHERE target_asset_id=?1 AND relation_type IN ('bundled_component','parent_child'))=0 AND (SELECT count(*) FROM asset_relations WHERE target_asset_id=?2 OR source_asset_id=?2)=1 AND (SELECT count(*) FROM entrypoints WHERE deployment_id=?3)=1 AND EXISTS(SELECT 1 FROM entrypoints WHERE deployment_id=?3 AND role='primary' AND kind='executable' AND program_path=?4 AND target_file_id=?5 AND requires_review=1 AND created_by='user')",
 params![pa,ca,cd,file,strv(&s["identity"],"file_id")?],|r|r.get(0))?;if !safe{return Err(stale())}
 // No duplicate or ambiguously nested registered deployment on the exact
 // path chain. Avoid weakening the existing explicit assignment guard.
 let mut q=c.prepare("SELECT id,canonical_path FROM deployments WHERE is_archived=0 AND canonical_path IS NOT NULL LIMIT 4097")?;
 let deps=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if deps.len()>4096||deps.iter().any(|(i,x)|i!=pd&&i!=cd&&inside(file,x)&&inside(x,parent_path)){return Err(stale())}
 // Confirm parent's latest candidate with exact root and identity. This
 // query does not read any unobserved directories or candidate file content.
 let mut q=c.prepare("SELECT CASE WHEN length(CAST(proposed_asset_json AS BLOB))<=262144 THEN proposed_asset_json END FROM discovery_candidates WHERE scan_id=?1 AND json_extract(proposed_asset_json,'$.path')=?2 LIMIT 2")?;
 let rows=q.query_map(params![strv(p,"session_id")?,parent_relative],|r|r.get::<_,Option<String>>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [Some(raw)]=rows.as_slice()else{return Err(stale())};let observed:Value=serde_json::from_str(raw).map_err(|_|stale())?;
 if observed["scope_projection"]!="recognition_v1"||observed["root_id"]!=p["root_id"]||observed["identity"]!=parent["identity"]||observed["kind"]!="project"||observed["delivery_form"]!=d["delivery"]||observed["primary_purpose"]!="development"||!observed["owner"].is_null()||observed["rule_conflict"]==true{return Err(stale())}
 // Compare known project structure, not an unverified delivery label or
 // merely the child filename. A project with unknown delivery can still
 // have an explicitly confirmed component; unknown ownership cannot.
 let entry_shape=project_entry_shape(&observed,&parent_relative)?;
 // scope() verifies actual current root and exact manual observation before
 // reopening that one historical child; rejects changed identity, links,
 // out-of-scope, active scan and user lock. Compare the complete saved stamp.
 let now=scope(data,c,&json!({"scan_id":p["session_id"],"relative_path":relative}))?;
 if now["root_id"]!=p["root_id"]||now["root_identity"]!=s["root_identity"]||now["identity"]!=s["identity"]||now["stamp"]!=s["stamp"]||now["file_path"]!=file||
 pandian_scanner::observe_item_identity(Path::new(parent_path)).as_ref()!=Some(&parent["identity"]){return Err(stale())}
 no_lock(c,file,&s["identity"],Some(ca))?;
 let show=p["include_local_labels"]==true;
 Ok(json!({"pattern":{"parent_kind":"project","parent_delivery":d["delivery"],"parent_entry_structure":entry_shape,"child_kind":"cli_tool","child_delivery":"single_file","role":"primary","relative_component_path":pattern},
 "parent_identity":parent["identity"],"child_identity":s["identity"],
 "sample":{"parent_path":if show{json!(parent_relative)}else{Value::Null},"child_path":if show{json!(relative)}else{Value::Null},"parent_ref":digest(&json!([p["session_id"],p["root_id"],parent["identity"]])),"child_ref":digest(&json!([p["session_id"],p["root_id"],s["identity"]])),"receipt_ref":digest(&json!([p["session_id"],p["root_id"],v["relation"]])),"content_sha256_rechecked":now["stamp"]["sha256"].is_string(),"runtime_verified":false}}))
}
pub(super) fn inner(data:&Path,c:&Connection,p:&Value,r:i64)->R<Value>{
 let blank=|state,reason,n|response(p,r,state,reason,n,Value::Null);
 // Keep same exact single-root, latest complete scope as V76/V99. No
 // historical multi-root or synthetic/missing scope is silently accepted.
 let rid=strv(p,"root_id")?;let sid=strv(p,"session_id")?;
 if no_scan(c).is_err(){return Ok(blank("needs_rescan","scan_in_progress",0))}
 let root=c.query_row("SELECT path,volume_id FROM scan_roots WHERE id=? AND is_enabled=1 AND last_baseline_scan_id=? AND exclude_patterns_json='[]'",params![rid,sid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?))).optional()?;
 let Some((root,Some(vol)))=root else{return Ok(blank("needs_rescan","not_latest_complete_scope",0))};
 if !clean(&root)||vol.is_empty(){return Ok(blank("needs_rescan","not_local_scope",0))}
 let yes:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM scan_sessions WHERE id=?1 AND status='completed' AND json_extract(summary_json,'$.baseline_advanced')=1 AND json_extract(summary_json,'$.source_coverage.filesystem_coverage_complete')=1 AND COALESCE(json_extract(summary_json,'$.source_coverage.recognition_gate.blocks_staging'),1)=0) AND (SELECT count(DISTINCT root_id) FROM scan_coverage WHERE scan_id=?1)=1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2) AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND (root_id IS NULL OR root_id!=?2 OR status!='completed')) AND (SELECT id FROM scan_sessions WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=scan_sessions.id AND root_id=?2) ORDER BY rowid DESC LIMIT 1)=?1",params![sid,rid],|r|r.get(0))?;
 if !yes{return Ok(blank("needs_rescan","incomplete_or_unknown_scope",0))}
 // Bound both recent-history inputs, and never pretend to inspect all history.
 let mut q=c.prepare("SELECT id,before_global_revision,after_global_revision,is_undone,CASE WHEN length(CAST(undo_payload_json AS BLOB))<=262144 THEN undo_payload_json END FROM review_batches ORDER BY after_global_revision DESC,id LIMIT 512")?;
 let mut history=vec![];let mut bytes=0usize;
 for row in q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,Option<String>>(4)?)))?{
  let row=row?;bytes=bytes.saturating_add(row.4.as_ref().map_or(0,String::len));
  if bytes>MAX_BYTES{return Ok(blank("budget_limited","review_history_over_budget",0))}
  history.push(row);
 }
 let (count,bytes):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(payload_json AS BLOB))),0) FROM user_overrides",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if count>4096||bytes>8*1024*1024{return Ok(blank("budget_limited","overrides_over_budget",0))}
 let (count,bytes):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(proposed_asset_json AS BLOB))),0) FROM discovery_candidates WHERE scan_id=?",[sid],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if count>5000||bytes>48*1024*1024{return Ok(blank("budget_limited","candidate_history_over_budget",0))}
 let mut q=c.prepare("SELECT status,restore_point_id,CASE WHEN length(CAST(detail_json AS BLOB))<=16384 THEN detail_json END FROM operation_journal WHERE operation_type='assets.adjust_relation' ORDER BY rowid DESC LIMIT 1024")?;
 let journal=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut audit=BTreeMap::<String,Vec<Value>>::new();
 for (status,restore,raw) in journal{
  let Some(raw)=raw else{return Ok(blank("budget_limited","journal_receipt_over_budget",0))};
  let j:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
  if let Some(b)=j["batch_id"].as_str(){audit.entry(b.into()).or_default().push(json!({"status":status,"restore":restore,"value":j,"canonical":j.to_string()==raw}));}
 }
 let mut samples=vec![];let mut parents=BTreeSet::new();let mut children=BTreeSet::new();let mut pattern=Value::Null;
 let mut prior_rev=r.saturating_add(1);let mut stop="history_window_exhausted";
 for (bid,before,after,undone,raw) in history{
  if after>=prior_rev||before.checked_add(1)!=Some(after)||after>r||!matches!(undone,0|1){return Ok(blank("needs_rescan","history_integrity_unavailable",0))}
  prior_rev=after;
  let Some(raw)=raw else{return Ok(blank("budget_limited","history_receipt_over_budget",0))};
  let mut v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
  if v["operation"]!="component_relation_v76"{continue}
  v=generated(&raw)?;let e=history_shape(&v)?;
  if e["scope"]["root_id"]!=p["root_id"]{continue}
  // An undo/unassign or changed mode interrupts the selected scope's recent
  // matching run. Never reach back through a reversal to inflate support.
  if undone!=0||v["action"]!="mark_bundled"{stop="reversal_or_undone";break}
  let entries=audit.get(&bid).ok_or_else(stale)?;let [j]=entries.as_slice()else{return Err(stale())};
  if j["canonical"]!=true||j["status"]!="completed"||!token(&j["restore"])||
   !exact(&j["value"],&["batch_id","relation_id","disk_mutation"])||j["value"]["batch_id"]!=bid||j["value"]["relation_id"]!=v["relation"]["id"]||j["value"]["disk_mutation"]!=false{return Err(stale())}
  let snapshot:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=?1 AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?2)",params![strv(j,"restore")?,before],|r|r.get(0))?;
  if !snapshot{return Err(stale())}
  let sample=current_sample(data,c,p,&root,&e,&v)?;
  if !pattern.is_null()&&sample["pattern"]!=pattern{stop="different_structure";break}
  let par=sample["parent_identity"].to_string();let chi=sample["child_identity"].to_string();
  if !parents.insert(par)||!children.insert(chi){stop="repeated_physical_object";break}
  pattern=sample["pattern"].clone();samples.push(sample["sample"].clone());
  if samples.len()>=MAX_SAMPLES{stop="sample_limit";break}
 }
 if samples.len()<2{return Ok(blank("insufficient",stop,samples.len()))}
 let show=p["include_local_labels"]==true;
 let pattern_ref=digest(&json!([sid,rid,pattern]));
 if !show{pattern["relative_component_path"]=Value::Null;pattern["parent_entry_structure"]=Value::Null}
 let n=samples.len();
 Ok(response(p,r,"suggestion_available",stop,n,json!({"suggestion_id":digest(&json!(["v100",rid,sid,r,pattern_ref,samples.iter().map(|s|&s["receipt_ref"]).collect::<Vec<_>>()])),"pattern":pattern,"structure_ref":pattern_ref,"samples":samples,
 "scope_limit":"selected_latest_complete_root_only","proposal":"consider_local_component_rule_after_separate_review","risk":"a_matching_relative_path_and_project_shape_do_not_prove_ownership_of_other_objects","not_a_rule":true,"runtime_verified":false})))
}
pub(crate) fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","expected_revision","include_local_labels"])?;
 if !token(&p["root_id"])||!token(&p["session_id"])||!p["expected_revision"].as_i64().is_some_and(|v|v>=1)||p.get("include_local_labels").is_some_and(|v|!v.is_boolean()){return Err(invalid())}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let r=rev(&t)?;
 if p["expected_revision"]!=r{return Err(stale())}
 let result=match inner(data,&t,p,r){Ok(v)=>v,Err(_)=>response(p,r,"needs_rescan","history_or_current_physical_evidence_unavailable",0,Value::Null)};
 drop(t);drop(c);
 let now=connection(data,false)?;if rev(&now)?!=r{return Err(stale())}
 if no_scan(&now).is_err(){return Ok(response(p,r,"needs_rescan","scan_in_progress",0,Value::Null))}
 Ok(result)
}

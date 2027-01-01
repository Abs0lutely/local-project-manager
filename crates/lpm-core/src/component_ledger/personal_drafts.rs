//! V101, non-executable local association draft. A different format from
//! imported recognition rules. T3 activation/automatic relationship writes
//! are intentionally *not* supported.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const FORMAT:&str="personal_component_draft_v101";
const MAX_MATCHES:usize=64;
const MAX_ROWS:usize=4096;
const MAX_BYTES:i64=8*1024*1024;
pub(super)fn bad()->CoreError{err("ERR_VALIDATION","仅支持当前有效学习建议的本地禁用草案，不支持任意规则或执行")}
pub(super)fn unavailable()->CoreError{err("ERR_STALE_REVISION","范围、证据或草案已经变化，请重新扫描与预览")}
pub(super)fn tok(s:&str)->bool{!s.is_empty()&&s.len()<=128&&!s.chars().any(char::is_control)}
pub(super)fn hex(s:&str)->bool{s.len()==64&&s.bytes().all(|x|x.is_ascii_digit()||(b'a'..=b'f').contains(&x))}
pub(super)fn exact(v:&Value,k:&[&str])->bool{v.as_object().is_some_and(|m|m.len()==k.len()&&k.iter().all(|s|m.contains_key(*s)))}
pub(super)fn id(v:&Value)->bool{exact(v,&["volume_id","file_id"])&&v["volume_id"].as_str().is_some_and(tok)&&v["file_id"].as_str().is_some_and(tok)}
pub(super)fn rel(s:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(s)}
pub(super)fn relative(root:&str,p:&str)->Option<String>{
 let p=Path::new(p).strip_prefix(Path::new(root)).ok()?;if p.as_os_str().is_empty(){return Some(".".into())}
 let p=p.to_str()?.replace('\\',"/");rel(&p).then_some(p)
}
pub(super)fn parsed(raw:&str)->R<Value>{let v:Value=serde_json::from_str(raw).map_err(|_|unavailable())?;if !v.is_object()||v.to_string()!=raw{return Err(unavailable())}Ok(v)}
pub(super)fn rev_request(p:&Value,c:&Connection)->R<i64>{
 let r=rev(c)?;if p["expected_revision"]!=r{return Err(unavailable())}no_scan(c)?;Ok(r)
}
fn selection(p:&Value)->R<()>{
 if !p["root_id"].as_str().is_some_and(tok)||!p["session_id"].as_str().is_some_and(tok)||!p["suggestion_id"].as_str().is_some_and(hex){return Err(bad())}Ok(())
}
pub(super)fn root(c:&Connection,rid:&str,sid:&str)->R<(String,Value)>{
 let (path,vol,raw):(String,Option<String>,Option<String>)=c.query_row("SELECT r.path,r.volume_id,CASE WHEN length(CAST(json_extract(s.summary_json,'$.environment_evidence_v65.root_identity') AS BLOB))<=1024 THEN json_extract(s.summary_json,'$.environment_evidence_v65.root_identity') END FROM scan_roots r JOIN scan_sessions s ON s.id=r.last_baseline_scan_id WHERE r.id=?1 AND s.id=?2 AND r.is_enabled=1 AND s.status='completed' AND r.exclude_patterns_json='[]'",params![rid,sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(unavailable)?;
 let v:Value=serde_json::from_str(&raw.ok_or_else(unavailable)?).map_err(|_|unavailable())?;
 if !clean(&path)||!id(&v)||v["volume_id"].as_str()!=vol.as_deref()||pandian_scanner::observe_item_identity(Path::new(&path)).as_ref()!=Some(&v){return Err(unavailable())}Ok((path,v))
}
pub(super)fn suggestion(data:&Path,c:&Connection,rid:&str,sid:&str,r:i64)->R<Value>{
 let p=json!({"root_id":rid,"session_id":sid,"expected_revision":r,"include_local_labels":true});
 let s=learning::inner(data,c,&p,r)?;
 if s["state"]!="suggestion_available"||!s["verified_distinct_corrections"].as_u64().is_some_and(|n|(2..=8).contains(&n)){return Err(unavailable())}
 Ok(s["suggestion"].clone())
}
pub(super)fn manifest(rid:&str,sid:&str,rid_phys:&Value,s:&Value)->R<Value>{
 let pat=&s["pattern"];let pattern=strv(pat,"relative_component_path")?;
 if !rel(pattern)||pattern=="."||!pattern.to_ascii_lowercase().ends_with(".exe")||pat["parent_kind"]!="project"||pat["child_kind"]!="cli_tool"||pat["child_delivery"]!="single_file"||pat["role"]!="primary"||!id(rid_phys){return Err(bad())}
 let entries=pat["parent_entry_structure"].as_array().filter(|a|!a.is_empty()&&a.len()<=4).ok_or_else(bad)?;
 let samples=s["samples"].as_array().filter(|a|(2..=8).contains(&a.len())).ok_or_else(bad)?;
 let delivery=pat["parent_delivery"].as_str().filter(|s|matches!(*s,"dev_repo"|"self_deployed"|"portable"|"unknown")).ok_or_else(bad)?;
 let mut refs=Vec::new();let mut parents=BTreeSet::new();let mut children=BTreeSet::new();
 for v in samples{
  for k in ["receipt_ref","parent_ref","child_ref"]{if !v[k].as_str().is_some_and(hex){return Err(bad())}}
  if !parents.insert(strv(v,"parent_ref")?)||!children.insert(strv(v,"child_ref")?){return Err(bad())}
  refs.push(json!({"receipt_ref":v["receipt_ref"],"parent_ref":v["parent_ref"],"child_ref":v["child_ref"]}));
 }
 let key=digest(&json!([FORMAT,rid,sid,rid_phys,s["structure_ref"],refs]));
 Ok(json!({"format":FORMAT,"pack_id":format!("personal.draft.{key}"),"version":"1.0.0",
 "source":{"root_id":rid,"session_id":sid,"root_identity":rid_phys,"structure_ref":s["structure_ref"],"sample_refs":refs},
 "condition":{"registered_independent_project":true,"parent_kind":"project","parent_purpose":"development","parent_delivery_condition":if delivery=="unknown"{Value::Null}else{json!(delivery)},"parent_entry_structure":entries,"exact_relative_component_path":pattern,"observed_regular_executable":true},
 "intent":"suggest_component_review_only","activation_supported":false,"automatic_relation_write":false}))
}
// Exact saved type; never pass this manifest to rule compiler. Validity also
// requires the matching journal hash (created by our production confirmation).
pub(super)fn validate_manifest(m:&Value)->R<()>{
 if !exact(m,&["format","pack_id","version","source","condition","intent","activation_supported","automatic_relation_write"])||m["format"]!=FORMAT||m["version"]!="1.0.0"||m["intent"]!="suggest_component_review_only"||m["activation_supported"]!=false||m["automatic_relation_write"]!=false{return Err(unavailable())}
 let source=&m["source"];let cond=&m["condition"];
 if !exact(source,&["root_id","session_id","root_identity","structure_ref","sample_refs"])||
 !source["root_id"].as_str().is_some_and(tok)||!source["session_id"].as_str().is_some_and(tok)||!id(&source["root_identity"])||!source["structure_ref"].as_str().is_some_and(hex)||
 !exact(cond,&["registered_independent_project","parent_kind","parent_purpose","parent_delivery_condition","parent_entry_structure","exact_relative_component_path","observed_regular_executable"])||
 cond["registered_independent_project"]!=true||cond["parent_kind"]!="project"||cond["parent_purpose"]!="development"||cond["observed_regular_executable"]!=true||
 !cond["exact_relative_component_path"].as_str().is_some_and(|s|rel(s)&&s!="."&&s.to_ascii_lowercase().ends_with(".exe"))||
 !(cond["parent_delivery_condition"].is_null()||matches!(cond["parent_delivery_condition"].as_str(),Some("dev_repo"|"self_deployed"|"portable"))){return Err(unavailable())}
 let entries=cond["parent_entry_structure"].as_array().filter(|a|!a.is_empty()&&a.len()<=4).ok_or_else(unavailable)?;
 let mut seen=BTreeSet::new();
 for v in entries{let a=v.as_array().filter(|x|x.len()==2).ok_or_else(unavailable)?;let role=a[0].as_str().filter(|s|matches!(*s,"primary"|"secondary")).ok_or_else(unavailable)?;let path=a[1].as_str().filter(|s|rel(s)&&*s!=".").ok_or_else(unavailable)?;if !seen.insert((role,path)){return Err(unavailable())}}
 if !seen.iter().any(|(r,_)|*r=="primary"){return Err(unavailable())}
 let samples=source["sample_refs"].as_array().filter(|a|(2..=8).contains(&a.len())).ok_or_else(unavailable)?;
 let mut parents=BTreeSet::new();let mut children=BTreeSet::new();let mut refs=BTreeSet::new();
 for v in samples{if !exact(v,&["receipt_ref","parent_ref","child_ref"])||!["receipt_ref","parent_ref","child_ref"].iter().all(|k|v[*k].as_str().is_some_and(hex))||!parents.insert(strv(v,"parent_ref")?)||!children.insert(strv(v,"child_ref")?)||!refs.insert(strv(v,"receipt_ref")?){return Err(unavailable())}}
 let key=digest(&json!([FORMAT,source["root_id"],source["session_id"],source["root_identity"],source["structure_ref"],samples]));
 if m["pack_id"]!=format!("personal.draft.{key}"){return Err(unavailable())}Ok(())
}
pub(super)fn stable_ref(rid:&str,sid:&str,v:&Value)->String{digest(&json!([sid,rid,v]))}
pub(super)fn lock_map(c:&Connection)->R<Vec<(String,String,Value)>>{
 let(n,b):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(payload_json AS BLOB))),0) FROM user_overrides",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if n>MAX_ROWS as i64||b>MAX_BYTES{return Err(unavailable())}
 let mut q=c.prepare("SELECT scope_type,scope_value,override_kind,payload_json FROM user_overrides ORDER BY id")?;
 let mut out=vec![];let mut seen=BTreeSet::new();
 for row in q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?{
  let (scope,key,k,raw)=row?;let v=parsed(&raw)?;if !seen.insert(key.clone()){return Err(unavailable())}
  // Current production PIN format only. Unknown manual override types can
  // constrain relationships; never ignore or falsely label them.
  if scope!="file_id"||k!="force_kind"||!exact(&v,&["format","identity","kind","independent","path","suggestion","scan_id","candidate_id"])||v["format"]!="manual_pin_v52"||!id(&v["identity"])||!v["path"].as_str().is_some_and(clean)||!v["independent"].is_boolean()||!v["suggestion"].is_object()||!v["scan_id"].as_str().is_some_and(tok)||!v["candidate_id"].as_str().is_some_and(tok)||!matches!(v["kind"].as_str(),Some("app"|"project"|"package"|"cli_tool"|"script"|"learning_collection"|"archive"|"component"|"environment"|"resource"|"resource_pack"|"portable"|"unknown"))||key!=format!("{}:{}",strv(&v["identity"],"volume_id")?,strv(&v["identity"],"file_id")?){return Err(unavailable())}
  out.push((key,strv(&v,"path")?.to_owned(),v));
 }Ok(out)
}
pub(super)fn simulation(_data:&Path,c:&Connection,m:&Value,s:&Value,root_path:&str)->R<Value>{
 validate_manifest(m)?;
 let rid=strv(&m["source"],"root_id")?;let sid=strv(&m["source"],"session_id")?;
 // This is a relation-shaped dry review of persisted observations, not a
 // T3-vs-T2 run. With external active overlays we cannot claim a complete
 // baseline comparison, so refuse rather than hide conflicting rule facts.
 let rule=rule_config::snapshot(c)?;
 let (scanned,raw_rule):(String,Option<String>)=c.query_row("SELECT rule_engine_hash,CASE WHEN length(CAST(json_extract(summary_json,'$.rule_snapshot_v85') AS BLOB))<=65536 THEN json_extract(summary_json,'$.rule_snapshot_v85') END FROM scan_sessions WHERE id=?",[sid],|r|Ok((r.get(0)?,r.get(1)?)))?;
 let old=parsed(&raw_rule.ok_or_else(unavailable)?)?;
 // Personal relation-sidecars never feed recognition candidates. Allow
 // independent new drafts under their presence, but keep creation and fresh
 // activation conservative: no T2 overlay in the source or present set.
 let expected=if old["personal_advice_v103"].is_array(){digest(&json!(["personal-advice-v103",old["builtin_hash"],old["personal_advice_v103"]]))}else if old["personal_advice_v102"].is_object(){digest(&json!(["personal-advice-v102",old["builtin_hash"],old["personal_advice_v102"]]))}else{strv(&old,"builtin_hash")?.to_owned()};
 if rule_config::active(&rule.receipt)||old["packs"]!=json!([])||old["builtin_hash"]!=rule.receipt["builtin_hash"]||old["hash"]!=scanned||scanned!=expected{return Err(err("ERR_VALIDATION","启用外部分类规则或原扫描分类证据不同，暂不能安全模拟个人归属草案；请禁用外部分类并重新扫描"))}
 let raw:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END FROM scan_sessions WHERE id=?",[sid],|r|r.get(0))?;
 let obs:Value=serde_json::from_str(&raw.ok_or_else(unavailable)?).map_err(|_|unavailable())?;
 if obs["state"]!="complete"||obs["withheld"]!=0{return Err(err("ERR_VALIDATION","当前本轮文件收据不完整，不能生成可审核草案"))}
 let vol=strv(&m["source"]["root_identity"],"volume_id")?;
 let mut files=BTreeMap::<String,Value>::new();let mut file_counts=BTreeMap::<String,usize>::new();
 for v in obs["items"].as_array().filter(|a|a.len()<=MAX_ROWS).ok_or_else(unavailable)?{
  let path=strv(v,"path")?;if !rel(path)||path=="."||!id(&v["identity"])||v["identity"]["volume_id"]!=vol||!v["decision_evidence_digest"].as_str().is_some_and(hex)||files.insert(path.into(),v.clone()).is_some(){return Err(unavailable())}
  *file_counts.entry(v["identity"].to_string()).or_default()+=1;
 }
 let locks=lock_map(c)?;
 // Reuse exact registered deployment rows and precomputed same-scan
 // recognition candidates, never enumerate extra roots or target files.
 let (n,b):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(proposed_asset_json AS BLOB))),0) FROM discovery_candidates WHERE scan_id=?",[sid],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if n>5000||b>48*1024*1024{return Err(unavailable())}
 let mut q=c.prepare("SELECT CASE WHEN length(CAST(proposed_asset_json AS BLOB))<=262144 THEN proposed_asset_json END FROM discovery_candidates WHERE scan_id=? ORDER BY id")?;
 let mut candidates=BTreeMap::new();
 for row in q.query_map([sid],|r|r.get::<_,Option<String>>(0))?{
  let v:Value=serde_json::from_str(&row?.ok_or_else(unavailable)?).map_err(|_|unavailable())?;
  let path=strv(&v,"path")?;
  if !rel(path)||v["root_id"]!=rid||v["scope_projection"]!="recognition_v1"||candidates.insert(path.to_owned(),v).is_some(){return Err(unavailable())}
 }
 classify_snapshot(c,m,s,root_path,&files,&file_counts,&candidates,&locks)
}
pub(super)fn classify_snapshot(c:&Connection,m:&Value,s:&Value,root_path:&str,files:&BTreeMap<String,Value>,file_counts:&BTreeMap<String,usize>,candidates:&BTreeMap<String,Value>,locks:&[(String,String,Value)])->R<Value>{
 let rid=strv(&m["source"],"root_id")?;let sid=strv(&m["source"],"session_id")?;
 let vol=strv(&m["source"]["root_identity"],"volume_id")?;
 let (n,b):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(COALESCE(d.canonical_path,'') AS BLOB))+length(CAST(COALESCE(d.root_path,'') AS BLOB))),0) FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.is_archived=0 AND a.archive_status='active'",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if n>MAX_ROWS as i64||b>MAX_BYTES{return Err(unavailable())}
 let mut q=c.prepare("SELECT a.id,d.id,a.kind,d.canonical_path,d.root_path,d.volume_id,d.root_dir_file_id,d.delivery_form,d.health_status,(SELECT count(*) FROM deployments WHERE asset_id=a.id),(SELECT count(*) FROM asset_relations WHERE target_asset_id=a.id AND relation_type IN ('parent_child','bundled_component')) FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.is_archived=0 AND a.archive_status='active' ORDER BY d.id")?;
 let deps=q.query_map([],|r|Ok(json!({"asset_id":r.get::<_,String>(0)?,"deployment_id":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"path":r.get::<_,Option<String>>(3)?,"root_path":r.get::<_,Option<String>>(4)?,"identity":{"volume_id":r.get::<_,Option<String>>(5)?,"file_id":r.get::<_,Option<String>>(6)?},"delivery":r.get::<_,String>(7)?,"health":r.get::<_,String>(8)?,"deployments":r.get::<_,i64>(9)?,"parent_relations":r.get::<_,i64>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let cond=&m["condition"];let pattern=strv(cond,"exact_relative_component_path")?;
 let positives=s["samples"].as_array().ok_or_else(unavailable)?;
 let mut counts=BTreeMap::<&str,usize>::new();for k in ["confirmed","proposed_unknown","existing_lock","conflict","withheld","different_structure","no_matching_observation"]{counts.insert(k,0);}
 let mut out=vec![];let mut considered=0usize;
 for d in deps.iter().filter(|d|d["kind"]=="project"){
  let Some(parent)=d["path"].as_str().filter(|p|clean(p))else{continue};
  let Some(pr)=relative(root_path,parent)else{continue};considered+=1;
  let childrel=if pr=="."{pattern.into()}else{format!("{pr}/{pattern}")};if !rel(&childrel){return Err(unavailable())}
  let Some(f)=files.get(&childrel)else{*counts.get_mut("no_matching_observation").unwrap()+=1;continue};
  if out.len()>=MAX_MATCHES{return Err(err("ERR_VALIDATION","同结构候选超过64个，不能提供完整预览；请缩小范围"))}
  let childpath=Path::new(root_path).join(&childrel).to_str().ok_or_else(unavailable)?.replace('\\',"/");
  let actual_parent_ref=stable_ref(rid,sid,&d["identity"]);let child_ref=stable_ref(rid,sid,&f["identity"]);
  let matched=positives.iter().any(|v|v["parent_path"]==pr&&v["child_path"]==childrel&&v["parent_ref"]==actual_parent_ref&&v["child_ref"]==child_ref);
  // All classifications are a dry preview. No rows/relations/rule execution.
  let (state,reason)=if d["deployments"]!=1||d["parent_relations"]!=0||d["root_path"]!=parent||!id(&d["identity"])||d["identity"]["volume_id"]!=vol||matches!(d["health"].as_str(),Some("offline"|"partial_missing"|"not_deployed"|"entry_broken"|"suspected_remnant")){("withheld","parent_deployment_not_independent_current")}
  else if let Some(v)=candidates.get(&pr){
   if v["identity"]!=d["identity"]||v["kind"]!="project"||v["primary_purpose"]!="development"||!v["owner"].is_null()||v["rule_conflict"]==true||v["delivery_form"]!=d["delivery"]{("conflict","current_parent_observation_disagrees")}
   else if (!cond["parent_delivery_condition"].is_null()&&d["delivery"]!=cond["parent_delivery_condition"])||learning::project_entry_shape(v,&pr).ok().as_ref()!=Some(&cond["parent_entry_structure"]){("different_structure","parent_entry_structure_or_known_delivery_different")}
   else if pandian_scanner::observe_item_identity(Path::new(parent)).as_ref()!=Some(&d["identity"])||pandian_scanner::observe_regular_identity(Path::new(&childpath)).as_ref()!=Some(&f["identity"]){("withheld","same_path_physical_identity_changed_or_unreadable")}
     else if !cond["parent_entry_structure"].as_array().ok_or_else(unavailable)?.iter().all(|e|{
    let Some(relpath)=e.as_array().and_then(|a|a.get(1)).and_then(Value::as_str)else{return false};
    let k=if pr=="."{relpath.to_owned()}else{format!("{pr}/{relpath}")};
    if !rel(&k){return false}
    let Some(receipt)=files.get(&k)else{return false};
    let p=Path::new(root_path).join(&k);
    pandian_scanner::observe_regular_identity(&p).as_ref()==Some(&receipt["identity"])
   }){("withheld","parent_entry_observation_changed_or_unavailable")}
 else if locks.iter().any(|(_,path,v)|norm(path)==norm(&childpath)||v["identity"]==f["identity"]||norm(path)==norm(parent)||v["identity"]==d["identity"]){("existing_lock","manual_override_has_priority")}
   else if file_counts.get(&f["identity"].to_string()).copied()!=Some(1){("conflict","same_physical_object_multiple_observed_paths")}
   else if matched{("confirmed","actual_v76_sample_rechecked")}
   else if deps.iter().any(|x|x["deployment_id"]!=d["deployment_id"]&&(x["identity"]==f["identity"]||x["path"].as_str().is_some_and(|p|norm(p)==norm(&childpath)||(inside(&childpath,p)&&inside(p,parent))))){("conflict","existing_registration_or_nested_deployment_boundary")}
   else if candidates.get(&childrel).is_some_and(|x|x["rule_conflict"]==true||!x["owner"].is_null()){("conflict","current_child_candidate_competing_evidence")}
   else{("proposed_unknown","structure_matches_but_ownership_unproven")}
  }else{("withheld","parent_not_in_current_candidate_projection")};
  *counts.get_mut(state).ok_or_else(unavailable)?+=1;
  out.push(json!({"parent_path":pr,"child_path":childrel,"parent_ref":actual_parent_ref,"child_ref":child_ref,"state":state,"reason":reason,"observed_receipt":f["decision_evidence_digest"],"ownership_inferred":false}));
 }
 // Every supporting positive must be actually present in the reviewed
 // current scope; do not permit a preview with only the plausible matches.
 if counts["confirmed"]!=positives.len(){return Err(unavailable())}
 if pandian_scanner::observe_item_identity(Path::new(root_path)).as_ref()!=Some(&m["source"]["root_identity"]){return Err(unavailable())}
 out.sort_by(|a,b|a["parent_path"].as_str().cmp(&b["parent_path"].as_str()).then(a["child_path"].as_str().cmp(&b["child_path"].as_str())));
 Ok(json!({"state":"complete_observed_subset","scope":"this_registered_root_and_same_scan_only","snapshot":"persisted_observations_plus_exact_physical_identity_recheck","counts":counts,"registered_projects_considered":considered,"items":out,
 "max_matches":MAX_MATCHES,"can_save_disabled":counts["withheld"]==0,"rule_engine_executed":false,"actual_t3_execution":false,"actual_rule_conflict_resolution":false,"automatic_owner_write":false,"current_root_id":rid,"current_session_id":sid}))
}
fn plan(data:&Path,c:&Connection,p:&Value)->R<(Value,Value)>{
 selection(p)?;let r=rev_request(p,c)?;let rid=strv(p,"root_id")?;let sid=strv(p,"session_id")?;
 let s=suggestion(data,c,rid,sid,r)?;if p["suggestion_id"]!=s["suggestion_id"]{return Err(unavailable())}
 let (path,rootid)=root(c,rid,sid)?;let m=manifest(rid,sid,&rootid,&s)?;
 let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM recognition_rule_packs WHERE pack_id=? AND version=?)",params![strv(&m,"pack_id")?,strv(&m,"version")?],|r|r.get(0))?;
 if exists{return Err(err("ERR_VALIDATION","同一证据草案已保存或已撤回；须重新扫描形成新建议，不能重复保存"))}
 let (n,bytes):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(manifest_yaml AS BLOB))),0) FROM recognition_rule_packs",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if n>=64||bytes.saturating_add(m.to_string().len() as i64)>MAX_BYTES{return Err(bad())}
 let sim=simulation(data,c,&m,&s,&path)?;
 let mut receipt=json!({"action":"save_disabled_personal_draft","expected_revision":r,"suggestion_id":s["suggestion_id"],"source_type":"personal","manifest":m,"manifest_sha256":digest(&m),"simulation":sim,"activation_supported":false,"is_enabled":false,"disk_mutation":false,"ownership_inferred":false});
 receipt["digest"]=json!(digest(&receipt));Ok((receipt,m))
}
pub(crate) fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","suggestion_id","expected_revision"])?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let (r,_)=plan(data,&t,p)?;Ok(r)
}
pub(crate) fn save(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","suggestion_id","expected_revision","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请先核对模拟并明确确认，仅保存禁用草案"))}
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let (r,m)=plan(data,&t,p)?;
 if p["digest"]!=r["digest"]||r["simulation"]["can_save_disabled"]!=true{return Err(unavailable())}
 let rev=rev(&t)?;let next=rev.checked_add(1).ok_or_else(unavailable)?;let id=uid()?;
 t.execute("INSERT INTO recognition_rule_packs(id,pack_id,version,name,author,source_type,is_enabled,manifest_yaml,installed_at) VALUES(?,?,?,'本地配套判断草案','本地用户','personal',0,?,datetime('now'))",params![id,strv(&m,"pack_id")?,strv(&m,"version")?,m.to_string()])?;
 let journal=json!({"format":FORMAT,"rule_pack_id":id,"manifest_sha256":r["manifest_sha256"],"expected_revision":rev,"new_revision":next,"preview_digest":r["digest"],"enabled":false,"disk_mutation":false});
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'rules.personal_draft_save',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,journal.to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;t.commit()?;
 Ok(json!({"id":id,"catalog_revision":next,"manifest_sha256":r["manifest_sha256"],"is_enabled":false,"activation_supported":false,"source_type":"personal","disk_mutation":false,"automatic_relation_write":false}))
}
pub(super)fn load_base(c:&Connection,id:&str)->R<(Value,bool,bool)>{
 if !tok(id){return Err(bad())}
 let (pack,version,source,enabled,raw):(String,String,String,bool,Option<String>)=c.query_row("SELECT pack_id,version,source_type,is_enabled,CASE WHEN length(CAST(manifest_yaml AS BLOB))<=65536 THEN manifest_yaml END FROM recognition_rule_packs WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(unavailable)?;
 if source!="personal"{return Err(unavailable())}
 let m=parsed(&raw.ok_or_else(unavailable)?)?;validate_manifest(&m)?;if m["pack_id"]!=pack||m["version"]!=version{return Err(unavailable())}
 let sha=digest(&m);
 let mut q=c.prepare("SELECT operation_type,status,CASE WHEN length(CAST(detail_json AS BLOB))<=16384 THEN detail_json END FROM operation_journal WHERE operation_type IN ('rules.personal_draft_save','rules.personal_draft_withdraw') AND json_extract(detail_json,'$.rule_pack_id')=? ORDER BY rowid LIMIT 3")?;
 let rows=q.query_map([id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if !(1..=2).contains(&rows.len()){return Err(unavailable())}
 let mut last=0i64;
 for (i,(op,status,raw)) in rows.iter().enumerate(){
  let v=parsed(raw.as_deref().ok_or_else(unavailable)?)?;
  let keys=if i==0{&["format","rule_pack_id","manifest_sha256","expected_revision","new_revision","preview_digest","enabled","disk_mutation"][..]}else{&["format","rule_pack_id","manifest_sha256","expected_revision","new_revision","preview_digest","enabled","disk_mutation","withdrawn"][..]};
  if !exact(&v,keys)||status!="completed"||v["format"]!=FORMAT||v["rule_pack_id"]!=id||v["manifest_sha256"]!=sha||v["enabled"]!=false||v["disk_mutation"]!=false||!v["preview_digest"].as_str().is_some_and(hex)||v["expected_revision"].as_i64().and_then(|r|r.checked_add(1))!=v["new_revision"].as_i64()||v["new_revision"].as_i64().is_none_or(|r|r<=0||r>rev(c).unwrap_or(0))||v["expected_revision"].as_i64().is_none_or(|r|r<last)||if i==0{op!="rules.personal_draft_save"}else{op!="rules.personal_draft_withdraw"||v["withdrawn"]!=true}{return Err(unavailable())}
  last=v["new_revision"].as_i64().ok_or_else(unavailable)?;
 }
 Ok((m,rows.len()==2,enabled))
}
fn load(c:&Connection,id:&str)->R<(Value,bool)>{let(m,withdrawn,enabled)=load_base(c,id)?;if enabled{return Err(unavailable())}Ok((m,withdrawn))}
pub(crate) fn list(data:&Path,p:&Value)->R<Value>{
 if p!=&json!({}){return Err(bad())}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let r=rev(&t)?;
 let mut q=t.prepare("SELECT id FROM recognition_rule_packs WHERE source_type='personal' ORDER BY installed_at DESC,id LIMIT 65")?;
 let ids=q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;if ids.len()>64{return Err(bad())}
 let mut items=vec![];
 let active=super::personal_advice::active(&t);
 for id in ids{if let Some(item)=crate::provisional_library::ordinary_component_draft_item(&t,&id,r)?{items.push(item);continue;}match load_base(&t,&id){Ok((m,withdrawn,enabled)) if active.as_ref().is_ok_and(|a|enabled==a.iter().any(|x|x.id==id)) && !(withdrawn&&enabled)=>{
  let current:Option<(String,Option<String>)>=t.query_row("SELECT path,last_baseline_scan_id FROM scan_roots WHERE id=?",[strv(&m["source"],"root_id")?],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
  let same=current.as_ref().and_then(|x|x.1.as_deref())==m["source"]["session_id"].as_str();
  items.push(json!({"id":id,"state":if withdrawn{"withdrawn"}else if enabled{"enabled_advice"}else{"disabled_draft"},"manifest":m,"manifest_sha256":digest(&m),"activation_supported":!withdrawn,"is_enabled":enabled,
  "scope_path_current_registration":current.as_ref().map(|x|&x.0),"source_session_is_current_baseline":same}))
 },_=>items.push(json!({"id":id,"state":"unavailable","manifest":Value::Null,"activation_supported":false,"is_enabled":Value::Null}))}}
 Ok(json!({"revision":r,"items":items,"activation_supported":true,"activation_mode":"pending_relationship_advice_only"}))
}
pub(crate) fn simulate(data:&Path,p:&Value)->R<Value>{
 keys(p,&["id","root_id","session_id","expected_revision"])?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let r=rev_request(p,&t)?;
 let (m,withdrawn)=load(&t,strv(p,"id")?)?;
 if withdrawn||p["root_id"]!=m["source"]["root_id"]||p["session_id"]!=m["source"]["session_id"]{return Err(unavailable())}
 let rid=strv(p,"root_id")?;let sid=strv(p,"session_id")?;let s=suggestion(data,&t,rid,sid,r)?;let (path,rootid)=root(&t,rid,sid)?;
 if manifest(rid,sid,&rootid,&s)?!=m{return Err(unavailable())}
 let sim=simulation(data,&t,&m,&s,&path)?;drop(t);drop(c);
 let c=connection(data,false)?;if rev(&c)?!=r||no_scan(&c).is_err(){return Err(unavailable())}
 Ok(json!({"id":p["id"],"revision":r,"is_enabled":false,"simulation":sim,"activation_supported":false}))
}
fn withdraw_plan(c:&Connection,p:&Value)->R<Value>{
 let r=rev_request(p,c)?;let (m,withdrawn)=load(c,strv(p,"id")?)?;if withdrawn{return Err(unavailable())}
 let mut v=json!({"id":p["id"],"expected_revision":r,"manifest_sha256":digest(&m),"action":"withdraw_disabled_draft","activation_supported":false,"is_enabled":false,"disk_mutation":false});
 v["digest"]=json!(digest(&v));Ok(v)
}
pub(crate) fn withdraw_preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["id","expected_revision"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;withdraw_plan(&t,p)
}
pub(crate) fn withdraw(data:&Path,p:&Value)->R<Value>{
 keys(p,&["id","expected_revision","digest","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请明确确认仅撤回本地禁用草案，保留历史"))}
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let v=withdraw_plan(&t,p)?;
 if p["digest"]!=v["digest"]{return Err(unavailable())}let rev=rev(&t)?;let next=rev.checked_add(1).ok_or_else(unavailable)?;
 let j=json!({"format":FORMAT,"rule_pack_id":p["id"],"manifest_sha256":v["manifest_sha256"],"expected_revision":rev,"new_revision":next,"preview_digest":v["digest"],"enabled":false,"disk_mutation":false,"withdrawn":true});
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'rules.personal_draft_withdraw',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,j.to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;t.commit()?;
 Ok(json!({"id":p["id"],"catalog_revision":next,"withdrawn":true,"is_enabled":false,"disk_mutation":false}))
}

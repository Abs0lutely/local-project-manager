//! Explicit deployment-specific shared (not owned) dependency. No configuration
//! parsing, execution, byte comparison, automatic registration or path search.
use super::*;
use std::path::{Component,PathBuf};
const FORM:&str="explicit_shared_dependency_v90";
fn bad()->CoreError{err("ERR_VALIDATION","请选择已登记的独立条目、具体部署和日常入口。")}
fn stale()->CoreError{err("ERR_STALE_REVISION","台账、范围或入口已变化，请重新预览。原关系未改动。")}
fn unknown()->CoreError{err("ERR_DEPENDENCY_SCOPE_UNKNOWN","缺少完整可核对的扫描范围，不会猜测归属或扩大扫描。")}
fn changed()->CoreError{err("ERR_DEPENDENCY_IDENTITY_CHANGED","部署或入口物理身份已变化，不继承旧关系。")}
fn conflict()->CoreError{err("ERR_DEPENDENCY_CONFLICT","已有关联、随附归属、嵌套路径或重复物理身份，不合并或覆盖。")}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn token(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|x|x.is_ascii_alphanumeric()||b"_-".contains(&x))).ok_or_else(bad)}
fn s<'a>(v:&'a Value,k:&str)->R<&'a str>{v[k].as_str().filter(|s|!s.is_empty()).ok_or_else(bad)}
fn keys(v:&Value,ks:&[&str])->R<()>{if v.as_object().is_none_or(|m|m.keys().any(|k|!ks.contains(&k.as_str()))){Err(bad())}else{Ok(())}}
fn digest(x:&Value)->String{format!("{:x}",Sha256::digest(json!([FORM,x]).to_string().as_bytes()))}
fn no_scan(c:&Connection)->R<()>{if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{Err(unknown())}else{Ok(())}}
fn norm(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn inside(p:&str,r:&str)->bool{let(p,r)=(norm(p),norm(r));p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|x|x.starts_with('/'))}
fn path(v:&str)->R<PathBuf>{let p=PathBuf::from(v);if !p.is_absolute()||v.len()>32760||v.starts_with("//")||v.starts_with("\\\\")||v.chars().any(char::is_control)||p.components().any(|x|matches!(x,Component::ParentDir|Component::CurDir)){return Err(bad())}
 #[cfg(windows)]if !matches!(p.components().next(),Some(Component::Prefix(x)) if matches!(x.kind(),std::path::Prefix::Disk(_)))||v.get(2..).is_none_or(|x|x.contains(':')){return Err(bad())}
 Ok(p)}
fn protected(data:&Path,p:&str)->R<()>{let exe=std::env::current_exe().map_err(|_|bad())?;for r in [data,exe.parent().ok_or_else(bad)?]{let r=r.to_str().ok_or_else(bad)?;if inside(p,r)||inside(r,p){return Err(bad())}}Ok(())}
fn ident(v:&Value,f:&Value)->R<Value>{if !v.as_str().is_some_and(|x|!x.is_empty()&&x.len()<=256)||!f.as_str().is_some_and(|x|!x.is_empty()&&x.len()<=256){return Err(unknown())}Ok(json!({"volume_id":v,"file_id":f}))}
fn row(c:&Connection,p:&Value)->R<Value>{
 keys(p,&["asset_id","deployment_id","entrypoint_id","root_id","session_id"])?;
 let(a,d,e)=(token(&p["asset_id"])?,token(&p["deployment_id"])?,token(&p["entrypoint_id"])?);
 // No args, environment variables, secrets, hooks or config.
 let mut r=c.query_row("SELECT a.id,a.display_name,a.kind,a.revision,d.id,d.label,d.canonical_path,d.volume_id,d.root_dir_file_id,d.delivery_form,d.revision,d.health_status,e.id,e.name,e.program_path,e.target_file_id,e.kind,e.role,e.requires_review,d.last_seen_scan_id FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.id=? AND d.id=? AND e.id=? AND a.archive_status='active' AND a.kind IN ('project','app','cli_tool','portable','package') AND d.is_archived=0 AND e.role IN ('primary','secondary','api','cli','train') AND e.kind IN ('executable','script')",params![a,d,e],|r|Ok(json!({
 "asset_id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"asset_revision":r.get::<_,i64>(3)?,"deployment_id":r.get::<_,String>(4)?,"deployment_label":r.get::<_,String>(5)?,"path":r.get::<_,Option<String>>(6)?,"volume_id":r.get::<_,Option<String>>(7)?,"dep_fid":r.get::<_,Option<String>>(8)?,"delivery_form":r.get::<_,String>(9)?,"deployment_revision":r.get::<_,i64>(10)?,"health":r.get::<_,String>(11)?,"entrypoint_id":r.get::<_,String>(12)?,"entry_name":r.get::<_,String>(13)?,"entry_path":r.get::<_,String>(14)?,"entry_fid":r.get::<_,Option<String>>(15)?,"entry_kind":r.get::<_,String>(16)?,"role":r.get::<_,String>(17)?,"entry_locked":r.get::<_,bool>(18)?,"registration_scan_id":r.get::<_,Option<String>>(19)?
 }))).optional()?.ok_or_else(bad)?;
 if matches!(r["health"].as_str(),Some("offline"|"not_deployed"|"partial_missing"|"suspected_remnant"|"entry_broken")){return Err(unknown())}
 if c.query_row("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE target_asset_id=? AND relation_type IN ('bundled_component','parent_child'))",[a],|r|r.get::<_,bool>(0))?{return Err(conflict())}
 let(p,ep)=(s(&r,"path")?,s(&r,"entry_path")?);path(p)?;path(ep)?;
 let single=r["delivery_form"]=="single_file";if if single{norm(p)!=norm(ep)}else{!inside(ep,p)||norm(p)==norm(ep)}{return Err(conflict())}
 let dep=ident(&r["volume_id"],&r["dep_fid"])?;
 let entry=if r["entry_fid"].is_null()&&r["kind"]=="project"&&r["entry_locked"]==true&&!single{Value::Null}else{ident(&r["volume_id"],&r["entry_fid"])?};
 if single&&dep!=entry{return Err(changed())}
 if c.query_row("SELECT EXISTS(SELECT 1 FROM deployments WHERE id<>?1 AND ((volume_id=?2 AND root_dir_file_id=?3) OR canonical_path=?4 COLLATE NOCASE))",params![d,r["volume_id"].as_str(),r["dep_fid"].as_str(),p],|r|r.get::<_,bool>(0))?{return Err(conflict())}
 r["deployment_identity"]=dep;r["entry_identity"]=entry;r["entry_identity_basis"]=json!(if r["entry_fid"].is_null(){"scope_observed_locked_project"}else{"registered_entry_identity"});Ok(r)
}
fn latest(c:&Connection,rid:&str)->R<Option<String>>{Ok(c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?)}
// A NULL formal entry identity is never silently repaired. If its actual
// registration scan retained an observed physical ID, a later replacement is
// explicit contrary evidence. An absent historical witness stays unknown.
fn registration_observation(c:&Connection,r:&Value,id:&Value)->R<&'static str>{
 if r["entry_identity_basis"]!="scope_observed_locked_project"{return Ok("registered_entry_identity")}
 let Some(sid)=r["registration_scan_id"].as_str()else{return Ok("historical_entry_identity_unknown")};
 let raw:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END FROM scan_sessions WHERE id=? AND status='completed'",[sid],|r|r.get(0)).optional()?.flatten();
 let Some(raw)=raw else{return Ok("historical_entry_identity_unknown")};
 let v:Value=serde_json::from_str(&raw).map_err(|_|unknown())?;
 let Some(items)=v["items"].as_array().filter(|v|v.len()<=4096)else{return Ok("historical_entry_identity_unknown")};
 let mut q=c.prepare("SELECT DISTINCT r.path FROM scan_coverage x JOIN scan_roots r ON r.id=x.root_id WHERE x.scan_id=? LIMIT 129")?;
 let roots=q.query_map([sid],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if roots.len()>128{return Err(unknown())}
 let ep=s(r,"entry_path")?;let mut found=false;
 for root in roots{if !inside(ep,&root){continue}for x in items{
  if x["path"].as_str().is_some_and(|p|p!="."&&pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&Path::new(&root).join(p).to_str().is_some_and(|v|norm(v)==norm(ep))){
   if x["identity"]!=*id{return Err(changed())}found=true
  }
 }}
 Ok(if found{"historical_scan_same_observation_not_formal_entry_lock"}else{"historical_entry_identity_unknown"})
}
// Respect explicit classification locks without changing or discarding them.
fn classification_locks(c:&Connection,r:&Value,entry:&Value)->R<Vec<Value>>{
 let dep=&r["deployment_identity"];let a=s(r,"asset_id")?;let p=s(r,"path")?;let ep=s(r,"entry_path")?;
 let dk=format!("{}:{}",s(dep,"volume_id")?,s(dep,"file_id")?);let ek=format!("{}:{}",s(entry,"volume_id")?,s(entry,"file_id")?);
 let mut q=c.prepare("SELECT id,scope_type,scope_value,override_kind,payload_json FROM user_overrides WHERE (scope_type='file_id' AND scope_value IN (?1,?2)) OR (scope_type='asset' AND scope_value=?3) OR (scope_type='canonical_path' AND scope_value IN (?4,?5) COLLATE NOCASE) OR (json_valid(payload_json) AND (replace(json_extract(payload_json,'$.path'),char(92),'/')=?4 COLLATE NOCASE OR replace(json_extract(payload_json,'$.path'),char(92),'/')=?5 COLLATE NOCASE)) ORDER BY id LIMIT 17")?;
 let rows=q.query_map(params![dk,ek,a,p,ep],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>16{return Err(conflict())}
 let mut out=vec![];
 for(id,scope,key,kind,raw)in rows{let v:Value=serde_json::from_str(&raw).map_err(|_|conflict())?;
  // Only an exact independent, same-kind deployment decision is compatible.
  // A separate entry pin is not project ownership proof.
  if scope!="file_id"||key!=dk||kind!="force_kind"||v["format"]!="manual_pin_v52"||v["identity"]!=*dep||v["independent"]!=true||v["kind"]!=r["kind"]||v["path"].as_str().is_none_or(|v|norm(v)!=norm(p)){return Err(conflict())}
  out.push(json!({"override_id":id,"receipt_sha256":format!("{:x}",Sha256::digest(raw.as_bytes()))}));
 }Ok(out)
}
fn scope(c:&Connection,data:&Path,sel:&Value,r:&Value,probe:bool)->R<Value>{
 let rid=token(&sel["root_id"])?;let sid=token(&sel["session_id"])?;
 let(root,vol,depth,baseline,ex):(String,Option<String>,u8,Option<String>,String)=c.query_row("SELECT path,volume_id,max_depth,last_baseline_scan_id,exclude_patterns_json FROM scan_roots WHERE id=? AND is_enabled=1",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(unknown)?;
 if baseline.as_deref()!=Some(sid)||latest(c,rid)?.as_deref()!=Some(sid)||!serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty())||vol.as_deref()!=r["deployment_identity"]["volume_id"].as_str(){return Err(unknown())}
 let(p,ep)=(s(r,"path")?,s(r,"entry_path")?);path(&root)?;protected(data,&root)?;if !inside(p,&root)||!inside(ep,&root)||norm(ep)==norm(&root){return Err(unknown())}
 if !c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status='completed') AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status!='completed')",params![sid,rid],|r|r.get::<_,bool>(0))?{return Err(unknown())}
 let(raw,anchor,rule,time):(Option<String>,Option<String>,String,Option<String>)=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END,CASE WHEN length(CAST(json_extract(summary_json,'$.environment_evidence_v65') AS BLOB))<=528384 THEN json_extract(summary_json,'$.environment_evidence_v65') END,rule_engine_hash,finished_at FROM scan_sessions WHERE id=? AND status='completed' AND json_extract(summary_json,'$.baseline_advanced')=1",[sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or_else(unknown)?;
 let obs:Value=serde_json::from_str(&raw.ok_or_else(unknown)?).map_err(|_|unknown())?;let anchor:Value=serde_json::from_str(&anchor.ok_or_else(unknown)?).map_err(|_|unknown())?;let root_id=&anchor["root_identity"];
 if anchor["scan_depth"]!=depth||root_id["volume_id"].as_str()!=vol.as_deref()||!root_id["file_id"].is_string()||obs["state"]!="complete"{return Err(unknown())}
 let matches:Vec<_>=obs["items"].as_array().filter(|v|v.len()<=4096).ok_or_else(unknown)?.iter().filter(|x|x["path"].as_str().is_some_and(|rel|rel!="."&&pandian_native_catalog_bridge::relation_evidence::relation_path(rel)&&Path::new(&root).join(rel).to_str().is_some_and(|v|norm(v)==norm(ep)))).collect();
 let[observed]=matches.as_slice()else{return Err(unknown())};
 let observed_id=ident(&observed["identity"]["volume_id"],&observed["identity"]["file_id"])?;
 if observed_id["volume_id"]!=r["deployment_identity"]["volume_id"]||(!r["entry_identity"].is_null()&&observed_id!=r["entry_identity"]){return Err(changed())}
 let historical=registration_observation(c,r,&observed_id)?;let locks=classification_locks(c,r,&observed_id)?;
 if probe{let current_root=pandian_scanner::observe_item_identity(Path::new(&root)).ok_or_else(unknown)?;if &current_root!=root_id{return Err(changed())}
  let dep=if r["delivery_form"]=="single_file"{pandian_scanner::observe_regular_identity(Path::new(p))}else if Path::new(p).is_dir(){pandian_scanner::observe_item_identity(Path::new(p))}else{None};
  let dep=dep.ok_or_else(unknown)?;let entry=pandian_scanner::observe_regular_identity(Path::new(ep)).ok_or_else(unknown)?;if dep!=r["deployment_identity"]||entry!=observed_id{return Err(changed())}}
 Ok(json!({"root_id":rid,"root_path":root,"root_identity":root_id,"session_id":sid,"depth":depth,"rule_engine_hash":rule,"finished_at":time,"coverage":"complete","entry_observation":observed["decision_evidence_digest"],"entry_identity":observed_id,"historical_entry_observation":historical,"classification_locks":locks}))
}
pub(crate) fn endpoint(c:&Connection,data:&Path,p:&Value,probe:bool)->R<Value>{let mut r=row(c,p)?;r["scope"]=scope(c,data,p,&r,probe)?;r["entry_identity"]=r["scope"]["entry_identity"].clone();Ok(r)}
pub fn choices(data:&Path,p:&Value)->R<Value>{
 keys(p,&["asset_id","query","page"])?;let a=if p["asset_id"].is_null(){None}else{Some(token(&p["asset_id"])?)};
 let query=p["query"].as_str().unwrap_or("");let page=p["page"].as_u64().unwrap_or(1);if query.len()>256||query.chars().any(char::is_control)||!(1..=100).contains(&page){return Err(bad())}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;no_scan(&t)?;let revision=rev(&t)?;
 let mut q=t.prepare("SELECT a.id,d.id,e.id FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE (?1 IS NULL OR a.id=?1) AND (?2='' OR instr(lower(a.display_name),lower(?2))>0 OR instr(lower(d.canonical_path),lower(?2))>0) AND a.archive_status='active' AND a.kind IN ('project','app','cli_tool','portable','package') AND d.is_archived=0 AND d.canonical_path IS NOT NULL AND d.volume_id IS NOT NULL AND d.root_dir_file_id IS NOT NULL AND (e.target_file_id IS NOT NULL OR (a.kind='project' AND e.requires_review=1)) AND e.role IN ('primary','secondary','api','cli','train') AND e.kind IN ('executable','script') ORDER BY a.display_name,d.label,e.name,e.id LIMIT 51 OFFSET ?3")?;
 let raw=q.query_map(params![a,query,(page-1)*50],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;drop(q);
 let mut q=t.prepare("SELECT id,path,last_baseline_scan_id FROM scan_roots WHERE is_enabled=1 AND last_baseline_scan_id IS NOT NULL ORDER BY id LIMIT 129")?;
 let roots=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;if roots.len()>128{return Err(unknown())}
 let mut out=vec![];let mut unavailable=0;
 for(a,d,e)in raw.iter().take(50){let mut sel=json!({"asset_id":a,"deployment_id":d,"entrypoint_id":e});let Ok(r)=row(&t,&sel)else{unavailable+=1;continue};let mut found=false;
  for(rid,root,sid)in &roots{if !inside(s(&r,"path")?,root){continue}sel["root_id"]=json!(rid);sel["session_id"]=json!(sid);
   if let Ok(sc)=scope(&t,data,&sel,&r,false){out.push(json!({"selection":sel,"name":r["name"],"path":r["path"],"entry_path":r["entry_path"],"root_path":sc["root_path"],"entry_locked":r["entry_locked"],"target_eligible":r["entry_identity_basis"]=="registered_entry_identity"&&r["entry_locked"]==true}));found=true}
   if out.len()>=200{return Err(unknown())}}
  if !found{unavailable+=1}}
 Ok(json!({"revision":revision,"items":out,"page":page,"has_more":raw.len()>50,"unavailable_rows":unavailable,"physical_recheck_on_preview":true}))
}
fn relation(c:&Connection,id:&str)->R<Value>{let row=c.query_row("SELECT id,source_asset_id,target_asset_id,evidence_json,created_at FROM asset_relations WHERE id=? AND relation_type='shared_dependency' AND link_mechanism='explicit' AND created_by='user'",[id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"source_asset_id":r.get::<_,String>(1)?,"target_asset_id":r.get::<_,String>(2)?,"raw":r.get::<_,String>(3)?,"created_at":r.get::<_,String>(4)?}))).optional()?.ok_or_else(bad)?;let e:Value=serde_json::from_str(s(&row,"raw")?).map_err(|_|stale())?;if e["format"]!=FORM||e["source"]["asset_id"]!=row["source_asset_id"]||e["target"]["asset_id"]!=row["target_asset_id"]{return Err(stale())}Ok(row)}
fn insert(c:&Connection,row:&Value)->R<()>{c.execute("INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'shared_dependency','explicit',?,'user',?)",params![s(row,"id")?,s(row,"source_asset_id")?,s(row,"target_asset_id")?,s(row,"raw")?,s(row,"created_at")?])?;Ok(())}
fn pair_free(c:&Connection,a:&str,b:&str)->R<()>{if c.query_row("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 AND target_asset_id=?2 AND relation_type='shared_dependency') OR EXISTS(SELECT 1 FROM asset_relations WHERE ((source_asset_id=?1 AND target_asset_id=?2) OR (source_asset_id=?2 AND target_asset_id=?1)) AND relation_type IN ('parent_child','bundled_component'))",params![a,b],|r|r.get::<_,bool>(0))?{Err(conflict())}else{Ok(())}}
fn plan(c:&Connection,data:&Path,p:&Value,apply:bool)->R<Value>{
 let action=s(p,"action")?;let mut k=match action{"mark_shared_dependency"=>vec!["action","source","target","expected_revision","cache_proposal"],"remove_shared_dependency"=>vec!["action","relation_id","expected_revision"],_=>return Err(bad())};if apply{k.extend(["digest","confirm"])}keys(p,&k)?;no_scan(c)?;let r=rev(c)?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 if action=="remove_shared_dependency"{return Ok(json!({"action":action,"revision":r,"relation":relation(c,token(&p["relation_id"])?)?}))}
 let(a,b)=(token(&p["source"]["asset_id"])?,token(&p["target"]["asset_id"])?);if a==b{return Err(conflict())}pair_free(c,a,b)?;
 let(source,target)=(endpoint(c,data,&p["source"],true)?,endpoint(c,data,&p["target"],true)?);
 if target["entry_identity_basis"]!="registered_entry_identity"||target["entry_locked"]!=true{return Err(unknown())}
 if source["deployment_identity"]==target["deployment_identity"]||source["entry_identity"]==target["entry_identity"]||inside(s(&source,"path")?,s(&target,"path")?)||inside(s(&target,"path")?,s(&source,"path")?){return Err(conflict())}
 let mut plan=json!({"action":action,"revision":r,"source":source,"target":target});if !p["cache_proposal"].is_null(){plan["cache_proposal"]=crate::cache_refs::verify_binding(c,data,&p["cache_proposal"],&plan["source"],&plan["target"])?;}Ok(plan)
}
pub fn preview(data:&Path,p:&Value)->R<Value>{let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(&t,data,p,false)?;let mut receipt=json!({"action":x["action"],"expected_revision":x["revision"],"digest":digest(&x),"ownership":false,"disk_mutation":false,"runtime_verified":false,"source":x["source"],"target":x["target"]});if !x["cache_proposal"].is_null(){receipt["cache_proposal"]=x["cache_proposal"].clone();}if x["action"]=="remove_shared_dependency"{let e:Value=serde_json::from_str(s(&x["relation"],"raw")?).map_err(|_|stale())?;receipt["source"]=e["source"].clone();receipt["target"]=e["target"].clone()}Ok(receipt)}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认仅记录共享依赖，不移动或执行程序。"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(&t,data,p,true)?;if p["digest"]!=digest(&x){return Err(stale())}drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let x=plan(&t,data,p,true)?;if p["digest"]!=digest(&x){return Err(stale())}
 let r=x["revision"].as_i64().ok_or_else(stale)?;let next=r.checked_add(1).ok_or_else(stale)?;
 let safe:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,r],|r|r.get(0))?;if !safe{return Err(stale())}
 let batch=migration::fresh_id()?;let row=if x["action"]=="mark_shared_dependency"{
  let time:String=t.query_row("SELECT datetime('now')",[],|r|r.get(0))?;
  let mut e=json!({"format":FORM,"basis":"explicit_user_confirmation","source_kind":"user_confirmation_and_physical_observation","source_version":90,"claim_state":"explicit_confirmed","source":x["source"],"target":x["target"],"catalog_revision":r,"observed_at":time,"exclusive_owner":false,"runtime_verified":false,"deployment_specific":true});
  if !x["cache_proposal"].is_null(){e["declared_cache_reference"]=x["cache_proposal"].clone();}
  let row=json!({"id":migration::fresh_id()?,"source_asset_id":x["source"]["asset_id"],"target_asset_id":x["target"]["asset_id"],"raw":e.to_string(),"created_at":time});insert(&t,&row)?;row
 }else{let row=x["relation"].clone();if t.execute("DELETE FROM asset_relations WHERE id=? AND evidence_json=?",params![s(&row,"id")?,s(&row,"raw")?])?!=1{return Err(stale())}row};
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,r,next,json!({"operation":FORM,"action":x["action"],"relation":row}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'assets.adjust_relation',?,1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,restore,json!({"batch_id":batch,"relation_id":row["id"],"relation_type":"shared_dependency","disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"relation_id":row["id"],"source_asset_id":row["source_asset_id"],"target_asset_id":row["target_asset_id"],"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认撤销这一条共享关系"))}
 let batch=token(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;no_scan(&t)?;let r=rev(&t)?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let(after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if after!=r||undone||v["operation"]!=FORM{return Err(stale())}let row=&v["relation"];
 if v["action"]=="mark_shared_dependency"{if relation(&t,s(row,"id")?)?!=*row||t.execute("DELETE FROM asset_relations WHERE id=?",[s(row,"id")?])?!=1{return Err(stale())}}
 else if v["action"]=="remove_shared_dependency"{pair_free(&t,s(row,"source_asset_id")?,s(row,"target_asset_id")?)?;insert(&t,row)?}else{return Err(stale())}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,json!({"batch_id":batch,"relation_type":"shared_dependency","disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"undone_batch":batch,"global_revision":next,"disk_mutation":false}))
}
fn saved_status(c:&Connection,data:&Path,old:&Value)->R<&'static str>{
 let sc=&old["scope"];let rid=token(&sc["root_id"])?;let sid=latest(c,rid)?.ok_or_else(unknown)?;
 let sel=json!({"asset_id":old["asset_id"],"deployment_id":old["deployment_id"],"entrypoint_id":old["entrypoint_id"],"root_id":rid,"session_id":sid});let now=endpoint(c,data,&sel,true)?;
 if now["scope"]["classification_locks"]!=sc["classification_locks"]||now["entry_locked"]!=old["entry_locked"]||now["entry_identity_basis"]!=old["entry_identity_basis"]||now["deployment_identity"]!=old["deployment_identity"]||now["entry_identity"]!=old["entry_identity"]||norm(s(&now,"path")?)!=norm(s(old,"path")?)||norm(s(&now,"entry_path")?)!=norm(s(old,"entry_path")?)||now["scope"]["root_identity"]!=sc["root_identity"]||norm(s(&now["scope"],"root_path")?)!=norm(s(sc,"root_path")?){return Err(changed())}
 Ok("identity_rechecked")
}
fn state(c:&Connection,data:&Path,v:&Value)->&'static str{if no_scan(c).is_err(){return "unknown_current_scope"}match saved_status(c,data,v){Ok(s)=>s,Err(e) if matches!(e.code,"ERR_DEPENDENCY_IDENTITY_CHANGED"|"ERR_DEPENDENCY_CONFLICT")=>"requires_review",Err(_)=>"unknown_current_scope"}}
pub fn attach(c:&Connection,data:&Path,id:&str,asset:&mut Value)->R<()>{
 let mut q=c.prepare("SELECT r.id,r.source_asset_id,r.target_asset_id,a.display_name,b.display_name,r.evidence_json,r.link_mechanism,r.created_by,r.created_at FROM asset_relations r JOIN assets a ON a.id=r.source_asset_id JOIN assets b ON b.id=r.target_asset_id WHERE r.relation_type='shared_dependency' AND (r.source_asset_id=?1 OR r.target_asset_id=?1) ORDER BY r.id LIMIT 101")?;
 let rows=q.query_map([id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,Option<String>>(6)?,r.get::<_,String>(7)?,r.get::<_,String>(8)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 // Bounded selected asset detail; no file content or program execution.
 let mut out=vec![];for(i,src,dst,sn,tn,raw,mech,creator,time)in rows.iter().take(100){let e:Value=serde_json::from_str(raw).unwrap_or(Value::Null);let managed=e["format"]==FORM&&e["source"]["asset_id"]==*src&&e["target"]["asset_id"]==*dst&&mech.as_deref()==Some("explicit")&&creator=="user";
 let(ss,ts)=if managed{(state(c,data,&e["source"]),state(c,data,&e["target"]))}else{("unknown_current_scope","unknown_current_scope")};
 out.push(json!({"relation_id":i,"source_asset_id":src,"target_asset_id":dst,"source_name":sn,"target_name":tn,"source_path":e["source"]["path"],"target_path":e["target"]["path"],"source_entry":e["source"]["entry_path"],"target_entry":e["target"]["entry_path"],"source_scope":e["source"]["scope"]["root_path"],"target_scope":e["target"]["scope"]["root_path"],"source_state":ss,"target_state":ts,"explicit_user":managed,"confirmed_at":time,"historical":true,"runtime_verified":false,"deployment_specific":managed}));}
 asset["shared_dependencies"]=json!(out);asset["shared_dependencies_truncated"]=json!(rows.len()>100);Ok(())
}

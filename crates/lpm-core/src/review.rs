use super::*;
fn mapped(e:String)->CoreError{
 let code=match e.as_str(){
   "ERR_STALE_REVISION"=>"ERR_STALE_REVISION","ERR_SELECTION_CHANGED"=>"ERR_STALE_REVISION","ERR_NOT_FOUND"=>"ERR_NOT_FOUND",
   "ERR_DB_INCOMPATIBLE"=>"ERR_DB_INCOMPATIBLE","ERR_RESTORE_POINT_REQUIRED"=>"ERR_CONFIRM_REQUIRED","ERR_SCOPE_UNAVAILABLE"=>"ERR_IO_PERMISSION",
   _=>"ERR_VALIDATION"
 };
 err(code,&format!("审阅请求未完成：{e}"))
}
fn args(p:&Value,keys:&[&str])->R<()> {if p.as_object().is_none_or(|m|m.keys().any(|k|!keys.contains(&k.as_str()))){return Err(err("ERR_VALIDATION","审阅请求字段无效"))}Ok(())}
fn approval_digest(base:&str,suite:&[Value],source:&[Value])->String{
 let d=if suite.is_empty(){base.to_owned()}else{format!("{:x}",Sha256::digest(json!({"base_digest":base,"suite_guards":suite}).to_string().as_bytes()))};
 if source.is_empty(){d}else{format!("{:x}",Sha256::digest(json!({"base_digest":d,"source_guards_v111":source}).to_string().as_bytes()))}
}
fn select(c:&Connection,p:&Value)->R<(String,Vec<String>,i64)>{
 pandian_discovery_panel_read::exact_selection(c,p["selection"].clone()).map_err(|e|err(e.code,"所选候选已变化，请重新筛选、勾选或刷新"))
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 args(p,&["selection","action"])?;
 let action=p["action"].as_str().ok_or_else(||err("ERR_VALIDATION","须明确登记或拒绝"))?;
 let c=connection(data,false)?;let(s,ids,rev)=select(&c,p)?;
 if action=="accept"{for id in &ids{crate::root_review::require_fresh_candidate(&c,&s,id)?;}}
 let guards=if action=="accept"{crate::suite_ledger::generic_guards(data,&c,&s,&ids,rev)?}else{vec![]};
 let source=if action=="accept"{crate::source_declaration::generic_guards(data,&c,&s,&ids)?}else{vec![]};
 let mut v=pandian_review_commit::preview(&c,&s,&ids,action,rev).map_err(mapped)?;
 v["digest"]=json!(approval_digest(v["digest"].as_str().ok_or_else(||err("ERR_STALE_REVISION","审阅摘要无效"))?,&guards,&source));

 Ok(v)
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 args(p,&["selection","action","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先预览，明确确认后才能登记"))}
 let action=p["action"].as_str().ok_or_else(||err("ERR_VALIDATION","须明确登记或拒绝"))?;
 let digest=p["digest"].as_str().filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(||err("ERR_VALIDATION","审阅摘要无效"))?;
 let c=connection(data,false)?;let(s,ids,rev)=select(&c,p)?;
 let boundary:Vec<_>=if action=="accept"{ids.iter().map(|id|crate::root_review::require_fresh_candidate(&c,&s,id)).collect::<R<Vec<_>>>()?.into_iter().flatten().collect()}else{vec![]};
 let guards=if action=="accept"{crate::suite_ledger::generic_guards(data,&c,&s,&ids,rev)?}else{vec![]};
 let source=if action=="accept"{crate::source_declaration::generic_guards(data,&c,&s,&ids)?}else{vec![]};
 let verified=pandian_review_commit::preview(&c,&s,&ids,action,rev).map_err(mapped)?;
 let base_digest=verified["digest"].as_str().ok_or_else(||err("ERR_STALE_REVISION","审阅摘要无效"))?;
 let expected_digest=approval_digest(base_digest,&guards,&source);
 if expected_digest!=digest{return Err(err("ERR_STALE_REVISION","审阅范围或合集声明已变化，请重新预览"))}
 drop(c);
 // Managed verified catalog snapshot only; never copies target files.
 let restore=catalog_snapshot(data,true)?;
 let mut c=connection(data,true)?;
 let datakey=data.to_string_lossy().replace('\\',"/").to_lowercase();
 let observe=|p:&Path|{
   let key=p.to_string_lossy().replace('\\',"/").to_lowercase();
   if key==datakey||key.strip_prefix(datakey.trim_end_matches('/')).is_some_and(|x|x.starts_with('/')){return None}
   if boundary.iter().any(|(root,proof)|p==root&&!crate::root_review::fresh(root,proof)){return None}
   if guards.iter().any(|g|!crate::suite_ledger::generic_guard_matches(p,g))||source.iter().any(|g|!crate::source_declaration::matches_path(p,g)){return None}
   pandian_scanner::observe_item_identity(p)
 };
 let regular=|p:&Path|{let key=p.to_string_lossy().replace('\\',"/").to_lowercase();
   if key==datakey||key.strip_prefix(datakey.trim_end_matches('/')).is_some_and(|x|x.starts_with('/')){return None}
   pandian_scanner::observe_regular_identity(p)
 };
 pandian_review_commit::apply_checked(&mut c,&s,&ids,action,rev,base_digest,&restore,observe,regular).map_err(mapped)
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 args(p,&["batch_id","expected_revision","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认后才撤销最近审阅"))}
 let batch=p["batch_id"].as_str().ok_or_else(||err("ERR_VALIDATION","缺少审阅批次编号"))?;
 let rev=p["expected_revision"].as_i64().ok_or_else(||err("ERR_VALIDATION","缺少修订号"))?;
 // Environment reviews use the same global revision fence and operation
 // journal but a dedicated metadata-only undo payload.
 let c=connection(data,false)?;
 let operation=c.query_row("SELECT json_extract(undo_payload_json,'$.operation') FROM review_batches WHERE id=?",[batch],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
 if operation.as_deref()==Some(crate::remove_catalog::FORM){drop(c);return crate::remove_catalog::undo(data,p)}
 if operation.as_deref()==Some(crate::assign_parent::FORM){drop(c);return crate::assign_parent::undo(data,p)}
 drop(c);match operation.as_deref(){Some("personal_output_protection_v105")=>return crate::output_protection::undo(data,p),Some("bulk_asset_tags_v94b")=>return crate::asset_tags::undo(data,p),Some("explicit_jpackage_bundled_v92")=>return crate::jpackage_ledger::undo(data,p),Some("suite_register_v77")=>return crate::suite_ledger::undo(data,p),Some("explicit_shared_dependency_v90")=>return crate::shared_dependency::undo(data,p),Some("component_relation_v76")=>return crate::component_ledger::undo(data,p),Some("environment_register_v66")=>return crate::environment_ledger::undo(data,p),Some("manual_script_register_v67")=>return crate::manual_asset::undo(data,p),Some("resource_register_v68")=>return crate::resource_ledger::undo(data,p),Some("archive_register_v71")=>return crate::archive_ledger::undo(data,p),Some("explicit_asset_merge_v119")=>return crate::asset_merge::undo(data,p),Some("explicit_deployment_split_v120")=>return crate::asset_merge::split_undo(data,p),Some("manual_pe_versions_v118")=>return crate::manual_versions::undo(data,p),Some("product_versions_v70")=>return crate::product_ledger::undo(data,p),Some("git_workspace_v69")=>return crate::git_ledger::undo(data,p),_=>{}}

 pandian_review_commit::undo(&mut connection(data,true)?,batch,rev).map_err(mapped)
}

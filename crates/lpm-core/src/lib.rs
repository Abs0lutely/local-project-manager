//! Native M0 cut: never creates a catalog on queries. No destructive handler.
#[cfg(feature="fixture-lab")] pub mod cleanup_fixture;
mod recovery;
mod asset_edit;
mod asset_tags;
mod locate;
mod migration;
mod rule_simulation;
mod rule_import;
mod rule_config;
pub use rule_import::read_file as read_rule_package_file;
mod discovery;
mod scan_jobs;
mod segmented_scan;
mod review;
mod bulk_kind;
mod library_locations;
mod registered_browse;
mod scope_routes;
mod volume_preview;
pub mod shallow_projects;
pub mod shallow_software;
pub mod project_groups;
mod shallow_project_preview;
#[cfg(any(windows,test))]
mod automatic_installed_classification;
mod automatic_independent_entry;
mod automatic_python_classification;
mod automatic_rust_classification;
mod automatic_node_classification;
mod provisional_library;
pub use shallow_project_preview::preview_shallow_projects;
pub mod volume_project_preview;
pub use provisional_library::{QualificationCatalog, LaunchCwdSelection};
pub use volume_preview::preview_volumes;
mod root_exclusions;
mod manual_pin;
mod environment_ledger;
mod jpackage_ledger;
mod manual_asset;
mod resource_ledger;
mod git_ledger;
mod product_ledger;
mod manual_versions;
mod asset_merge;
mod assign_parent;
mod remove_catalog;
mod archive_ledger;
mod component_ledger;
mod shared_dependency;
mod cache_refs;
mod suite_ledger;
mod source_declaration;
mod root_review;
mod root_review_v124;
mod size_ledger;
mod space_analysis;
mod output_protection;
mod cleanup_advice;
mod recovery_source;
mod user_output_backup;
mod metadata_guard;
mod runtime_gate;
pub use migration::{prepare_catalog_on_startup,startup_migration_plan,apply_startup_migration,StartupMigrationPlan};
use std::{path::Path, fs, time::Duration};
use rusqlite::{Connection,OpenFlags,OptionalExtension,params,TransactionBehavior};
use serde_json::{Value,json};
use sha2::{Sha256,Digest};
pub struct CoreError{pub code:&'static str,pub message:String}
impl std::fmt::Debug for CoreError{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{} {}",self.code,self.message)}}
impl CoreError{pub fn exit_code(&self)->i32{match self.code{"ERR_VALIDATION"=>2,"ERR_NOT_FOUND"=>3,"ERR_STALE_REVISION"=>4,"ERR_CONFIRM_REQUIRED"=>5,"ERR_ENTRY_LOCKED_REVIEW"=>6,"ERR_PORT_CONFLICT"=>7,"ERR_IO_PERMISSION"=>8,"ERR_DB_INCOMPATIBLE"=>10,_=>1}}}
fn err(code:&'static str,text:&str)->CoreError{CoreError{code,message:text.into()}}
impl From<rusqlite::Error> for CoreError{fn from(e:rusqlite::Error)->Self{err("ERR_DB_INCOMPATIBLE",&e.to_string())}}
type R<T>=Result<T,CoreError>;
const DDL:&str=include_str!("../../../migrations/001.sql");
const DB:&str="catalog.sqlite3";
fn link_like(p:&Path)->bool{
 match fs::symlink_metadata(p){Ok(m)=>{let flag=m.file_type().is_symlink();
 #[cfg(windows)] let flag={use std::os::windows::fs::MetadataExt;flag || m.file_attributes()&0x400!=0};
 flag},Err(e)=>e.kind()!=std::io::ErrorKind::NotFound}
}
fn valid_dir(dir:&Path)->R<()>{if !dir.is_absolute()||!dir.is_dir()||dir.ancestors().any(link_like){return Err(err("ERR_IO_PERMISSION","请选择已存在的本机独立目录，不能通过链接访问。"))}Ok(())}
fn configure(c:&Connection)->R<()>{c.busy_timeout(Duration::from_secs(5))?;c.pragma_update(None,"foreign_keys",true)?;Ok(())}
/// Explicit initialization only. Atomic create_new; refuse non-empty or previously populated location.
pub fn initialize(dir:&Path)->R<()>{
 valid_dir(dir)?;if fs::read_dir(dir).map_err(|_|err("ERR_IO_PERMISSION","目录不可读"))?.next().is_some(){return Err(err("ERR_VALIDATION","新台账必须使用空目录；不会覆盖或导入其他台账。"))}
 let p=dir.join(DB);fs::OpenOptions::new().create_new(true).write(true).open(&p).map_err(|_|err("ERR_IO_PERMISSION","无法独占创建台账"))?;
 let mut c=Connection::open_with_flags(p,OpenFlags::SQLITE_OPEN_READ_WRITE|OpenFlags::SQLITE_OPEN_NOFOLLOW)?;configure(&c)?;c.pragma_update(None,"journal_mode","WAL")?;
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;t.execute_batch(DDL)?;t.execute_batch(migration::DDL2)?;t.execute_batch(migration::DDL3)?;t.execute_batch(migration::DDL4)?;t.execute_batch(migration::DDL5)?;t.execute_batch(migration::DDL6)?;t.execute_batch(migration::DDL7)?;t.execute_batch(migration::DDL8)?;t.execute_batch(migration::DDL9)?;t.execute_batch(migration::DDL10)?;t.execute_batch(migration::DDL11)?;t.execute_batch(migration::DDL12)?;t.execute_batch(migration::DDL13)?;t.execute_batch(migration::DDL14)?;t.execute_batch(migration::DDL15)?;t.execute_batch(migration::DDL16)?;t.execute_batch(migration::DDL17)?;t.execute_batch(migration::DDL18)?;t.execute_batch(migration::DDL19)?;t.execute_batch(migration::DDL20)?;t.execute_batch(migration::DDL21)?;t.execute_batch(migration::DDL22)?;t.execute_batch(migration::DDL23)?;t.execute_batch(migration::DDL24)?;t.execute_batch(migration::DDL25)?;t.commit()?;Ok(())
}
fn raw_connection(dir:&Path,write:bool)->R<Connection>{
 valid_dir(dir)?;let p=dir.join(DB);
 if [DB,"catalog.sqlite3-wal","catalog.sqlite3-shm","catalog.sqlite3-journal"].iter().any(|s|link_like(&dir.join(s))){
  return Err(err("ERR_IO_PERMISSION","不打开链接台账或外部日志文件"))
 }
 if !p.is_file(){return Err(err("ERR_NOT_FOUND","没有找到已初始化的原生台账。"))}
 let c=Connection::open_with_flags(p,(if write{OpenFlags::SQLITE_OPEN_READ_WRITE}else{OpenFlags::SQLITE_OPEN_READ_ONLY})|OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
 configure(&c)?;Ok(c)
}
fn connection(dir:&Path,write:bool)->R<Connection>{
 // Existing old native catalogs remain readable. Ordinary write commands cannot
 // upgrade implicitly. Future/unknown versions are rejected before writable open.
 let c=raw_connection(dir,false)?;let v=migration::validate_header(&c)?;
 if !write{return Ok(c)}
 if v!=migration::CURRENT{return Err(err("ERR_DB_INCOMPATIBLE","台账需要前向升级；请先运行 upgrade --confirm 或启动新版窗口。"))}
 drop(c);
 let c=raw_connection(dir,true)?;
 if migration::validate_header(&c)?!=migration::CURRENT{return Err(err("ERR_DB_INCOMPATIBLE","台账版本在打开期间改变；拒绝写入。"))}
 Ok(c)
}
#[derive(Clone,Copy)]pub enum ActorKind{Cli,Gui}
impl ActorKind{fn as_str(self)->&'static str{match self{Self::Cli=>"cli",Self::Gui=>"gui"}}}
// Actor derives only from the in-process entry point; never trust renderer-supplied actor data.
pub fn invoke(data:&Path,method:&str,p:Value)->R<Value>{invoke_from(data,method,p,ActorKind::Cli)}
pub fn invoke_from(data:&Path,method:&str,p:Value,actor:ActorKind)->R<Value>{
 if method=="scope.preview_volumes"{return preview_volumes(&p)}
 if matches!(method,"discovery.import_shallow"|"discovery.provisional_list"|"discovery.provisional_report"){
  if !matches!(actor,ActorKind::Cli){return Err(err("ERR_VALIDATION","本阶段暂定库入口仅限明确 CLI 调用。"))}
  return provisional_library::route(data,method,&p)
 }
 if method.starts_with("launch."){return runtime_gate::route(data,method,&p,actor)}
 if method=="rules.activation_preview"{return rule_config::preview(data,&p)}
 if method=="rules.set_enabled"{return rule_config::apply(data,&p)}
 if method=="rules.import_pack"{return rule_import::import(data,&p)}
 if method=="rules.import_preview"{return rule_import::preview(data,&p)}
 if method=="catalog.initialize"{initialize(data)?;return Ok(json!({"created":true,"schema_version":migration::CURRENT}))}
 if method=="catalog.upgrade"{if p!=json!({"confirm":true}){return Err(err("ERR_CONFIRM_REQUIRED","明确确认后才前向升级现有台账。"))}return migration::upgrade(data)}
 if method=="assets.manual_preview"{return manual_asset::preview(data,&p)}
 if method=="assets.create_manual"{return manual_asset::apply(data,&p)}
 if method=="assets.remove_preview"{return remove_catalog::preview(data,&p,actor)}
 if method=="assets.remove_from_catalog"{return remove_catalog::apply(data,&p,actor)}
 if method=="assets.remove_recent"{return remove_catalog::recent(data,&p)}
 if method=="assets.tag_view"{return asset_tags::view(data,&p)}
 if method=="assets.tag_preview"{return asset_tags::preview(data,&p)}
 if method=="assets.tag_apply"{return asset_tags::apply(data,&p)}
 if method=="assets.update"{return asset_edit::update(&mut connection(data,true)?,&p)}
 if matches!(method,"tasks.get"|"tasks.cancel"){
  scan_jobs::object(&p,&["task_id"])?;let id=scan_jobs::task_id(&p)?;
  let c=connection(data,false)?;let kind:String=c.query_row("SELECT task_type FROM tasks WHERE id=?",[id],|r|r.get(0)).optional()?.ok_or_else(||err("ERR_NOT_FOUND","任务不存在"))?;let trial=kind=="backup"&&user_output_backup::trial::is_trial(&c,id)?;drop(c);if trial{return if method=="tasks.get"{user_output_backup::trial::status(data,&p)}else{user_output_backup::trial::cancel(data,&p)}}
  return match (kind.as_str(),method){
   ("space_analyze","tasks.get")=>space_analysis::status(data,&p),("space_analyze","tasks.cancel")=>space_analysis::cancel(data,&p),
   ("backup","tasks.get")=>user_output_backup::status(data,&p),("backup","tasks.cancel")=>user_output_backup::cancel(data,&p),
   ("scan","tasks.get")=>scan_jobs::status(data,&p),("scan","tasks.cancel")=>scan_jobs::cancel(data,&p),
   _=>Err(err("ERR_VALIDATION","该任务类型尚不支持此控制"))
  }
 }
 if matches!(method,"space.prepare"|"space.analyze"){return space_analysis::prepare(data,&p)}
 if method=="space.user_backup_preview"{return user_output_backup::preview(data,&p,actor)}
 if method=="space.user_backup_apply"{return user_output_backup::apply(data,&p)}
 if method=="space.user_backup_discard"{return user_output_backup::discard(data,&p)}
 if method=="space.user_backup_run"{return user_output_backup::run(data,&p)}
 if method=="space.user_backup_active"{return user_output_backup::active_list(data,&p)}
 if method=="backup.project_files_list"{return user_output_backup::history_list(data,&p)}
 if method=="backup.project_trial_preview"{return user_output_backup::trial::preview(data,&p,actor)}
 if method=="backup.project_trial_apply"{return user_output_backup::trial::apply(data,&p)}
 if method=="backup.project_trial_discard"{return user_output_backup::trial::discard(data,&p)}
 if method=="backup.project_trial_run"{return user_output_backup::trial::run(data,&p)}
 if method=="backup.project_trial_recover"{return user_output_backup::trial::recover(data,&p)}
 if method=="backup.project_trial_list"{return user_output_backup::trial::list(data,&p)}
 if method=="backup.project_file_verify"{return user_output_backup::history_verify(data,&p)}
 if method=="space.user_backup_recover"{return user_output_backup::recover(data,&p)}
 if method=="space.recovery_sources"{return recovery_source::choices(data,&p)}
 if method=="space.recovery_verify"{return recovery_source::verify(data,&p)}
 if method=="space.cleanup_advice"{return cleanup_advice::advice(data,&p)}
 if method=="space.cleanup_volumes"{return cleanup_advice::volumes(data,&p)}
 if method=="space.protection_history"{return output_protection::history(data,&p)}
 if method=="space.protection_preview"{return output_protection::preview(data,&p)}
 if method=="space.protection_apply"{return output_protection::apply(data,&p)}
 if method=="space.protection_undo"{return output_protection::undo(data,&p)}
 if method=="space.active"{return space_analysis::active(data,&p)}
 if method=="space.recover"{return space_analysis::recover(data,&p)}
 if method=="space.run"{return space_analysis::run(data,&p)}
 if method=="space.status"{return space_analysis::status(data,&p)}
 if method=="space.cancel"{return space_analysis::cancel(data,&p)}
 if method=="assets.measure_size"{return size_ledger::measure(data,&p)}
 if method=="assets.size_status"{return size_ledger::status(data,&p)}
 if method=="views.list"{return size_ledger::views(data,&p)}
 if method=="views.save"{return size_ledger::save_view(data,&p)}
 if method=="roots.set_exclusions"{return root_exclusions::write(data,&p)}
 if method=="review.pin_targets"{return manual_pin::targets(data,&p)}
 if method=="review.pin_preview"{return manual_pin::preview(data,&p)}
 if method=="review.pin_apply"{return manual_pin::apply(data,&p)}
 if method=="roots.add"{return discovery::add_root(data,&p)}
 if method=="discovery.scan"{if matches!(actor,ActorKind::Gui){return Err(err("ERR_VALIDATION","桌面扫描必须先核对明确范围与修订号"))}return discovery::scan(data,&p)}
 if method=="discovery.prepare"{if matches!(actor,ActorKind::Gui)&&p["expected_revision"].as_i64().is_none_or(|v|v<1){return Err(err("ERR_VALIDATION","桌面扫描须确认所显示范围的修订号"))}return scan_jobs::prepare(data,&p)}
 if method=="discovery.run"{return scan_jobs::run(data,&p)}
 if method=="discovery.cancel"{return scan_jobs::cancel(data,&p)}
 if matches!(method,"discovery.step"|"discovery.continue"){return segmented_scan::step(data,&p)}
 if method=="discovery.retry_local"{return segmented_scan::retry_local(data,&p)}
 if method=="discovery.deepen"{return segmented_scan::deepen(data,&p)}
 if method=="discovery.scoped_preview"{return segmented_scan::scoped_preview(data,&p)}
 if method=="discovery.pending_segments"{return segmented_scan::pending(data,&p)}
 if method=="discovery.status"{return scan_jobs::status(data,&p)}
 if method=="review.classify_preview"{return bulk_kind::preview(data,&p)}
 if method=="review.classify_apply"{return bulk_kind::apply(data,&p)}
 if method=="review.classify_undo"{return bulk_kind::undo(data,&p)}
 if method=="review.preview"{return review::preview(data,&p)}
 if method=="scope.view"{return scope_routes::view(data,&p)}
 if method=="scope.save"{return scope_routes::save(data,&p)}
 if method=="scope.plan"{return scope_routes::plan(data,&p)}
 if method=="scope.add_folder"{return scope_routes::add_folder(data,&p)}
 if method=="review.apply"{return review::apply(data,&p)}
 if method=="rules.personal_advice_preview"{return component_ledger::advice_toggle_preview(data,&p)}
 if method=="rules.personal_advice_apply"{return component_ledger::advice_toggle(data,&p)}
 if method=="rules.personal_preview"{return component_ledger::draft_preview(data,&p)}
 if method=="rules.personal_save"{return component_ledger::draft_save(data,&p)}
 if method=="rules.personal_list"{return component_ledger::draft_list(data,&p)}
 if method=="rules.personal_simulate"{return component_ledger::draft_simulate(data,&p)}
 if method=="rules.personal_withdraw_preview"{return component_ledger::draft_withdraw_preview(data,&p)}
 if method=="rules.personal_withdraw"{return component_ledger::draft_withdraw(data,&p)}
 if method=="discovery.personal_advice"{return component_ledger::advice_read(data,&p)}
 if method=="discovery.learning_suggestions"{return component_ledger::learning_status(data,&p)}
 if method=="assets.component_choices"{return component_ledger::choices(data,&p)}
 if method=="discovery.cache_refs"{return cache_refs::status(data,&p)}
 if method=="assets.shared_dependency_choices"{return shared_dependency::choices(data,&p)}
 if method=="assets.parent_choices"{return assign_parent::choices(data,&p)}
 if method=="assets.relation_preview"&&p["action"]=="assign_parent"{return assign_parent::preview(data,&p,actor)}
 if method=="assets.adjust_relation"&&p["action"]=="assign_parent"{return assign_parent::apply(data,&p)}
 if method=="assets.adjust_relation"&&p.get("child_asset_id").is_some()&&p.get("confirm_token").is_some(){return Err(err("ERR_CONFIRM_REQUIRED","归入合集的确认不能用于其他操作。"))}
 if method=="assets.split_choices"{return asset_merge::split_choices(data,&p)}
 if method=="assets.relation_preview"&&p["action"]=="split_deployment"{return asset_merge::split_preview(data,&p,actor)}
 if method=="assets.adjust_relation"&&p["action"]=="split_deployment"{return asset_merge::split_apply(data,&p,actor)}
 if method=="assets.merge_choices"{return asset_merge::choices(data,&p)}
 if method=="assets.relation_preview"&&p["action"]=="merge_assets"{return asset_merge::preview(data,&p,actor)}
 if method=="assets.adjust_relation"&&p["action"]=="merge_assets"{return asset_merge::apply(data,&p,actor)}
 if method=="assets.relation_preview"{return if matches!(p["action"].as_str(),Some("mark_shared_dependency"|"remove_shared_dependency")){shared_dependency::preview(data,&p)}else{component_ledger::preview(data,&p)}}
 if method=="assets.adjust_relation"{return if matches!(p["action"].as_str(),Some("mark_shared_dependency"|"remove_shared_dependency")){shared_dependency::apply(data,&p)}else{component_ledger::apply(data,&p)}}
 if method=="suite.status"{return suite_ledger::status(data,&p)}
 if method=="suite.preview"{return suite_ledger::preview(data,&p)}
 if method=="suite.apply"{return suite_ledger::apply(data,&p)}
 if method=="archive.status"{return archive_ledger::status(data,&p)}
 if method=="archive.preview"{return archive_ledger::preview(data,&p)}
 if method=="archive.apply"{return archive_ledger::apply(data,&p)}
 if method=="product.status"{return product_ledger::status(data,&p)}
 if method=="product.manual_versions_preview"{return manual_versions::preview(data,&p)}
 if method=="product.manual_versions_apply"{return manual_versions::apply(data,&p)}
 if method=="product.preview"{return product_ledger::preview(data,&p)}
 if method=="product.apply"{return product_ledger::apply(data,&p)}
 if method=="git.scope"{return git_ledger::scope(data,&p)}
 if method=="git.inspect"{return git_ledger::inspect(data,&p)}
 if method=="git.workspace_preview"{return git_ledger::preview(data,&p)}
 if method=="git.workspace_apply"{return git_ledger::apply(data,&p)}
 if method=="resource.status"{return resource_ledger::status(data,&p)}
 if method=="resource.preview"{return resource_ledger::preview(data,&p)}
 if method=="resource.apply"{return resource_ledger::apply(data,&p)}
 if method=="resource.undo"{return resource_ledger::undo(data,&p)}
 if method=="java_runtime.config_probe"{return jpackage_ledger::config_probe(data,&p)}
 if method=="java_runtime.environment"{return jpackage_ledger::environment(data,&p)}
 if method=="java_runtime.status"{return jpackage_ledger::status(data,&p)}
 if method=="java_runtime.preview"{return jpackage_ledger::preview(data,&p)}
 if method=="java_runtime.apply"{return jpackage_ledger::apply(data,&p)}
 if method=="environment.status"{return environment_ledger::status(data,&p)}
 if method=="environment.preview"{return environment_ledger::preview(data,&p)}
 if method=="environment.apply"{return environment_ledger::apply(data,&p)}
 if method=="environment.undo"{return environment_ledger::undo(data,&p)}
 if method=="review.undo_batch"{return review::undo(data,&p)}
 if method.starts_with("backup.")||method.starts_with("journal."){return recovery::dispatch(data,method,&p,actor)}
 let c=connection(data,false)?;
 match method{
 "system.health"=>{let check:String=c.pragma_query_value(None,"quick_check",|r|r.get(0))?;if check!="ok"{return Err(err("ERR_DB_INCOMPATIBLE","台账完整性检查未通过"))}
 let version=migration::validate_header(&c)?;
 Ok(json!({"schema_version":version,"target_schema_version":migration::CURRENT,"migration_pending":version<migration::CURRENT,"quick_check":"ok","global_revision":c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get::<_,i64>(0))?,"native":true}))},
 "assets.get"=>{let id=p["id"].as_str().or_else(||p["asset_id"].as_str()).ok_or_else(||err("ERR_VALIDATION","缺少资产编号"))?;
 library_locations::attach(&c,data,id,asset_edit::get(&c,id)?)},
 "assets.search"=>pandian_m1_library_query::search(&c,&p).map_err(|e|{let code=match e.as_str(){"ERR_LIBRARY_SIZE_SOURCE_UNAVAILABLE"=>"ERR_LIBRARY_SIZE_SOURCE_UNAVAILABLE","ERR_LIBRARY_STORAGE"|"ERR_DB_INCOMPATIBLE"=>"ERR_DB_INCOMPATIBLE",_=>"ERR_VALIDATION"};err(code,&e)}),
 "assets.locate"=>locate::locate(&c,&p),
 "assets.browse_locations"=>registered_browse::browse(&c,&p),
 "rules.list"=>rule_import::list(&c,&p),
 "rules.simulate"=>rule_simulation::run(data,&c,&p),
 "roots.exclusions"=>root_exclusions::read(&c,&p),
 "roots.list"=>discovery::roots(&c,&p),
 "discovery.observations_join_local" if matches!(actor,ActorKind::Cli)=>discovery::join_observations_local(&c,&p),
 "discovery.entry_leads"|"discovery.review_questions"|"discovery.question_validate"|"discovery.observations"|"discovery.exclusions"|"discovery.overview"|"discovery.environments"|"discovery.relations"|"discovery.list"|"discovery.selection_preview"=>discovery::query(&c,method,&p),
 _=>Err(err("ERR_VALIDATION","尚未实现此操作；不会执行。"))}
}
#[allow(dead_code)]
fn search(c:&Connection,p:&Value)->R<Value>{
 let obj=p.as_object().ok_or_else(||err("ERR_VALIDATION","请求应为对象"))?;
 for (k,v) in obj{if !["query","kinds","volumes","tags","page","page_size","favorites_only","verified_purpose"].contains(&k.as_str())&&!v.is_null(){return Err(err("ERR_VALIDATION","暂不支持此筛选参数"))}}
 let page=p.get("page").map_or(Some(1),|v|v.as_i64()).unwrap_or(0);let size=p.get("page_size").map_or(Some(25),|v|v.as_i64()).unwrap_or(0);
 if page<1||page>1_000_000_000||!(1..=100).contains(&size){return Err(err("ERR_VALIDATION","页码或每页条数不合法"))}
 let query=p.get("query").map_or(Some(""),|v|v.as_str()).ok_or_else(||err("ERR_VALIDATION","关键词无效"))?;
 let mut bound=vec![query.to_owned()]; let mut wh=String::from(" WHERE a.archive_status='active' AND NOT EXISTS (SELECT 1 FROM asset_relations r WHERE r.target_asset_id=a.id AND r.relation_type IN ('parent_child','bundled_component')) AND (instr(lower(a.display_name),lower(?1))>0 OR instr(lower(a.primary_purpose),lower(?1))>0)");
 for (k,field) in [("kinds","a.kind"),("tags","(SELECT value FROM json_each(a.tags_json) WHERE value IN (@V@) LIMIT 1)"),("volumes","(SELECT volume_id FROM deployments WHERE asset_id=a.id AND volume_id IN (@V@) LIMIT 1)")] {
  if let Some(v)=p.get(k){let a=v.as_array().ok_or_else(||err("ERR_VALIDATION","筛选值应为数组"))?;if a.len()>100{return Err(err("ERR_VALIDATION","筛选项过多"))}if a.is_empty(){continue}let mut refs=Vec::new();for item in a{bound.push(item.as_str().ok_or_else(||err("ERR_VALIDATION","筛选项类型无效"))?.into());refs.push(format!("?{}",bound.len()))}let list=refs.join(",");if field.contains("@V@"){wh.push_str(&format!(" AND {} IS NOT NULL",field.replace("@V@",&list)))}else{wh.push_str(&format!(" AND {field} IN ({list})"))}}
 }
 for(k,clause)in[("favorites_only","a.is_favorite=1"),("verified_purpose","a.purpose_source='user_confirmed'")]{if let Some(v)=p.get(k){if v.as_bool().ok_or_else(||err("ERR_VALIDATION","筛选标志应为布尔值"))?{wh.push_str(&format!(" AND {clause}"))}}}
 let total:i64=c.query_row(&format!("SELECT count(*) FROM assets a{wh}"),rusqlite::params_from_iter(&bound),|r|r.get(0))?;
 let mut st=c.prepare(&format!("SELECT a.id,a.display_name,a.kind FROM assets a{wh} ORDER BY a.display_name,a.id LIMIT {size} OFFSET {}",(page-1)*size))?;
 let items=st.query_map(rusqlite::params_from_iter(&bound),|r|Ok(json!({"id":r.get::<_,String>(0)?,"display_name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(json!({"total_assets":total,"items":items,"page":page,"page_size":size}))
}
/// Internal testable boundary, not exposed over RPC: desktop must supply re-observed canonical target state.
pub fn issue(dir:&Path,op:&str,actor:&str,target:&Value)->R<String>{
 issue_with_plan(dir,op,actor,target,&json!({}))
}
fn issue_with_plan(dir:&Path,op:&str,actor:&str,target:&Value,plan:&Value)->R<String>{
 let mut c=connection(dir,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let rev:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let mut b=[0u8;32];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;
 let token=b.iter().map(|v|format!("{v:02x}")).collect::<String>();let hash=|v:&str|format!("{:x}",Sha256::digest(v.as_bytes()));
 t.execute("INSERT INTO confirm_tokens(token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,created_at) VALUES(?,?,?,?,?,?,?,datetime('now','+900 seconds'),datetime('now'))",params![hash(&token),op,actor,std::process::id(),hash(&json!([op,target]).to_string()),rev,plan.to_string()])?;t.commit()?;Ok(token)
}
pub fn consume<F>(dir:&Path,op:&str,token:&str,reobserved:&Value,apply:F)->R<()> where F:FnOnce(&rusqlite::Transaction<'_>)->rusqlite::Result<()>{
 let mut c=connection(dir,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let h=format!("{:x}",Sha256::digest(token.as_bytes()));
 if t.execute("UPDATE confirm_tokens SET consumed_at=datetime('now') WHERE token_hash=?1 AND operation_type=?2 AND consumed_at IS NULL AND expires_at>datetime('now')",params![h,op])?!=1{return Err(err("ERR_CONFIRM_REQUIRED","需要新的确认令牌"))}
 let (expected,old,now):(String,i64,i64)=t.query_row("SELECT payload_hash,preview_revision,global_revision FROM confirm_tokens,catalog_meta WHERE token_hash=? AND catalog_meta.id=1",[h],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
 if old!=now||expected!=format!("{:x}",Sha256::digest(json!([op,reobserved]).to_string().as_bytes())){return Err(err("ERR_STALE_REVISION","预览后目标或台账已变化"))}
 if now==i64::MAX{return Err(err("ERR_DB_INCOMPATIBLE","台账修订号越界"))}
 apply(&t)?;t.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=datetime('now') WHERE id=1",[])?;t.commit()?;Ok(())
}
/// Dedicated read-only online backup: refuses existing file, verifies snapshot, then records it.
/// This is not a file backup or a restore operation.
pub fn restore_point(dir:&Path)->R<String>{catalog_snapshot(dir,false)}
fn catalog_snapshot(dir:&Path,publish_in_catalog:bool)->R<String>{
 let mut c=connection(dir,true)?;
 let mut bytes=[0u8;16];getrandom::getrandom(&mut bytes).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;
 let id=bytes.iter().map(|v|format!("{v:02x}")).collect::<String>();
 let d=dir.join("restore-points"); if link_like(&d){return Err(err("ERR_IO_PERMISSION","备份位置不能为链接"))}
 if !d.exists(){fs::create_dir(&d).map_err(|_|err("ERR_IO_PERMISSION","不能创建还原点目录"))?}
 let f=d.join(format!("{id}.sqlite3"));fs::OpenOptions::new().write(true).create_new(true).open(&f).map_err(|_|err("ERR_IO_PERMISSION","不能创建独立快照"))?;
 let mut dst=Connection::open_with_flags(&f,OpenFlags::SQLITE_OPEN_READ_WRITE)?;
 rusqlite::backup::Backup::new(&c,&mut dst)?.run_to_completion(64,Duration::from_millis(5),None)?;
 let result:String=dst.pragma_query_value(None,"quick_check",|r|r.get(0))?;if result!="ok"{return Err(err("ERR_DB_INCOMPATIBLE","备份校验失败"))}
 let snapshot_revision:i64=dst.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;drop(dst);
 let identity=recovery::source_identity(&f)?;let (n,digest,_)=recovery::digest_bound(&f,None,Some(&identity))?;if identity!=recovery::source_identity(&f)?{return Err(err("ERR_STALE_REVISION","快照在封存期间变化"))}
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 t.execute("INSERT INTO restore_points VALUES(?,'manual_snapshot',?,datetime('now'))",params![id,f.to_string_lossy()])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'snapshot',?,1,'completed',?,datetime('now'),datetime('now'))",params![id,id,json!({"bytes":n,"sha256":digest,"identity":identity}).to_string()])?;
 if publish_in_catalog {t.execute("INSERT INTO backup_records(id,backup_scope,target_path,size_bytes,manifest_json,trial_restore_ok,created_at) VALUES(?,'catalog',?,?,?,0,datetime('now'))",params![id,f.to_string_lossy(),n,json!({"sha256":digest,"identity":identity,"scope":"catalog","format":"sqlite","managed_snapshot":true,"catalog_revision":snapshot_revision}).to_string()])?;}
 t.commit()?;Ok(id)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn cold_read_and_future_version(){let temp=tempfile::tempdir().unwrap();let d=temp.path();
 assert_eq!(invoke(d,"system.health",json!({})).unwrap_err().code,"ERR_NOT_FOUND");assert_eq!(fs::read_dir(d).unwrap().count(),0);
 initialize(d).unwrap();assert!(initialize(d).is_err());assert_eq!(invoke(d,"system.health",json!({})).unwrap()["quick_check"],"ok");
 let c=connection(d,true).unwrap();c.pragma_update(None,"user_version",99).unwrap();drop(c);assert_eq!(invoke(d,"system.health",json!({})).unwrap_err().code,"ERR_DB_INCOMPATIBLE");}
 #[test]fn token_lifecycle(){let temp=tempfile::tempdir().unwrap();let d=temp.path();initialize(d).unwrap();
 let a=json!({"ids":["1"],"file_id":98,"mode":"preview"});let tk=issue(d,"restore","gui",&a).unwrap();assert_eq!(tk.len(),64);
 assert_eq!(consume(d,"cleanup",&tk,&a,|_|Ok(())).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
 assert_eq!(consume(d,"restore",&tk,&json!({"file_id":99}),|_|Ok(())).unwrap_err().code,"ERR_STALE_REVISION");
 consume(d,"restore",&tk,&a,|_|Ok(())).unwrap();assert_eq!(consume(d,"restore",&tk,&a,|_|Ok(())).unwrap_err().code,"ERR_CONFIRM_REQUIRED");
 let tt=issue(d,"restore","cli",&a).unwrap();connection(d,true).unwrap().execute("UPDATE confirm_tokens SET expires_at=datetime('now','-1 second')",[]).unwrap();
 assert_eq!(consume(d,"restore",&tt,&a,|_|Ok(())).unwrap_err().code,"ERR_CONFIRM_REQUIRED");}
 #[test]fn snapshot_contains_real_data(){let temp=tempfile::tempdir().unwrap();let d=temp.path(); initialize(d).unwrap();
 let id=restore_point(d).unwrap();let backup=Connection::open_with_flags(d.join("restore-points").join(format!("{id}.sqlite3")),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
 assert_eq!(backup.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get::<_,i64>(0)).unwrap(),1);
 assert_eq!(connection(d,false).unwrap().query_row("SELECT count(*) FROM operation_journal WHERE status='completed'",[],|r|r.get::<_,i64>(0)).unwrap(),1);}
}

mod shallow_archive_files;

mod shallow_obsidian;
mod shallow_ai_bundle;
mod conda_base;

//! Narrow, in-process JSON-RPC bridge, usable in tests without a WebView.
//! There is no listener, HTTP transport, dynamic method dispatch or filesystem
//! access selected by the renderer.
pub mod navigation;
pub mod normal_entry;
pub mod volume_preview_host;
pub mod qualification_projects;
pub mod simple_inventory;
pub mod ordinary_close;

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    jsonrpc: String,
    id: Value,
    method: String,
    #[serde(default = "empty")]
    params: Value,
}
fn empty() -> Value { json!({}) }

fn rpc_code(code: &str) -> i32 {
    match code {
        "ERR_VALIDATION" => -32602,
        "ERR_NOT_FOUND" => -32004,
        "ERR_SCAN_CANCELED" => -32016,
        "ERR_STALE_REVISION" | "ERR_DEPENDENCY_IDENTITY_CHANGED" | "ERR_DEPENDENCY_CONFLICT" => -32009,
        "ERR_DEPENDENCY_SCOPE_UNKNOWN" | "ERR_LOCATION_UNAVAILABLE" | "ERR_WORKING_DIRECTORY" => -32013,
        "ERR_CONFIRM_REQUIRED" => -32010,
        "ERR_ENTRY_LOCKED_REVIEW" => -32011,
        "ERR_PORT_CONFLICT" => -32012,
        "ERR_IO_PERMISSION" => -32013,
        "ERR_AUTH_DENIED" => -32014,
        "ERR_DB_INCOMPATIBLE" => -32015,
        _ => -32603,
    }
}

fn fault(id: Value, code: i32, kind: &str, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message,"data":{"internal_code":kind}}})
}

fn valid_id(v: &Value) -> bool {
    v.as_u64().is_some() || v.as_i64().is_some() || v.as_str().is_some_and(|s| !s.is_empty()&&s.len()<=128)
}

/// Only this exact method is routed before the host's catalogue claim.
pub fn is_volume_preview_request(raw: &Value) -> bool {
    raw.get("method").and_then(Value::as_str) == Some("scope.preview_volumes")
}

/// No catalogue path is accepted or available to this narrowly scoped bridge.
pub fn dispatch_volume_preview(raw: Value) -> Value {
    let id = raw.get("id").filter(|v| valid_id(v)).cloned().unwrap_or(Value::Null);
    if !is_volume_preview_request(&raw) {
        return fault(id, -32601, "ERR_VALIDATION", "未知只读预览方法。");
    }
    // Unlike legacy calls, this new contract requires an explicit empty object.
    let params_valid = raw.get("params") == Some(&json!({}));
    let req: Request = match serde_json::from_value::<Request>(raw) {
        Ok(r) if r.jsonrpc == "2.0" && valid_id(&r.id) => r,
        _ => return fault(id, -32600, "ERR_VALIDATION", "请求不是有效 JSON-RPC 信封。"),
    };
    if !params_valid {
        return fault(req.id, -32602, "ERR_VALIDATION", "盘符预览不接受参数。");
    }
    match lpm_core::preview_volumes(&req.params) {
        Ok(data) => json!({"jsonrpc":"2.0","id":req.id,"result":data}),
        Err(err) => fault(req.id, rpc_code(err.code), err.code, &err.message),
    }
}

pub fn dispatch(data_dir: &Path, raw: Value) -> Value {
    dispatch_with_preview(data_dir,raw,false)
}
/// preview creation is controlled by shell configuration, not renderer parameters.
pub fn dispatch_with_preview(data_dir: &Path, raw: Value, own_preview: bool) -> Value {
    if is_volume_preview_request(&raw) {
        return dispatch_volume_preview(raw);
    }
    let id=raw.get("id").filter(|v| valid_id(v)).cloned().unwrap_or(Value::Null);
    let req: Request=match serde_json::from_value(raw) {
        Ok(r)=>r,
        Err(_)=>return fault(id,-32600,"ERR_VALIDATION","请求不是有效 JSON-RPC 信封。"),
    };
    if req.jsonrpc!="2.0" || !valid_id(&req.id) {
        return fault(id,-32600,"ERR_VALIDATION","JSON-RPC 版本或请求编号无效。");
    }
    // Native command scope: renderer cannot call arbitrary core operations or
    // choose a path. Initialization is an explicit, separately confirmed action.
    let args=match req.params.as_object() {
        Some(v)=>v,
        None=>return fault(id,-32602,"ERR_VALIDATION","参数必须为对象。"),
    };
    let permitted: &[&str]=match req.method.as_str() {
        "system.health" => &[],
        "roots.exclusions" => &["root_id"],
        "roots.set_exclusions" => &["root_id","paths","expected_revision","confirm"],
        "assets.component_choices" => &["scan_id","relative_path"],
        "discovery.cache_refs" => &["scopes","expected_revision","include_local_labels"],
        "assets.shared_dependency_choices" => &["asset_id","query","page"],
        "assets.remove_preview" => &["asset_ids","expected_revision"],
        "assets.remove_from_catalog" => &["asset_ids","expected_revision","confirm_token","confirm"],
        "assets.remove_recent" => &[],
        "assets.parent_choices" => &["child_asset_id","page"],
        "assets.merge_choices" | "assets.split_choices" => &["source_asset_id"],
        "assets.relation_preview" => &["action","scan_id","relative_path","parent_asset_id","child_asset_id","parent_deployment_id","relation_id","source","target","expected_revision","cache_proposal","source_asset_id","target_asset_id","preferred_deployment_id","deployment_id","new_name","metadata_policy","remaining_preferred_deployment_id"],
        "assets.adjust_relation" => &["action","scan_id","relative_path","parent_asset_id","child_asset_id","parent_deployment_id","relation_id","source","target","expected_revision","digest","confirm","cache_proposal","source_asset_id","target_asset_id","preferred_deployment_id","confirm_token","deployment_id","new_name","metadata_policy","remaining_preferred_deployment_id"],
        "assets.manual_preview" => &["display_name","kind","delivery_form","root_path","entrypoint"],
        "assets.create_manual" => &["display_name","kind","delivery_form","root_path","entrypoint","expected_revision","digest","confirm"],
        "suite.status" => &["root_id","session_id","include_local_labels"],
        "suite.preview" => &["root_id","session_id","relative_path","expected_revision"],
        "suite.apply" => &["root_id","session_id","relative_path","expected_revision","digest","confirm"],
        "archive.status" => &["root_id","session_id","include_local_labels"],
        "archive.preview" => &["root_id","session_id","expected_revision"],
        "archive.apply" => &["root_id","session_id","expected_revision","digest","confirm"],
        "product.status" => &["root_id","session_id","include_local_labels"],
        "product.manual_versions_preview" => &["root_id","session_id","display_name","entry_paths","preferred_path","expected_revision"],
        "product.manual_versions_apply" => &["root_id","session_id","display_name","entry_paths","preferred_path","expected_revision","digest","confirm"],
        "product.preview" => &["root_id","session_id","group_versions","preferred_paths","expected_revision"],
        "product.apply" => &["root_id","session_id","group_versions","preferred_paths","expected_revision","digest","confirm"],
        "git.scope" => &["root_id","session_id","include_local_labels"],
        "git.inspect" => &["deployment_id"],
        "git.workspace_preview" => &["root_id","session_id","action","merge_same_origin","expected_revision"],
        "git.workspace_apply" => &["root_id","session_id","action","merge_same_origin","expected_revision","digest","confirm"],
        "resource.status" => &["root_id","session_id","include_local_labels"],
        "resource.preview" => &["root_id","session_id","expected_revision"],
        "resource.apply" => &["root_id","session_id","expected_revision","digest","confirm"],
        "resource.undo" => &["batch_id","expected_revision","confirm"],
        "java_runtime.config_probe" => &["root_id","session_id","proposal_id","launcher_path","expected_revision","include_local_labels","confirm_read_runtime_field"],
        "java_runtime.environment" => &["environment_id","include_local_labels"],
        "java_runtime.status" => &["root_id","session_id","include_local_labels"],
        "java_runtime.preview" => &["action","root_id","session_id","proposal_id","asset_id","deployment_id","entrypoint_id","expected_revision","relation_id"],
        "java_runtime.apply" => &["action","root_id","session_id","proposal_id","asset_id","deployment_id","entrypoint_id","expected_revision","relation_id","digest","confirm"],
        "environment.status" => &["root_id","session_id","include_local_labels"],
        "environment.preview" => &["root_id","session_id","location_ref","expected_revision"],
        "environment.apply" => &["root_id","session_id","location_ref","expected_revision","digest","confirm"],
        "environment.undo" => &["batch_id","expected_revision","confirm"],
        "review.pin_targets" => &["scan_id","query","page","include_local_labels"],
        "review.pin_preview" => &["scan_id","candidate_id","kind","independent","expected_revision"],
        "review.pin_apply" => &["scan_id","candidate_id","kind","independent","expected_revision","digest","confirm"],
        "discovery.personal_advice" => &["root_id","session_id","expected_revision","include_local_labels"],
        "discovery.learning_suggestions" => &["root_id","session_id","expected_revision","include_local_labels"],
        "discovery.entry_leads" => &["root_id","session_id","expected_revision","relative_folder","page","page_size","include_local_labels"],
        "discovery.review_questions" => &["root_id","session_id","expected_revision","page","page_size","include_local_labels"],
        "discovery.question_validate" => &["root_id","session_id","expected_revision","question_id","receipt_digest","include_local_labels"],
        "discovery.observations" => &["root_id","session_id","page","page_size"],
        "discovery.exclusions" => &["root_id","session_id","page","page_size","include_local_labels"],
        "roots.list" => &[],
        "scope.view"|"scope.plan" => &[],
        "scope.save" => &["expected_revision","expected_catalog_revision","selected"],
        "discovery.prepare" => &["root_ids","confirm","windows_installation_evidence","windows_start_menu","root_budgets","batch_max_entries","segmented","revalidation_max_ms","expected_revision","single_root"],
        "discovery.pending_segments" => &[],
        "review.classify_preview" => &["selection","kind"],
        "review.classify_apply" => &["selection","kind","digest","confirm"],
        "review.classify_undo" => &["batch_id","expected_revision","confirm"],
        "review.preview" => &["selection","action"],
        "review.apply" => &["selection","action","digest","confirm"],
        "review.undo_batch" => &["batch_id","expected_revision","confirm"],
        "discovery.deepen" => &["task_id","effective_depth"],
        "discovery.run"|"discovery.cancel"|"discovery.status"|"discovery.retry_local"|"discovery.scoped_preview"|"discovery.step"|"discovery.continue" => &["task_id"],
        "discovery.environments" => &["root_id","session_id","page","page_size","include_local_labels"],
        "discovery.relations" => &["root_id","session_id","page","page_size","location_ref","include_local_labels"],
        "discovery.overview" => &["root_id","session_id","page","page_size"],
        "discovery.list" => &["root_id","session_id","page","page_size","filter","expected_revision","sort"],
        "discovery.selection_preview" => &["root_id","session_id","filter","expected_revision","sort","exclude_ids","include_ids","recommended_union","manual_across_filter"],
        "launch.entries"|"launch.instances"|"launch.reconcile" => &[],
        "launch.groups_list"|"launch.group_choices" => &["page"],
        "launch.group_get" => &["group_id"],
        "launch.group_plan" => &["group_id","expected_revision"],
        "launch.group_preview" => &["action","group_id","name","description","steps","expected_revision"],
        "launch.group_apply" => &["action","group_id","name","description","steps","expected_revision","digest","confirm"],
        "launch.start_group" => &["group_id","expected_revision","digest","confirm"],
        "launch.review_preview" => &["entrypoint_id","expected_revision","environment_id","interpreter_path","working_dir","args","exit_policy","port_binding"],
        "launch.review_apply" => &["entrypoint_id","expected_revision","environment_id","interpreter_path","working_dir","args","exit_policy","port_binding","digest","confirm"],
        "launch.preflight" => &["entrypoint_id"],
        "launch.start_preview" => &["entrypoint_id","expected_revision","override_port"],
        "launch.port_permanent_preview" => &["entrypoint_id","expected_revision","new_port"],
        "launch.port_permanent_apply" => &["entrypoint_id","expected_revision","new_port","digest","confirm"],
        "launch.port_undo_preview" => &["entrypoint_id","expected_revision","journal_id"],
        "launch.port_undo_apply" => &["entrypoint_id","expected_revision","journal_id","digest","confirm"],
        "launch.start_entrypoint" => &["entrypoint_id","expected_revision","digest","confirm","wait","override_port"],
        "rules.personal_advice_preview" => &["id","root_id","session_id","expected_revision","enabled"],
        "rules.personal_advice_apply" => &["id","root_id","session_id","expected_revision","enabled","digest","confirm"],
        "rules.personal_list" => &[],
        "rules.personal_preview" => &["root_id","session_id","suggestion_id","expected_revision"],
        "rules.personal_save" => &["root_id","session_id","suggestion_id","expected_revision","digest","confirm"],
        "rules.personal_simulate" => &["id","root_id","session_id","expected_revision"],
        "rules.personal_withdraw_preview" => &["id","expected_revision"],
        "rules.personal_withdraw" => &["id","expected_revision","digest","confirm"],
        "rules.list" => &[],
        "rules.activation_preview" => &["id","enabled"],
        "rules.set_enabled" => &["id","enabled","expected_revision","digest","confirm"],
        "rules.import_preview" => &["yaml_content"],
        "rules.import_pack" => &["yaml_content","expected_revision","digest","confirm"],
        "rules.simulate" => &["pack_yaml","target_root_ids"],
        "catalog.initialize" => &["confirm"],
        "assets.tag_view" => &["tag","query","include_archived","page","page_size","group_page","expected_revision"],
        "assets.tag_preview" => &["assets","tag","operation","expected_revision"],
        "assets.tag_apply" => &["assets","tag","operation","expected_revision","digest","confirm"],
        "assets.browse_locations" => &["directory","unlocated","include_archived","page","page_size","directory_page","expected_revision"],
        "assets.search" => &["query","kinds","volumes","tags","favorites_only","verified_purpose","page","page_size","purpose","delivery_forms","health_statuses","archive_status","idle_days","usage_status","saved_view_id","min_size_bytes","max_size_bytes"],
        "space.user_backup_preview" => &["task_id","expected_revision","inventory_digest","path","target_parent","target_name","confirm_read"],
        "space.user_backup_apply" | "space.user_backup_discard" => &["confirm_token"],
        "space.user_backup_run" => &["task_id"],
        "space.user_backup_active" => &[],
        "space.user_backup_recover" => &["task_id","confirm"],
        "space.recovery_sources" => &["task_id","expected_revision"],
        "space.recovery_verify" => &["task_id","expected_revision","inventory_digest","path","source_resource_id","confirm_read"],
        "space.cleanup_volumes" => &[],
        "space.cleanup_advice" => &["target_volume_id","mode","quarantine_volume_id","targets","expected_revision"],
        "space.protection_history" => &["deployment_id"],
        "space.protection_preview" => &["task_id","paths","inventory_digest","expected_revision"],
        "space.protection_apply" => &["task_id","paths","inventory_digest","expected_revision","digest","confirm"],
        "space.protection_undo" => &["batch_id","expected_revision","confirm"],
        "space.active" => &[],
        "space.recover" => &["task_id","confirm"],
        "space.prepare"|"space.analyze" => &["deployment_id","expected_path","expected_revision","confirm","file_query","file_page","file_page_size"],
        "space.run"|"space.status"|"space.cancel"|"tasks.get"|"tasks.cancel" => &["task_id"],
        "assets.size_status" => &["asset_id"],
        "assets.measure_size" => &["asset_id","confirm","expected_revision"],
        "views.list" => &[],
        "views.save" => &["view_id","name","filter","expected_revision","confirm"],
        "assets.get" => &["asset_id"],
        "assets.update" => &["asset_id","expected_revision","patch"],
        "backup.project_files_list" => &["offset"],
        "backup.project_file_verify" => &["backup_id","receipt_digest","confirm_read"],
        "backup.project_trial_preview" => &["backup_id","receipt_digest","target_parent","target_name","expected_revision","confirm_read"],
        "backup.project_trial_apply" | "backup.project_trial_discard" => &["confirm_token"],
        "backup.project_trial_run" => &["task_id"],
        "backup.project_trial_recover" => &["task_id","confirm"],
        "backup.project_trial_list" => &[],
        "backup.create" => &["scope"],
        "backup.preview_restore" => &["backup_id","mode"],
        "backup.execute_restore" => &["confirm_token"],
        _=>return fault(id,-32601,"ERR_AUTH_DENIED","M0 没有开放这个桌面方法。"),
    };
    if args.keys().any(|k| !permitted.contains(&k.as_str())) {
        return fault(id,-32602,"ERR_VALIDATION","存在未开放的参数。");
    }
    if req.method=="scope.save"&&args.get("expected_catalog_revision").and_then(Value::as_i64).is_none_or(|v|v<1){return fault(id,-32602,"ERR_VALIDATION","保存桌面扫描范围需要实际台账修订号。")}
    if req.method=="catalog.initialize" && args.get("confirm")!=Some(&Value::Bool(true)) {
        return fault(id,-32010,"ERR_CONFIRM_REQUIRED","首次建立独立 M0 台账须明确确认。");
    }
    let protocol_id=|field:&str,length:usize| args.get(field).and_then(Value::as_str).is_some_and(
        |value|value.len()==length&&value.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)));
    match req.method.as_str() {
        "backup.project_file_verify" | "backup.project_trial_preview" if args.get("confirm_read")!=Some(&Value::Bool(true)) =>
            return fault(id,-32010,"ERR_CONFIRM_REQUIRED","须明确同意读取本次选择的正式备份副本。"),
        "backup.project_file_verify" | "backup.project_trial_preview" if !protocol_id("backup_id",32)||!protocol_id("receipt_digest",64) =>
            return fault(id,-32602,"ERR_VALIDATION","须选择有效备份编号及实际历史收据。"),
        "backup.project_trial_apply" | "backup.project_trial_discard" if !protocol_id("confirm_token",64) =>
            return fault(id,-32010,"ERR_CONFIRM_REQUIRED","须提供本次独立试恢复确认令牌。"),
        "backup.project_trial_recover" if args.get("confirm")!=Some(&Value::Bool(true)) =>
            return fault(id,-32010,"ERR_CONFIRM_REQUIRED","须明确只标未知结果，不重试或终止进程。"),
        "backup.project_trial_run" | "backup.project_trial_recover" if !protocol_id("task_id",32) =>
            return fault(id,-32602,"ERR_VALIDATION","须提供实际文件试恢复任务编号。"),
        "backup.create" if args.get("scope").and_then(Value::as_str)!=Some("catalog") =>
            return fault(id,-32602,"ERR_VALIDATION","只允许创建当前台账的独立快照。"),
        "backup.preview_restore" if args.get("mode").and_then(Value::as_str)!=Some("isolated_trial") || !protocol_id("backup_id",32) =>
            return fault(id,-32602,"ERR_VALIDATION","只允许当前台账已有快照的隔离试恢复。"),
        "backup.execute_restore" if !protocol_id("confirm_token",64) =>
            return fault(id,-32010,"ERR_CONFIRM_REQUIRED","先预览，并明确确认后再试恢复。"),
        _=>{},
    };
    if req.method=="catalog.initialize" && own_preview && !data_dir.exists() {
        // Only the dedicated app-owned preview can be created here.
        // A caller-provided LPM_DATA_DIR must already exist and be empty.
        if let Err(_) = create_preview(data_dir) {
            return fault(id,-32013,"ERR_IO_PERMISSION","无法安全建立独立预览目录。");
        }
    }
    let params=if req.method=="catalog.initialize" {json!({})} else {req.params};
    match lpm_core::invoke_from(data_dir,&req.method,params,lpm_core::ActorKind::Gui) {
        Ok(data)=>json!({"jsonrpc":"2.0","id":id,"result":data}),
        Err(err)=>fault(id,rpc_code(err.code),err.code,&err.message),
    }
}

pub fn create_preview(path:&Path)->std::io::Result<()> {
    create_owned_directory(path,"m0-catalog")
}

/// Only the already layout-validated WebView cache, not the catalogue.
pub fn create_webview_profile(path:&Path)->std::io::Result<()> {
    create_owned_directory(path,"webview2")
}

fn create_owned_directory(path:&Path,basename:&str)->std::io::Result<()> {
    use std::io::{Error,ErrorKind};
    if !path.is_absolute()||path.file_name().and_then(|s|s.to_str())!=Some(basename) {
        return Err(Error::new(ErrorKind::InvalidInput,"invalid preview directory"));
    }
    for ancestor in path.ancestors() {
        match std::fs::symlink_metadata(ancestor) {
            Ok(meta)=>{
                let linked=meta.file_type().is_symlink();
                #[cfg(windows)] let linked={use std::os::windows::fs::MetadataExt;linked||meta.file_attributes()&0x400!=0};
                if linked||!meta.is_dir(){return Err(Error::new(ErrorKind::PermissionDenied,"linked preview ancestor"))}
            },
            Err(e) if e.kind()==ErrorKind::NotFound=>{},
            Err(e)=>return Err(e),
        }
    }
    std::fs::create_dir_all(path)
}

pub fn is_confirmed_initializer(raw:&Value)->bool {
    serde_json::from_value::<Request>(raw.clone()).ok().is_some_and(|req|
        req.jsonrpc=="2.0" && valid_id(&req.id) && req.method=="catalog.initialize"
        && req.params.as_object().is_some_and(|p|p.len()==1 && p.get("confirm")==Some(&Value::Bool(true))))
}

pub fn selected_data_dir(env: Option<&std::ffi::OsStr>, app_data: PathBuf) -> Result<PathBuf,&'static str> {
    if let Some(raw)=env {
        let path=PathBuf::from(raw);
        if !path.is_absolute() {return Err("LPM_DATA_DIR 必须为显式绝对路径。")}
        Ok(path)
    } else {
        Ok(app_data.join("m0-catalog"))
    }
}

/// Resolve nearest existing physical ancestor, refusing symlink/reparse ancestors.
fn layout_path(path:&Path)->Result<std::path::PathBuf,&'static str>{
 layout_path_on(path,false)
}
#[cfg(any(windows,test))]
fn local_data_drive_type(kind:u32,allow_removable:bool)->bool{kind==3||(allow_removable&&kind==2)}
fn layout_path_on(path:&Path,_allow_removable:bool)->Result<std::path::PathBuf,&'static str>{
 use std::path::Component;
 if !path.is_absolute()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("数据目录必须为明确本机绝对路径")}
 #[cfg(windows)] {use std::path::Prefix;
  
  let Some(Component::Prefix(p))=path.components().next()else{return Err("不支持网络、设备或数据流路径")};
  let Prefix::Disk(d)=p.kind()else{return Err("不支持网络、设备或数据流路径")};
  if path.to_str().is_none_or(|s|s.get(2..).is_none_or(|p|p.contains(':'))){return Err("不支持网络、设备或数据流路径")}
  #[link(name="kernel32")]
  unsafe extern "system" {fn GetDriveTypeW(root:*const u16)->u32;fn QueryDosDeviceW(device:*const u16,target:*mut u16,n:u32)->u32;}
  let root=[d as u16,58,92,0];let dos=[d as u16,58,0];let mut dest=[0u16;2048];
  let kind=unsafe{GetDriveTypeW(root.as_ptr())};
  let local=local_data_drive_type(kind,_allow_removable);
  if !local||unsafe{QueryDosDeviceW(dos.as_ptr(),dest.as_mut_ptr(),dest.len() as u32)}==0||!dest.starts_with(&"\\Device\\".encode_utf16().collect::<Vec<_>>()){
   return Err(if _allow_removable{"正常入口只使用可用的本机固定盘或可移动盘，拒绝网络、SUBST及离线盘"}else{"资格包只能使用可用本机固定盘，拒绝网络、SUBST及离线盘"});
  }
 
 }
 let mut existing=path;let mut missing=Vec::new();
 loop{match std::fs::symlink_metadata(existing){
  Ok(m)=>{let link=m.file_type().is_symlink();
   #[cfg(windows)] let link={use std::os::windows::fs::MetadataExt;link||m.file_attributes()&0x400!=0};
   if link||!m.is_dir(){return Err("路径是链接或不是目录")}
   for a in existing.ancestors(){let m=std::fs::symlink_metadata(a).map_err(|_|"目录祖先不可验证")?;let link=m.file_type().is_symlink();
    #[cfg(windows)] let link={use std::os::windows::fs::MetadataExt;link||m.file_attributes()&0x400!=0};
    if link||!m.is_dir(){return Err("目录祖先为链接或非普通目录")}
   }
   let mut p=std::fs::canonicalize(existing).map_err(|_|"目录物理位置不可验证")?;
   for part in missing.iter().rev(){p.push(part)}return Ok(p)
  },Err(e)if e.kind()==std::io::ErrorKind::NotFound=>{missing.push(existing.file_name().ok_or("盘符当前不可用")?.to_os_string());existing=existing.parent().ok_or("目录不存在")?},Err(_)=>return Err("目录不可读取，不会静默新建")}
 }
}
fn location_key(p:&Path)->String{let raw=p.to_string_lossy().replace('\\',"/");if cfg!(windows){raw.to_lowercase()}else{raw}}
fn same_or_child(p:&str,r:&str)->bool{p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|x|x.starts_with('/'))}
/// Only explicit portable mode may use its dedicated packaged data subfolder.
pub fn validate_data_layout(program:&Path,data:&Path,portable:bool,custom:bool)->Result<(),&'static str>{
 if !program.is_dir(){return Err("程序目录不可验证")}
 let p=layout_path(program)?;let d=layout_path(data)?;let pk=location_key(&p);let dk=location_key(&d);
 if portable{
  if custom||!data.is_dir()||location_key(&layout_path(&program.join("portable-data").join("m0-catalog"))?)!=dk||dk==pk{return Err("随身模式必须使用便携包自带独立数据目录")}
 }else{
  if same_or_child(&pk,&dk)||same_or_child(&dk,&pk){return Err("安装目录不能与数据目录重叠")}
  if custom&&!data.is_dir(){return Err("自定义台账位置离线、不存在或不是目录；不会新建空台账")}
 }
 Ok(())
}
/// Detect package markers without following dangling links or hiding read errors.
fn marker_present(path:&Path)->Result<bool,&'static str>{match std::fs::symlink_metadata(path){Ok(_)=>Ok(true),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),Err(_)=>Err("资格包标记不可读取")}}
/// The ordinary double click of the marked portable EXE selects portable mode too.
/// Explicit portable mode must have a genuine package marker and isolated data.
pub fn qualification_portable_mode(program:&Path,requested:bool)->Result<bool,&'static str>{
 if marker_present(&program.join("V86-PORTABLE.marker"))?||marker_present(&program.join("V86-INSTALLED.marker"))?{return Err("旧V86资格标记与本版不兼容；请使用独立V90完整包")}
 if requested||marker_present(&program.join("V90-PORTABLE.marker"))?{portable_data_dir(program)?;Ok(true)}else{Ok(false)}
}
/// Installed qualification defaults to sibling data and WebView profile
/// within its exact fresh dedicated tree; never choose LocalAppData silently.
pub fn qualification_installed_dirs(program:&Path)->Result<Option<(std::path::PathBuf,std::path::PathBuf)>,&'static str>{
 let marker=program.join("V90-INSTALLED.marker");
 let m=match std::fs::symlink_metadata(&marker){Ok(m)=>m,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("安装标记不可读取")};
 let link=m.file_type().is_symlink();
 #[cfg(windows)] let link={use std::os::windows::fs::MetadataExt;link||m.file_attributes()&0x400!=0};
 if link||!m.is_file()||m.len()!=b"PandianNativeV90Qualification-C9D90B6A\n".len() as u64||std::fs::read(&marker).ok().as_deref()!=Some(b"PandianNativeV90Qualification-C9D90B6A\n")||marker_present(&program.join("V90-PORTABLE.marker"))?{return Err("V90安装标记无效")}
 let ver=program.parent().ok_or("独立资格安装位置无效")?;let product=ver.parent().ok_or("独立资格安装位置无效")?;let top=product.parent().ok_or("独立资格安装位置无效")?;
 if program.file_name().and_then(|v|v.to_str())!=Some("安装")||ver.file_name().and_then(|v|v.to_str())!=Some("V90")||product.file_name().and_then(|v|v.to_str())!=Some("Pandian")||top.file_name().and_then(|v|v.to_str())!=Some("Pandian-Qualification"){return Err("请选择本机 X:\\Pandian-Qualification\\Pandian\\V90\\安装 资格目录")}
 #[cfg(windows)] if top.parent().and_then(|v|v.parent()).is_some(){return Err("资格安装必须在本机盘符根的专用目录树")}
 let data=ver.join("数据").join("m0-catalog");let profile=ver.join("日志").join("webview2");
 validate_data_layout(program,&data,false,false)?;
 validate_profile_layout(program,&data,&profile,false)?;
 Ok(Some((data,profile)))
}
/// WebView profile is a cache only, never inside or above catalog data or
/// the installed program. Portable profile is confined to packaged data base.
pub fn validate_profile_layout(program:&Path,data:&Path,profile:&Path,portable:bool)->Result<(),&'static str>{
 let pk=location_key(&layout_path(program)?);let dk=location_key(&layout_path(data)?);let wk=location_key(&layout_path(profile)?);
 if same_or_child(&dk,&wk)||same_or_child(&wk,&dk)||wk==pk||same_or_child(&pk,&wk)||(!portable&&same_or_child(&wk,&pk)){return Err("WebView缓存、安装和台账目录不能重叠")}
 if portable&&location_key(&layout_path(&program.join("portable-data").join("webview2"))?)!=wk{return Err("随身缓存必须在便携包专用数据树内")}
 Ok(())
}
pub fn portable_data_dir(program:&Path)->Result<std::path::PathBuf,&'static str>{
 let marker=program.join("V90-PORTABLE.marker");let m=std::fs::symlink_metadata(&marker).map_err(|_|"这不是V90随身包")?;
 let link=m.file_type().is_symlink();
 #[cfg(windows)] let link={use std::os::windows::fs::MetadataExt;link||m.file_attributes()&0x400!=0};
 if link||!m.is_file()||m.len()!=b"PandianV90PortablePreview\n".len() as u64||std::fs::read(&marker).ok().as_deref()!=Some(b"PandianV90PortablePreview\n")||marker_present(&program.join("V90-INSTALLED.marker"))?{return Err("随身包标记不可验证")}
 let dir=program.join("portable-data").join("m0-catalog");validate_data_layout(program,&dir,true,false)?;Ok(dir)
}
#[cfg(test)] mod layout_qualification{
 use super::*;
 #[test] fn program_data_overlap_and_portable_marker(){
  let t=tempfile::tempdir().unwrap();let p=t.path().join("program");let d=t.path().join("data");std::fs::create_dir(&p).unwrap();std::fs::create_dir(&d).unwrap();
  assert!(validate_data_layout(&p,&d,false,true).is_ok());assert!(validate_data_layout(&p,&p,false,true).is_err());assert!(validate_data_layout(&p,t.path(),false,true).is_err());assert!(validate_data_layout(&p,&p.join("data"),false,false).is_err());assert!(validate_data_layout(&p,&t.path().join("missing"),false,true).is_err());
  assert_eq!(qualification_portable_mode(&p,false),Ok(false));assert!(qualification_portable_mode(&p,true).is_err());
  std::fs::write(p.join("V86-PORTABLE.marker"),b"PandianV86PortablePreview\n").unwrap();assert!(qualification_portable_mode(&p,false).is_err());assert!(qualification_portable_mode(&p,true).is_err());std::fs::remove_file(p.join("V86-PORTABLE.marker")).unwrap();
  let portable=p.join("portable-data/m0-catalog");std::fs::create_dir_all(&portable).unwrap();assert!(portable_data_dir(&p).is_err());std::fs::write(p.join("V90-PORTABLE.marker"),b"PandianV90PortablePreview\n").unwrap();assert_eq!(portable_data_dir(&p).unwrap(),portable);assert_eq!(qualification_portable_mode(&p,false),Ok(true));assert_eq!(qualification_portable_mode(&p,true),Ok(true));std::fs::write(p.join("V90-INSTALLED.marker"),b"installed").unwrap();assert!(portable_data_dir(&p).is_err());assert!(qualification_portable_mode(&p,false).is_err());
 }
 #[cfg(unix)]
 #[test] fn installed_qualification_uses_distinct_sibling_profile_and_catalog(){
  let t=tempfile::tempdir().unwrap();let ver=t.path().join("Pandian-Qualification").join("Pandian").join("V90");
  let p=ver.join("安装");std::fs::create_dir_all(&p).unwrap();
  assert!(qualification_installed_dirs(&p).unwrap().is_none());
  std::fs::write(p.join("V90-INSTALLED.marker"),b"PandianNativeV90Qualification-C9D90B6A\n").unwrap();
  let(d,w)=qualification_installed_dirs(&p).unwrap().unwrap();
  assert_eq!(d,ver.join("数据").join("m0-catalog"));assert_eq!(w,ver.join("日志").join("webview2"));
  assert!(!d.exists()&&!w.exists());assert!(validate_profile_layout(&p,&d,&d,false).is_err());assert!(validate_profile_layout(&p,&d,&p.join("cache"),false).is_err());
  let wrong=t.path().join("wrong");std::fs::create_dir(&wrong).unwrap();std::fs::copy(p.join("V90-INSTALLED.marker"),wrong.join("V90-INSTALLED.marker")).unwrap();assert!(qualification_installed_dirs(&wrong).is_err());
  std::os::unix::fs::symlink(&p,ver.join("日志")).unwrap();assert!(qualification_installed_dirs(&p).is_err());
 }
 #[cfg(unix)]#[test]fn linked_data_refused(){let t=tempfile::tempdir().unwrap();let p=t.path().join("program");std::fs::create_dir(&p).unwrap();let alias=t.path().join("alias");std::os::unix::fs::symlink(&p,&alias).unwrap();assert!(validate_data_layout(&p,&alias,false,true).is_err())}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_dependency_bridge_requires_confirmed_narrow_requests(){
        let d=tempfile::tempdir().unwrap();lpm_core::initialize(d.path()).unwrap();
        let call=|method:&str,params:Value|dispatch(d.path(),json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
        let r=call("assets.shared_dependency_choices",json!({"page":1}));assert_eq!(r["result"]["items"],json!([]));
        let r=call("assets.shared_dependency_choices",json!({"page":1,"path":"/unrelated"}));assert_eq!(r["error"]["code"],-32602);
        let r=call("assets.adjust_relation",json!({"action":"mark_shared_dependency","source":{},"target":{},"expected_revision":1,"digest":"fake","confirm":false}));assert_eq!(r["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
        let r=call("assets.relation_preview",json!({"action":"mark_shared_dependency","source":{"asset_id":"same"},"target":{"asset_id":"same"},"expected_revision":1}));assert_eq!(r["error"]["data"]["internal_code"],"ERR_DEPENDENCY_CONFLICT");
        let c=rusqlite::Connection::open(d.path().join("catalog.sqlite3")).unwrap();for t in ["asset_relations","runtime_instances","launch_logs"]{let v:i64=c.query_row(&format!("SELECT count(*) FROM {t}"),[],|r|r.get(0)).unwrap();assert_eq!(v,0)}
    }
    #[test]
    fn runtime_bridge_is_explicit_and_no_spawn(){
        let d=tempfile::tempdir().unwrap();lpm_core::initialize(d.path()).unwrap();
        let request=|method:&str,params:Value|dispatch(d.path(),json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
        let entry=request("launch.entries",json!({}));assert_eq!(entry["result"]["entries"],json!([]));
        let denied=request("launch.start_entrypoint",json!({"entrypoint_id":"unknown","program_path":"/unrelated"}));assert_eq!(denied["error"]["code"],-32602);
        let missing=request("launch.start_entrypoint",json!({"entrypoint_id":"unknown"}));assert_eq!(missing["error"]["code"],-32011);
        let c=rusqlite::Connection::open(d.path().join("catalog.sqlite3")).unwrap();let count:i64=c.query_row("SELECT count(*) FROM runtime_instances",[],|r|r.get(0)).unwrap();assert_eq!(count,0);
    }
    #[test]
    fn invalid_and_unexposed_requests_never_touch_catalog() {
        let root=tempfile::tempdir().unwrap();
        let dir=root.path().join("not-created");
        for (method,params,expected) in [
            ("space.execute_cleanup",json!({}),-32601),
            ("system.health",json!({"data_dir":"/unrelated"}),-32602),
            ("catalog.initialize",json!({}),-32010),
        ] {
            let r=dispatch(&dir,json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
            assert_eq!(r["error"]["code"],expected);
            assert!(!dir.exists());
        }
    }
    #[test]
    fn initialize_dedicated_preview_only_after_confirm() {
        let root=tempfile::tempdir().unwrap();let dir=root.path().join("application").join("m0-catalog");
        let r=dispatch_with_preview(&dir,json!({"jsonrpc":"2.0","id":1,"method":"system.health","params":{}}),true);
        assert!(r.get("error").is_some());assert!(!dir.exists());
        let r=dispatch_with_preview(&dir,json!({"jsonrpc":"2.0","id":2,"method":"catalog.initialize","params":{"confirm":true}}),true);
        assert!(r.get("result").is_some(),"{r}");assert!(dir.join("catalog.sqlite3").exists());
    }
    fn call(dir:&Path,method:&str,params:Value)->Value {
        dispatch(dir,json!({"jsonrpc":"2.0","id":3,"method":method,"params":params}))
    }
    #[test]
    fn isolated_trial_full_flow_via_native_dispatch() {
        let root=tempfile::tempdir().unwrap();
        let dir=root.path();
        assert!(call(dir,"catalog.initialize",json!({"confirm":true})).get("result").is_some());
        let live=dir.join("catalog.sqlite3");
        let project=dir.join("do-not-touch.txt");
        std::fs::write(&project,"unchanged").unwrap();
        let snapshot=call(dir,"backup.create",json!({"scope":"catalog"}));
        let bid=snapshot["result"]["backup_id"].as_str().expect("native snapshot");
        let proposal=call(dir,"backup.preview_restore",json!({"backup_id":bid,"mode":"isolated_trial"}));
        let tk=proposal["result"]["confirm_token"].as_str().expect("native token");
        let job=proposal["result"]["preview"]["job_id"].as_str().unwrap();
        assert_eq!(proposal["result"]["replaces_active_catalog"],false);
        assert_eq!(proposal["result"]["preview"]["backup_id"],bid);
        assert!(!dir.join("restore-trials").exists(),"preview must not materialize");
        assert_eq!(call(dir,"backup.execute_restore",json!({}))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
        let applied=call(dir,"backup.execute_restore",json!({"confirm_token":tk}));
        assert_eq!(applied["result"]["verified"],true,"{applied}");
        assert_eq!(applied["result"]["replaces_active_catalog"],false);
        assert!(!applied.to_string().contains(tk));
        assert_eq!(applied["result"]["job_id"],job);
        assert!(live.exists());
        assert_eq!(call(dir,"system.health",json!({}))["result"]["quick_check"],"ok");
        let copy=dir.join("restore-trials").join(job);
        assert!(copy.join("catalog.sqlite3").is_file());
        assert_eq!(call(&copy,"system.health",json!({}))["result"]["quick_check"],"ok");
        assert_eq!(std::fs::read_to_string(&project).unwrap(),"unchanged");
        assert_eq!(call(dir,"backup.execute_restore",json!({"confirm_token":tk}))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
    }
    #[test]
    fn isolated_bridge_rejects_paths_scope_mode_unsafe_methods_and_malformed_tokens() {
        let root=tempfile::tempdir().unwrap();
        let dir=root.path().join("not-created");
        let backup="a".repeat(32);
        let token="a".repeat(64);
        for (method, params, error) in [
            ("backup.create",json!({"scope":"catalog","target_path":"anywhere"}),"ERR_VALIDATION"),
            ("backup.create",json!({"scope":[]} ),"ERR_VALIDATION"),
            ("backup.preview_restore",json!({"backup_id":backup,"mode":"replace"}),"ERR_VALIDATION"),
            ("backup.preview_restore",json!({"backup_id":"../do-not-touch","mode":"isolated_trial"}),"ERR_VALIDATION"),
            ("backup.execute_restore",json!({"confirm_token":"this-is-not-valid"}),"ERR_CONFIRM_REQUIRED"),
            ("backup.execute_restore",json!({"confirm_token":token,"overwrite":true}),"ERR_VALIDATION"),
            ("journal.finalize_trial",json!({}),"ERR_AUTH_DENIED"),
        ] {
            assert_eq!(call(&dir,method,params)["error"]["data"]["internal_code"],error);
            assert!(!dir.exists());
        }
    }
    #[test]
    fn id_and_scope_are_strict() {
        let dir=Path::new("unused");
        let r=dispatch(dir,json!({"jsonrpc":"1.0","id":7,"method":"system.health","params":{}}));
        assert_eq!(r["id"],7);assert_eq!(r["error"]["code"],-32600);
        let r=dispatch(dir,json!({"jsonrpc":"2.0","id":7,"method":"system.health","params":[]}));
        assert_eq!(r["error"]["code"],-32602);
        assert!(selected_data_dir(Some(std::ffi::OsStr::new("relative")),PathBuf::from("unused")).is_err());
    }
    #[test]
    fn import_bridge_validates_and_persists_only_disabled_pack(){
        let root=tempfile::tempdir().unwrap();let dir=root.path();
        assert!(call(dir,"catalog.initialize",json!({"confirm":true})).get("result").is_some());
        let package=json!({"schema_version":"1.0","min_app_version":"0.1.0","pack_id":"qa.bridge","version":"1.0.0","rules":[{"id":"qa.marker","priority_tier":"personal","target_kind":"package","target_delivery":"repack","confidence":0.92,"when":{"file_exists_any":["Marker.fixture"]}}]}).to_string();
        let preview=call(dir,"rules.import_preview",json!({"yaml_content":package}));
        assert_eq!(preview["result"]["is_enabled"],false);
        assert_eq!(call(dir,"rules.list",json!({}))["result"]["items"],json!([]));
        assert_eq!(call(dir,"rules.import_pack",json!({"yaml_content":package}))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
        let done=call(dir,"rules.import_pack",json!({"yaml_content":package,"confirm":true,"expected_revision":preview["result"]["expected_revision"],"digest":preview["result"]["digest"]}));
        assert_eq!(done["result"]["is_enabled"],false,"{done}");
        let list=call(dir,"rules.list",json!({}));
        assert_eq!(list["result"]["items"][0]["source_type"],"imported");
        assert_eq!(list["result"]["items"][0]["is_enabled"],false);
        let id=done["result"]["id"].clone();
        for enabled in [true,false]{
            let plan=call(dir,"rules.activation_preview",json!({"id":id,"enabled":enabled}));
            assert_eq!(plan["result"]["enabled"],enabled,"{plan}");
            assert_eq!(call(dir,"rules.set_enabled",json!({"id":id,"enabled":enabled,"expected_revision":plan["result"]["expected_revision"],"digest":plan["result"]["digest"],"confirm":false}))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
            let changed=call(dir,"rules.set_enabled",json!({"id":id,"enabled":enabled,"expected_revision":plan["result"]["expected_revision"],"digest":plan["result"]["digest"],"confirm":true}));
            assert_eq!(changed["result"]["is_enabled"],enabled,"{changed}");
            assert_eq!(changed["result"]["scanned"],false);
        }
        assert_eq!(call(dir,"rules.enable_pack",json!({}))["error"]["data"]["internal_code"],"ERR_AUTH_DENIED");
    }

    #[test]
    fn simulation_bridge_denies_arbitrary_roots_and_apply(){
        let root=tempfile::tempdir().unwrap();
        let dir=root.path();
        assert!(call(dir,"catalog.initialize",json!({"confirm":true})).get("result").is_some());
        assert_eq!(call(dir,"rules.simulate",json!({"pack_yaml":"{}", "target_root_ids":[], "root_path":"/nope"}))["error"]["data"]["internal_code"],"ERR_VALIDATION");
        assert_eq!(call(dir,"rules.simulate",json!({"pack_yaml":"{}", "target_root_ids":[]}))["error"]["data"]["internal_code"],"ERR_VALIDATION");
        assert_eq!(call(dir,"rules.import_pack",json!({"yaml_content":"{}"}))["error"]["data"]["internal_code"],"ERR_VALIDATION");
        assert_eq!(call(dir,"rules.apply",json!({}))["error"]["data"]["internal_code"],"ERR_AUTH_DENIED");
    }

}


/// Production desktop startup gate. The callback is only invoked for a recognized
/// older catalog; false exits without calling the writable migration function.
pub fn prepare_catalog_with_confirmation(data:&Path,ask:impl FnOnce(&lpm_core::StartupMigrationPlan)->bool)->Result<bool,lpm_core::CoreError>{
    if let Some(plan)=lpm_core::startup_migration_plan(data)?{
        if !ask(&plan){return Ok(false)}
        lpm_core::apply_startup_migration(data,&plan)?;
    }
    Ok(true)
}

#[cfg(test)]
mod startup_gate_tests{
 use super::*;
 use rusqlite::Connection;
 use std::{fs,cell::Cell};
 fn old(dir:&Path){
   let c=Connection::open(dir.join("catalog.sqlite3")).unwrap();
   c.execute_batch(include_str!("../../../migrations/001.sql")).unwrap();
   c.execute_batch(include_str!("../../../migrations/002.sql")).unwrap();
   c.execute_batch(include_str!("../../../migrations/003.sql")).unwrap();
   c.execute("INSERT INTO app_settings VALUES('old-data','{}','t')",[]).unwrap();
 }
 #[test]
 fn actual_desktop_gate_decline_then_confirm(){
   let d=tempfile::tempdir().unwrap().keep();let dir=d.as_path();old(dir);
   let file=dir.join("catalog.sqlite3");let before=fs::read(&file).unwrap();
   let asked=Cell::new(0);
   assert!(!prepare_catalog_with_confirmation(dir,|p|{asked.set(asked.get()+1);assert_eq!((p.from,p.to),(3,9));false}).unwrap());
   assert_eq!(asked.get(),1);assert_eq!(fs::read(&file).unwrap(),before);assert!(!dir.join("backups").exists());
   assert!(prepare_catalog_with_confirmation(dir,|_|{asked.set(asked.get()+1);true}).unwrap());
   assert_eq!(asked.get(),2);assert!(dir.join("backups").is_dir());
   assert!(prepare_catalog_with_confirmation(dir,|_|panic!("current catalog must not prompt")).unwrap());
   let c=Connection::open(&file).unwrap();assert_eq!(c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),9);assert_eq!(c.query_row("SELECT value_json FROM app_settings WHERE key='old-data'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
 }
 #[test]
 fn actual_v4_desktop_gate_cancel_and_confirm_v9(){
   let d=tempfile::tempdir().unwrap().keep();let dir=d.as_path();old(dir);
   let db=dir.join("catalog.sqlite3");let c=Connection::open(&db).unwrap();c.execute_batch(include_str!("../../../migrations/004.sql")).unwrap();drop(c);
   let before=fs::read(&db).unwrap();
   assert!(!prepare_catalog_with_confirmation(dir,|p|{assert_eq!((p.from,p.to),(4,9));false}).unwrap());
   assert_eq!(fs::read(&db).unwrap(),before);assert!(!dir.join("backups").exists());
   assert!(prepare_catalog_with_confirmation(dir,|p|{assert_eq!((p.from,p.to),(4,9));true}).unwrap());
   assert!(prepare_catalog_with_confirmation(dir,|_|panic!("current catalog must not prompt")).unwrap());
   let c=Connection::open(&db).unwrap();
   assert_eq!(c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),9);
   assert_eq!(c.query_row("SELECT count(*) FROM deployment_size_observations",[],|r|r.get::<_,i64>(0)).unwrap(),0);
   assert_eq!(c.query_row("SELECT value_json FROM app_settings WHERE key='old-data'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
 }
 #[test]
 fn actual_v5_desktop_gate_cancel_then_confirm_v9_binding(){
   let d=tempfile::tempdir().unwrap().keep();let dir=d.as_path();old(dir);let db=dir.join("catalog.sqlite3");
   let c=Connection::open(&db).unwrap();c.execute_batch(include_str!("../../../migrations/004.sql")).unwrap();c.execute_batch(include_str!("../../../migrations/005.sql")).unwrap();
   c.execute_batch("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('a','a','Inert project','project','keep note','t','t'); INSERT INTO deployments(id,asset_id,label,delivery_form,created_at,updated_at) VALUES('d','a','inert','self_deployed','t','t'); INSERT INTO environments(id,name,env_type,root_path,managed_by,created_at,updated_at) VALUES('env','rvc-env','venv','fictional','user','t','t'); INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,env_id,requires_review,created_by,created_at,updated_at) VALUES('e','d','inert','primary','script','fictional.py','env',1,'user','t','t');").unwrap();drop(c);
   let before=fs::read(&db).unwrap();assert!(!prepare_catalog_with_confirmation(dir,|p|{assert_eq!((p.from,p.to),(5,9));false}).unwrap());assert_eq!(fs::read(&db).unwrap(),before);assert!(!dir.join("backups").exists());
   assert!(prepare_catalog_with_confirmation(dir,|p|{assert_eq!((p.from,p.to),(5,9));true}).unwrap());assert!(prepare_catalog_with_confirmation(dir,|_|panic!("no repeat prompt")).unwrap());
   let c=Connection::open(&db).unwrap();assert_eq!(c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),9);
   assert_eq!(c.query_row("SELECT expected_env_id,expected_env_name,review_json FROM entry_runtime_intent WHERE entrypoint_id='e'",[],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?))).unwrap(),("env".into(),"rvc-env".into(),None));
   assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='a'",[],|r|r.get::<_,String>(0)).unwrap(),"keep note");
   assert_eq!(c.query_row("SELECT requires_review FROM entrypoints WHERE id='e'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
   let mut backups=fs::read_dir(dir.join("backups")).unwrap().filter_map(Result::ok).filter(|e|e.path().join("verified-backup.json").is_file()).collect::<Vec<_>>();assert_eq!(backups.len(),1);
   let pre=backups.pop().unwrap().path();let old=Connection::open(pre.join("catalog.sqlite3")).unwrap();assert_eq!(old.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),5);assert_eq!(old.query_row("SELECT env_id FROM entrypoints WHERE id='e'",[],|r|r.get::<_,String>(0)).unwrap(),"env");
 }
 #[test]
 fn actual_desktop_gate_new_and_future_and_changed(){
   let d=tempfile::tempdir().unwrap().keep();let dir=d.as_path();
   assert!(prepare_catalog_with_confirmation(dir,|_|panic!("new catalog must not prompt")).unwrap());
   assert!(!dir.join("catalog.sqlite3").exists());old(dir);
   let err=prepare_catalog_with_confirmation(dir,|_|{
      let c=Connection::open(dir.join("catalog.sqlite3")).unwrap();c.execute("UPDATE catalog_meta SET global_revision=3",[]).unwrap();true
   }).unwrap_err();assert_eq!(err.code,"ERR_STALE_REVISION");assert!(!dir.join("backups").exists());
   let c=Connection::open(dir.join("catalog.sqlite3")).unwrap();c.pragma_update(None,"user_version",99).unwrap();drop(c);
   let before=fs::read(dir.join("catalog.sqlite3")).unwrap();
   assert_eq!(prepare_catalog_with_confirmation(dir,|_|panic!("future must not prompt")).unwrap_err().code,"ERR_DB_INCOMPATIBLE");
   assert_eq!(fs::read(dir.join("catalog.sqlite3")).unwrap(),before);
 }
 #[test]
 fn actual_v6_desktop_gate_refusal_then_schema9_preserves_old_receipt(){
  let d=tempfile::tempdir().unwrap().keep();let dir=d.as_path();old(dir);let db=dir.join("catalog.sqlite3");
  let c=Connection::open(&db).unwrap();for ddl in [include_str!("../../../migrations/004.sql"),include_str!("../../../migrations/005.sql"),include_str!("../../../migrations/006.sql")]{c.execute_batch(ddl).unwrap();}
  c.execute("INSERT INTO confirm_tokens(token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,created_at) VALUES('old-hash','restore','cli',1,'old-payload',1,'{}','2000-01-01','1999-01-01')",[]).unwrap();drop(c);
  let before=fs::read(&db).unwrap();
  assert!(!prepare_catalog_with_confirmation(dir,|p|{assert_eq!((p.from,p.to),(6,9));false}).unwrap());assert_eq!(fs::read(&db).unwrap(),before);assert!(!dir.join("backups").exists());
  assert!(prepare_catalog_with_confirmation(dir,|p|{assert_eq!((p.from,p.to),(6,9));true}).unwrap());assert!(prepare_catalog_with_confirmation(dir,|_|panic!("already current")).unwrap());
  let c=Connection::open(&db).unwrap();assert_eq!(c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),9);
  assert_eq!(c.query_row("SELECT payload_hash FROM confirm_tokens WHERE token_hash='old-hash'",[],|r|r.get::<_,String>(0)).unwrap(),"old-payload");
  let pre=fs::read_dir(dir.join("backups")).unwrap().filter_map(Result::ok).filter(|e|e.path().join("verified-backup.json").is_file()).collect::<Vec<_>>();assert_eq!(pre.len(),1);
  let old=Connection::open(pre[0].path().join("catalog.sqlite3")).unwrap();assert_eq!(old.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),6);assert_eq!(old.query_row("SELECT payload_hash FROM confirm_tokens WHERE token_hash='old-hash'",[],|r|r.get::<_,String>(0)).unwrap(),"old-payload");
 }
}

#[cfg(test)]
mod v94b_tag_dispatch_tests{
 use super::*;
 #[test]
 fn desktop_tag_contract_explicit_preview_apply_and_undo(){
  let d=tempfile::tempdir().unwrap();lpm_core::initialize(d.path()).unwrap();
  // Isolated declared old catalogue; test only native JSON-RPC dispatch.
  let c=rusqlite::Connection::open(d.path().join("catalog.sqlite3")).unwrap();
  c.execute_batch("INSERT INTO assets(id,slug,display_name,kind,tags_json,quick_note,created_at,updated_at) VALUES('a','a','Inert A','app','[\"keep\"]','note','t','t'),('b','b','Inert B','project','[]','other','t','t');").unwrap();drop(c);
  let call=|m:&str,p:Value|dispatch(d.path(),json!({"jsonrpc":"2.0","id":1,"method":m,"params":p}));
  assert_eq!(call("assets.browse_locations",json!({}))["result"]["total_assets_in_view"],2);
  assert_eq!(call("assets.tag_view",json!({"tag":null,"query":"Inert"}))["result"]["total_assets_in_view"],2);
  let req=json!({"assets":[{"asset_id":"a","asset_revision":1},{"asset_id":"b","asset_revision":1}],"tag":"Personal","operation":"add","expected_revision":1});
  let plan=call("assets.tag_preview",req.clone());assert_eq!(plan["result"]["changed_count"],2,"{plan}");
  let mut bad=req.clone();bad["path"]=json!("C:/unrelated");assert_eq!(call("assets.tag_preview",bad)["error"]["code"],-32602);
  let mut confirmed=req;confirmed["digest"]=plan["result"]["digest"].clone();confirmed["confirm"]=json!(false);
  assert_eq!(call("assets.tag_apply",confirmed.clone())["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
  confirmed["confirm"]=json!(true);let r=call("assets.tag_apply",confirmed);assert_eq!(r["result"]["changed_count"],2,"{r}");
  assert_eq!(call("assets.tag_view",json!({"tag":"personal"}))["result"]["total_assets_in_view"],2);
  let result=call("review.undo_batch",json!({"batch_id":r["result"]["batch_id"],"expected_revision":r["result"]["global_revision"],"confirm":true}));
  assert_eq!(result["result"]["restored_asset_tags"],2,"{result}");
  let c=rusqlite::Connection::open(d.path().join("catalog.sqlite3")).unwrap();
  assert_eq!(c.query_row("SELECT tags_json,quick_note FROM assets WHERE id='a'",[],|x|Ok((x.get::<_,String>(0)?,x.get::<_,String>(1)?))).unwrap(),("[\"keep\"]".into(),"note".into()));
  assert_eq!(c.query_row("SELECT count(*) FROM deployments",[],|r|r.get::<_,i64>(0)).unwrap(),0);
 }
}

#[cfg(test)]
mod v101_personal_draft_dispatch_tests{
 use super::*;
 #[test] fn only_explicit_personal_draft_routes_and_arguments(){
  let d=tempfile::tempdir().unwrap();
  let call=|method:&str,params:Value|dispatch(d.path(),json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
  assert!(call("catalog.initialize",json!({"confirm":true}))["result"].is_object());
  assert_eq!(call("rules.personal_list",json!({}))["result"]["items"],json!([]));
  let p=json!({"root_id":"missing","session_id":"missing","suggestion_id":"0".repeat(64),"expected_revision":1});
  assert_eq!(call("rules.personal_preview",p.clone())["error"]["data"]["internal_code"],"ERR_STALE_REVISION");
  let mut bad=p.clone();bad["manifest"]=json!({"anything":true});
  assert_eq!(call("rules.personal_preview",bad)["error"]["code"],-32602);
  let mut no=p;no["confirm"]=json!(false);no["digest"]=json!("0".repeat(64));
  assert_eq!(call("rules.personal_save",no)["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
  assert_eq!(call("rules.personal_withdraw",json!({"id":"missing","expected_revision":1,"confirm":false,"digest":"0".repeat(64)}))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
  assert_eq!(call("rules.personal_enable",json!({}))["error"]["code"],-32601);
  assert_eq!(call("rules.personal_list",json!({}))["result"]["items"],json!([]));
 }
}

#[cfg(test)]
mod v102_personal_advice_dispatch_tests{
 use super::*;
 #[test] fn only_explicit_advice_toggle_and_read_routes(){
  let d=tempfile::tempdir().unwrap();
  let call=|method:&str,params:Value|dispatch(d.path(),json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
  assert!(call("catalog.initialize",json!({"confirm":true}))["result"].is_object());
  let p=json!({"id":"missing","root_id":"missing","session_id":"missing","expected_revision":1,"enabled":true});
  assert_eq!(call("rules.personal_advice_preview",p.clone())["error"]["data"]["internal_code"],"ERR_STALE_REVISION");
  let mut bad=p.clone();bad["manifest"]=json!({"arbitrary":true});
  assert_eq!(call("rules.personal_advice_preview",bad)["error"]["code"],-32602);
  let mut no=p;no["digest"]=json!("0".repeat(64));no["confirm"]=json!(false);
  assert_eq!(call("rules.personal_advice_apply",no)["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
  let r=call("discovery.personal_advice",json!({"root_id":"missing","session_id":"missing","expected_revision":1,"include_local_labels":true}));
  assert_eq!(r["result"]["state"],"not_enabled");
  assert_eq!(call("discovery.personal_advice_apply",json!({}))["error"]["code"],-32601);
 }
}

#[cfg(test)]
mod v110_native_file_trials {
 use super::*;
 fn call(dir:&Path,method:&str,p:Value)->Value{dispatch(dir,json!({"jsonrpc":"2.0","id":17,"method":method,"params":p}))}
 fn result(dir:&Path,method:&str,p:Value)->Value{let v=call(dir,method,p);assert!(v.get("result").is_some(),"{method}: {v}");v["result"].clone()}
 #[test]
 fn native_explicit_file_methods_and_fields_are_not_generic_paths(){
  let dir=tempfile::tempdir().unwrap().keep();result(&dir,"catalog.initialize",json!({"confirm":true}));
  assert_eq!(result(&dir,"backup.project_files_list",json!({}))["items"],json!([]));
  assert_eq!(result(&dir,"backup.project_trial_list",json!({}))["items"],json!([]));
  for (method,p,code) in [
    ("backup.project_file_verify",json!({"backup_id":"a".repeat(32),"receipt_digest":"a".repeat(64),"confirm_read":false}),"ERR_CONFIRM_REQUIRED"),
    ("backup.project_trial_preview",json!({"backup_id":"a".repeat(32),"receipt_digest":"a".repeat(64),"confirm_read":false}),"ERR_CONFIRM_REQUIRED"),
    ("backup.project_file_verify",json!({"backup_id":"bad","receipt_digest":"a".repeat(64),"confirm_read":true}),"ERR_VALIDATION"),
    ("backup.project_trial_preview",json!({"source_path":"anything","confirm_read":true}),"ERR_VALIDATION"),
    ("backup.project_trial_apply",json!({"confirm_token":"bad"}),"ERR_CONFIRM_REQUIRED"),
    ("backup.project_trial_discard",json!({"confirm_token":"bad"}),"ERR_CONFIRM_REQUIRED"),
    ("backup.project_trial_run",json!({"task_id":"bad"}),"ERR_VALIDATION"),
    ("backup.project_trial_recover",json!({"task_id":"a".repeat(32),"confirm":false}),"ERR_CONFIRM_REQUIRED"),
    ("backup.project_trial_anything",json!({}),"ERR_AUTH_DENIED"),
    ("discovery.scan",json!({"root_id":"a".repeat(32)}),"ERR_AUTH_DENIED"),
  ]{assert_eq!(call(&dir,method,p)["error"]["data"]["internal_code"],code, "{method}");}
 }
 #[test]
 #[ignore="requires explicitly created synthetic fixture set; no user directory"]
 fn actual_native_end_to_end_file_backup_verify_trial(){
  let file=std::env::var("PANDIAN_V110_NATIVE_FIXTURES").expect("explicit own fixture file");
  let v:Value=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
  for f in v.as_array().unwrap(){
   let dir=Path::new(f["catalog"].as_str().unwrap());let target=Path::new(f["backup_path"].as_str().unwrap());let source=Path::new(f["original"].as_str().unwrap());
   let raw=std::fs::read(source).unwrap();let before=result(dir,"backup.project_files_list",json!({}));assert_eq!(before["items"],json!([]));
   let p=result(dir,"space.user_backup_preview",f["backup_request"].clone());assert!(!target.exists());
   let q=result(dir,"space.user_backup_apply",json!({"confirm_token":p["confirm_token"]}));
   let z=result(dir,"space.user_backup_run",json!({"task_id":q["task_id"]}));assert_eq!(z["actual_file_backup_verified"],true);assert_eq!(std::fs::read(target).unwrap(),raw);
   let kept=source.with_file_name("native-original-kept.data");std::fs::rename(source,&kept).unwrap();
   let list=result(dir,"backup.project_files_list",json!({}));let item=&list["items"][0];assert_eq!(item["trial_restore_ok"],false);
   let read=result(dir,"backup.project_file_verify",json!({"backup_id":item["backup_id"],"receipt_digest":item["receipt_digest"],"confirm_read":true}));assert_eq!(read["current"]["state"],"matches");
   let req=json!({"backup_id":item["backup_id"],"receipt_digest":item["receipt_digest"],"expected_revision":list["revision"],"target_parent":f["trial_parent"],"target_name":"native-trial.data","confirm_read":true});
   let p=result(dir,"backup.project_trial_preview",req);let trial=Path::new(f["trial_parent"].as_str().unwrap()).join("native-trial.data");assert!(!trial.exists());
   assert_eq!(call(dir,"backup.execute_restore",json!({"confirm_token":p["confirm_token"]}))["error"]["data"]["internal_code"],"ERR_CONFIRM_REQUIRED");
   let q=result(dir,"backup.project_trial_apply",json!({"confirm_token":p["confirm_token"]}));assert!(!trial.exists());let z=result(dir,"backup.project_trial_run",json!({"task_id":q["task_id"]}));
   assert_eq!(z["actual_trial_completed"],true,"{z}");assert_eq!(result(dir,"tasks.get",json!({"task_id":q["task_id"]}))["actual_trial_completed"],true);
   assert_eq!(std::fs::read(&trial).unwrap(),raw);assert_eq!(std::fs::read(&kept).unwrap(),raw);assert_eq!(std::fs::read(target).unwrap(),raw);
   let final_list=result(dir,"backup.project_files_list",json!({}));assert_eq!(final_list["items"][0]["trial_restore_ok"],true);assert_eq!(final_list["items"][0]["trial_history"]["destination"],trial.to_string_lossy().as_ref());
   eprintln!("V110 actual production desktop dispatch fixture {}: {} bytes, file history+verify+trial all passed",&f["layout"],raw.len());
  }
 }
}

#[cfg(test)]mod volume_preview_tests;

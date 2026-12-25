//! No physical coverage rewrite. Every provider has its own finite state.
use serde_json::{json,Value};
use std::collections::BTreeMap;

pub(super) fn policy(requested:bool,menu_requested:bool,has_menu_files:bool,done:bool,
    menu_done:bool,menu_canceled:bool,explicitly_canceled:bool,counts:&BTreeMap<&'static str,usize>)->Value{
    let any=|tags:&[&str]|counts.iter().any(|(code,n)|*n>0&&tags.iter().any(|s|code.contains(s)));
    let windows=cfg!(windows);
    let source=|on:bool,unavailable:bool,partial:bool|{
        if !on{json!({"status":"not_requested","reason":"user_source_not_selected"})}
        else if explicitly_canceled{json!({"status":"canceled","reason":"user_canceled"})}
        else if !done{json!({"status":"unavailable","reason":"filesystem_snapshot_unavailable"})}
        else if !windows{json!({"status":"unavailable","reason":"unsupported_platform"})}
        else if unavailable{json!({"status":"unavailable","reason":"native_source_unavailable"})}
        else if partial{json!({"status":"partial","reason":"bounded_or_incomplete_source"})}
        else{json!({"status":"complete","reason":"eligible_source_scope_processed"})}
    };
    let shared=any(&["provider_input_cap","physical_identity_or_scope_missing","selected_root_","provider_identity_changed","source_budget"]);
    let no_registry=any(&["registry_provider_unavailable"]);
    let partial_registry=any(&["registry_view_budget","registry_view_unavailable","registry_partial","registry_provider_partial","registry_direct_boundary_identity_unverified","registry_index_capture_budget","registry_index_bucket_budget","nested_directory_"]);
    let partial_pe=any(&["version_budget","pe_read_limit","pe_input_unverified_or_large","pe_version_resource_limit","pe_observed_size_changed","pe_limit"]);
    let partial_app=any(&["app_paths_view_unavailable","app_paths_access_denied","app_paths_default_unstable","app_paths_default_hidden_suffix","app_paths_observed_identity_mismatch","app_paths_source_budget","app_paths_invalid_value"]);
    let menu=if !menu_requested||explicitly_canceled||!done||!windows{
        source(menu_requested,false,false)
    }else if !has_menu_files{json!({"status":"complete","reason":"no_current_scoped_target"})}
    else if menu_canceled{json!({"status":"partial","reason":"menu_page_time_or_cancel_boundary"})}
    else{source(true,false,!menu_done)};
    json!({"sources":{
        "registry":source(requested,no_registry,shared||partial_registry),
        "pe_version":source(requested,false,shared||partial_pe),
        "app_paths":source(requested,false,shared||partial_app),
        "start_menu":menu,
        "path":{"status":"not_requested","reason":"path_source_not_enabled"}
    }})
}

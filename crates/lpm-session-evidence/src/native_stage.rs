//! Windows capture adapter: provider receives only this scan's fixed observed files.
use crate::{evidence::{self,FileEvidence,Installation,Stage},join};
use pandian_m1_win_providers::{ObservedDir,RegistryFact,Request,VersionEvidence};
use pandian_recognize_m1_dev::Input;
use std::{collections::{BTreeMap,BTreeSet},path::Path};

#[derive(Default)]
pub struct Capture {pub facts:Vec<FileEvidence>,pub counts:BTreeMap<&'static str,usize>,pub coverage_complete:bool,pub menu_enumerated:bool,pub checked_dirs:Vec<ObservedDir>,pub registry:Vec<RegistryFact>,pub pe:BTreeMap<String,VersionEvidence>,pub pe_attempted:BTreeSet<String>,pub anchored:BTreeSet<String>}
pub(crate) fn under(path:&Path,root:&Path)->Option<String>{
    let p=join::canonical(path)?;
    let base=join::canonical(root)?;
    if p==base{return Some(".".into())}
    let suffix=p.strip_prefix(&base)?;
    let value=if base.ends_with('/') {suffix}else{suffix.strip_prefix('/')?};
    (!value.is_empty()).then(||value.to_owned())
}
fn group(name:&str,pubn:&str,version:&str)->String {
    [name,pubn,version].into_iter().map(|v|v.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()).collect::<Vec<_>>().join("\0")
}
pub(crate) fn installation(v:pandian_m1_win_providers::RegistryEvidence,root_rel:String)->Installation{
    Installation{root:root_rel,key:group(&v.name,v.publisher.as_deref().unwrap_or(""),v.version.as_deref().unwrap_or("")),
        strong:v.strong,shared_product_concordance:v.shared_product_concordance,product_name:v.name,publisher:v.publisher.unwrap_or_default(),version:v.version.unwrap_or_default(),
        name_agrees:v.pe_name_agrees,publisher_agrees:v.pe_publisher_agrees,version_agrees:v.pe_version_agrees,display_version_compatible:v.pe_display_version_compatible,
        registrations:v.duplicate_observations,user_views:v.views.iter().filter(|view|view.starts_with("hkcu")).count(),
        machine_views:v.views.iter().filter(|view|view.starts_with("hklm")).count()}
}
pub(crate) fn capture(req:&Request,all_exes:usize,available:usize,enabled:bool,menu:bool,
    registry:&pandian_m1_win_providers::RegistrySession,menu_data:&pandian_start_menu::Output)->Capture{
    let mut out=Capture{menu_enumerated:!menu||menu_data.coverage_complete,..Default::default()};
    if !enabled {out.counts.insert("not_requested",1);return out}
    out.counts.insert("observed_executables",all_exes);
    if !cfg!(windows){out.counts.insert("unsupported_platform",1);return out}
    let root=&req.root;
    let observed=&req.inputs;
    out.counts.insert("submitted_observed_executables",observed.len());
    if available<all_exes {out.counts.insert("physical_identity_or_scope_missing",all_exes-available);}
    if observed.len()<available {out.counts.insert("provider_input_cap_unprocessed",available-observed.len());}
    let by_path: BTreeMap<String,_>=observed.iter().filter_map(|o|join::canonical(&o.path).map(|p|(p,(o.volume_id.clone(),o.file_id.clone())))).collect();
    if menu&&!menu_data.coverage_complete{out.counts.insert("known_menu_coverage_partial",1);}
    let provider=pandian_m1_win_providers::collect_session(req,registry);
    for r in &provider.unavailable{
        *out.counts.entry(r.code).or_default()+=r.count;
    }
    out.counts.extend(provider.registry_counts);
    out.counts.insert("captured_matching_identities",provider.records.len());
    out.checked_dirs=provider.checked_dirs;
    out.registry=provider.scoped_registry;
    out.anchored=provider.anchored_exes.iter().filter_map(|p|under(p,root)).collect();
    out.counts.insert("observed_executables_with_pinned_chain",out.anchored.len());
    let mut version_count=0;
    let mut registry_count=0;
    let mut shortcut_count=0;
    let mut scoped_shortcut_count=0;let mut maintenance_shortcut_count=0;let mut shared_concordance_count=0;
    let mut app_paths_count=0;
    for row in provider.records{
        let Some(canonical)=join::canonical(&row.path)else{continue};
        if by_path.get(&canonical)!=Some(&(row.volume_id.clone(),row.file_id.clone())){continue}
        let Some(relative)=under(&row.path,root)else{continue};
        if row.pe_read_attempted{out.pe_attempted.insert(relative.clone());}
        version_count+=usize::from(row.pe.is_some());
        if let Some(pe)=&row.pe {out.pe.insert(relative.clone(),pe.clone());}
        registry_count+=usize::from(!row.installed.is_empty());
        shortcut_count+=usize::from(row.shortcuts.iter().any(|l|l.reliable&&!l.maintenance_name_hint));
        scoped_shortcut_count+=row.shortcuts.iter().filter(|l|l.reliable&&l.source_identity.is_some()&&l.source_receipt.is_some()).count();
        maintenance_shortcut_count+=usize::from(row.shortcuts.iter().any(|l|l.reliable&&l.maintenance_name_hint));
        shared_concordance_count+=usize::from(row.installed.iter().any(|r|r.shared_product_concordance));
        app_paths_count+=usize::from(row.app_paths.physical_match&&!row.app_paths.scope_conflict);
        let installations=row.installed.into_iter().filter(|v|!v.system_component).filter_map(|v|{
            let root_rel=under(&v.install_root,root)?;
            Some(installation(v,root_rel))
        }).collect();
        let channels=menu_data.by_file.get(&(row.volume_id.clone(),row.file_id.clone()));
        let seen_menu_user=channels.is_some_and(|s|s.contains(&pandian_start_menu::Source::CurrentUserPrograms));
        let seen_menu_common=channels.is_some_and(|s|s.contains(&pandian_start_menu::Source::CommonPrograms));
        let menu_user=seen_menu_user&&menu_data.coverage_complete;
        let menu_common=seen_menu_common&&menu_data.coverage_complete;
        if (seen_menu_user||seen_menu_common)&&!menu_data.coverage_complete {
            *out.counts.entry("menu_confirmed_targets_preview_only").or_default()+=1;
        }
        let folder=row.shortcuts.iter().any(|l|l.reliable&&!l.maintenance_name_hint);
        let scoped_shortcuts=row.shortcuts.iter().filter_map(|l|{
            let (v,f)=l.source_identity.as_ref()?;let (size,hash)=l.source_receipt.as_ref()?;let source=under(&l.source_path,root)?;
            Some(serde_json::json!({"path":source,"identity":{"volume_id":v,"file_id":f},"size":size,"sha256":hash,"maintenance_hint":l.maintenance_name_hint}))
        }).collect();
        out.facts.push(FileEvidence{relative,identity:Some((row.volume_id,row.file_id)),installations,pe_version:row.pe.is_some(),
            scoped_shortcuts,trusted_shortcut:folder||menu_user||menu_common,menu_preview_positive:(seen_menu_user||seen_menu_common)&&!menu_data.coverage_complete,selected_folder_shortcut:folder,menu_user,menu_common,
            os_launch_exact:row.app_paths.exact_target,os_launch_physical:row.app_paths.physical_match,
            os_launch_conflict:row.app_paths.scope_conflict,os_launch_user:row.app_paths.user_sources,os_launch_machine:row.app_paths.machine_sources});
    }
    out.counts.insert("pe_version_rows",version_count);
    out.counts.insert("registry_correlated_rows",registry_count);
    out.counts.insert("shortcut_target_rows",shortcut_count);
    out.counts.insert("scoped_shortcut_receipts",scoped_shortcut_count);
    out.counts.insert("maintenance_shortcut_target_rows",maintenance_shortcut_count);
    out.counts.insert("registry_shared_product_concordance_rows",shared_concordance_count);
    out.counts.insert("app_paths_exact_physical_rows",app_paths_count);
    // Enrichment budget/identity failures never get mistaken for negatives or
    // a complete provider baseline. Unsupported PE version resources are just unavailable evidence.
    out.coverage_complete=available==all_exes&&available<=pandian_m1_win_providers::MAX_INPUT&&out.facts.len()==available
        && !out.counts.iter().any(|(k,n)|*n>0&&(k.contains("budget")||k.contains("nested_directory_")||k.contains("identity_changed")||
            k.contains("permission")||k.contains("denied")||k.contains("registry_provider_")||k.contains("registry_view_unavailable")||
            k.contains("registry_partial")||k.contains("registry_direct_boundary_identity_unverified")||k.contains("shortcut_dir_")||k.contains("shortcut_source_")||k.contains("shortcut_target_identity_changed")||k.contains("selected_root_")||k.contains("app_paths_observed_identity_mismatch")||k.contains("app_paths_view_unavailable")));
    out
}
pub fn apply(capture:&Capture,input:&mut Input,fully_scanned:bool)->Stage{evidence::merge_with_menu(input,&capture.facts,fully_scanned&&capture.coverage_complete,capture.menu_enumerated)}

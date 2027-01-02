//! Same-session native discovery. The only externally representable input is
//! the formal scanner's in-process snapshot; the adapter does not scan roots,
//! admit an arbitrary evidence JSON RPC, confirm candidates, or launch.
mod evidence;
mod join;
mod native_stage;
mod nested_proof;
mod nested_stage;
mod source_policy;
#[doc(hidden)]
pub mod scan_profile;
pub use pandian_start_menu::MenuLimits;
use pandian_m1_win_providers::{ObservedDir,ObservedFile,Request};
use pandian_recognize_m1_dev::{recognize,Input,Rules};
use std::{collections::{BTreeMap,BTreeSet},path::{Path,PathBuf}};
use serde_json::{json,Value};

const ROOTS_CAP:usize=32;
const ROWS_CAP:usize=50_000;
#[derive(Debug,Clone,Copy,Default)]
pub struct Includes{
    /// Explicitly enabled by the caller's real scan settings.
    pub windows_installation_evidence:bool,
    /// Only Programs/CommonPrograms, never Documents/Desktop or other arbitrary locations.
    pub windows_start_menu:bool,
}
pub struct ScannedRoot<'a>{
    pub root_id:&'a str,
    pub root:&'a Path,
    pub expected_volume:&'a str,
    pub snapshot:&'a Value,
}
pub struct RootResult{
    pub root_id:String,
    /// Existing authoritative recognizer serialization; paths/identities stay local.
    pub recognition:Value,
    /// Coverage only; finite codes and counts suitable for friendly local UI.
    pub sources:Value,
    /// Does not reinterpret partial / cancelled / offline FS scope as completed.
    pub filesystem_complete:bool,
    /// Local-only current-scan association by relative path, no registry contents.
    pub normal_entries:BTreeMap<String,VerifiedEntry>,
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct VerifiedEntry{
    pub relative:String,
    pub volume_id:String,
    pub file_id:String,
    pub source:&'static str,
    pub requires_user_review:bool,
    pub exclusive_entry_proven:bool,
}
pub struct SessionResult{pub roots:Vec<RootResult>,pub session_sources:Value}
#[derive(Debug,PartialEq,Eq)]
pub enum Error{InvalidRoots,InvalidSnapshot,InvalidRootIdentity,RuleInputRejected,EncodingFailed}
impl Error{
    pub fn code(&self)->&'static str{match self{Self::InvalidRoots=>"invalid_or_duplicate_scopes",Self::InvalidSnapshot=>"invalid_scanner_snapshot",
       Self::InvalidRootIdentity=>"observed_scope_identity_unverified",Self::RuleInputRejected=>"recognizer_rejected_bounded_snapshot",Self::EncodingFailed=>"recognizer_projection_failed"}}
}
pub(crate) fn safe_component(n:&str)->bool{
    if n.is_empty()||n=="."||n==".."||n.len()>255||n.ends_with(['.',' '])||n.chars().any(|c|c.is_control()||"<>:\"|?*\\/%".contains(c)){return false}
    let stem=n.split('.').next().unwrap_or("").to_ascii_uppercase();
    !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CLOCK$"|"CONIN$"|"CONOUT$")
        && !(stem.chars().count()==4&&(stem.starts_with("COM")||stem.starts_with("LPT"))
            &&stem.chars().last().is_some_and(|c|c.is_ascii_digit()||matches!(c,'¹'|'²'|'³')))
}
fn relative(p:&str)->bool{p=="."||(!p.is_empty()&&p.len()<=32760&&p.split('/').count()<=64&&p.split('/').all(safe_component))}
fn full(root:&Path,p:&str)->PathBuf{if p=="."{root.to_owned()}else{root.join(p)}}
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|(p,_)|p)}
fn ascii(v:&str)->bool{!v.is_empty()&&v.len()<=96&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
struct Prepared{
    rid:String,input:Input,req:Request,complete:bool,done:bool,total:usize,available:usize,
    coverage:Vec<(String,&'static str)>,
}
fn prepare(scope:&ScannedRoot<'_>,includes:Includes)->Result<Prepared,Error>{
    let run=&scope.snapshot["run"];
    let status=run["status"].as_str().ok_or(Error::InvalidSnapshot)?;
    let done=status=="completed";
    let complete=done&&run["incomplete"]==false;
    let rows=scope.snapshot["observations"].as_array().ok_or(Error::InvalidSnapshot)?;
    let raw_coverage=scope.snapshot["coverage"].as_array().ok_or(Error::InvalidSnapshot)?;
    if rows.len()>ROWS_CAP||raw_coverage.len()>ROWS_CAP*2||scope.snapshot["schema_version"]!="1.0"{return Err(Error::InvalidSnapshot)}
    let input:Input=serde_json::from_value(json!({"schema_version":"1.0","observations":rows,"manual_decisions":[]}))
        .map_err(|_|Error::InvalidSnapshot)?;
    let mut req=Request{root:scope.root.to_owned(),inputs:vec![],directories:vec![],shortcut_dirs:vec![],shortcut_inputs:vec![],shortcut_inputs_incomplete:false,
        include_user_sources:done&&includes.windows_installation_evidence};
    let mut total=0;
    let mut paths=BTreeSet::new();
    for (n,r) in input.observations.iter().enumerate(){
        if !paths.insert(&r.path){return Err(Error::InvalidSnapshot)}
        if !done||!includes.windows_installation_evidence{continue}
        if !relative(&r.path){if r.kind=="file"&&r.path.to_ascii_lowercase().ends_with(".lnk"){req.shortcut_inputs_incomplete=true;}continue}
        if r.kind=="file"&&r.path.to_ascii_lowercase().ends_with(".exe"){total+=1;}
        let is_link=r.kind=="file"&&r.path.to_ascii_lowercase().ends_with(".lnk");
        let Some(id)=&r.identity else{if is_link{req.shortcut_inputs_incomplete=true;}continue};
        if !ascii(&id.volume_id)||!ascii(&id.file_id)||id.volume_id!=scope.expected_volume{if is_link{req.shortcut_inputs_incomplete=true;}continue}
        if r.kind=="directory"{
            req.directories.push(ObservedDir{path:full(scope.root,&r.path),volume_id:id.volume_id.clone(),file_id:id.file_id.clone()});
        }else if is_link{
            let Some(size)=rows[n]["size_bytes"].as_u64()else{req.shortcut_inputs_incomplete=true;continue};
            if req.shortcut_inputs.len()>=pandian_m1_win_providers::MAX_SCOPED_SHORTCUTS{req.shortcut_inputs_incomplete=true;continue}
            req.shortcut_inputs.push(ObservedFile{path:full(scope.root,&r.path),parent:full(scope.root,parent(&r.path)),volume_id:id.volume_id.clone(),file_id:id.file_id.clone(),size});
        }else if r.kind=="file"&&r.path.to_ascii_lowercase().ends_with(".exe"){
            let Some(size)=rows[n]["size_bytes"].as_u64()else{continue};
            req.inputs.push(ObservedFile{path:full(scope.root,&r.path),parent:full(scope.root,parent(&r.path)),volume_id:id.volume_id.clone(),
                file_id:id.file_id.clone(),size});
        }
    }
    if done&&input.observations.iter().find(|r|r.path=="."&&r.kind=="directory").and_then(|r|r.identity.as_ref()).is_none_or(|r|r.volume_id!=scope.expected_volume||!ascii(&r.file_id)){
        return Err(Error::InvalidRootIdentity)
    }
    req.shortcut_inputs.sort_by(|a,b|a.path.cmp(&b.path));
    req.inputs.sort_by(|a,b|a.path.cmp(&b.path));
    let available=req.inputs.len();
    req.inputs.truncate(pandian_m1_win_providers::MAX_INPUT);
    let coverage=raw_coverage.iter().filter_map(|r|{
        let p=r["path"].as_str()?.to_owned();
        if ["private_git_metadata_not_read","git_metadata_unverified","git_metadata_ignored"].contains(&r["reason"].as_str().unwrap_or("")){
            Some((p,"private_git_metadata_not_read"))
        }else{None}
    }).collect();
    Ok(Prepared{rid:scope.root_id.into(),input,req,complete,done,total,available,coverage})
}
fn attach_entry_receipts(recognition:&mut Value,normal_entries:&BTreeMap<String,VerifiedEntry>,menu_selected:bool,scope_unique_allowed:bool){
        if let Some(rows)=recognition["candidates"].as_array_mut(){
            for row in rows{
                let Some(proof)=row["path"].as_str().and_then(|p|normal_entries.get(p))else{continue};
                if let Some(entries)=row["entries"].as_array_mut(){
                    for e in entries.iter_mut().filter(|e|e["role"]=="primary"&&e["path"]==proof.relative){
                        let basis=match proof.source{
                            "app_paths_same_physical_file"=>"app_paths_exact",
                            "selected_safe_shortcut_exact_target" if !menu_selected=>"explicit_static_shortcut",
                            "selected_safe_shortcut_exact_target"|"start_menu_current_user_programs"|"start_menu_common_programs"=>"start_menu_exact",
                            "explicit_folder_shortcut_exact_target"=>"explicit_static_shortcut",
                            "complete_scope_unique_installed_executable" if scope_unique_allowed&&proof.exclusive_entry_proven
                                =>"registry_pe_unique_under_complete_scope",
                            _=>continue,
                        };
                        e["identity"]=json!({"volume_id":proof.volume_id,"file_id":proof.file_id});
                        e["source_basis"]=json!(basis);
                        e["exclusive_entry_proven"]=json!(proof.exclusive_entry_proven);
                    }
                }
            }
        }
}

fn attach_product_claims(recognition:&mut Value,claims:Vec<Value>,menu:bool){
            if let Some(rows)=recognition["candidates"].as_array_mut(){
                for row in rows{
                    let Some(claim)=claims.iter().find(|c|c["path"]==row["path"])else{continue};
                    if let Some(entries)=row["entries"].as_array_mut(){
                        for e in entries.iter_mut().filter(|e|e["role"]=="maintenance"){
                            if let Some(m)=claim["maintenance"].as_array().into_iter().flatten().find(|m|m["path"]==e["path"]){
                                e["identity"]=m["identity"].clone();e["source_basis"]=m["basis"].clone();
                            }
                        }
                    }
                }
            }
            recognition["product_claims_v70"]=json!({"state":"complete","menu_selected":menu,"items":claims});
}

pub fn collect_one(scope:ScannedRoot<'_>,includes:Includes)->Result<RootResult,Error>{
    let mut set=collect_session(&[scope],includes)?;
    set.roots.pop().ok_or(Error::InvalidRoots)
}
pub fn collect_session(scopes:&[ScannedRoot<'_>],includes:Includes)->Result<SessionResult,Error>{
    collect_session_paged(scopes,includes,MenuLimits::default(),||false)
}
pub fn collect_session_paged(scopes:&[ScannedRoot<'_>],includes:Includes,menu_limits:MenuLimits,stop:impl FnMut()->bool)->Result<SessionResult,Error>{
    collect_session_with_rules(scopes,includes,menu_limits,stop,None)
}
pub fn collect_session_with_rules(scopes:&[ScannedRoot<'_>],includes:Includes,menu_limits:MenuLimits,mut stop:impl FnMut()->bool,active:Option<&Rules>)->Result<SessionResult,Error>{
    let profile_session=scan_profile::Span::start();
    let profile_prepare=scan_profile::Span::start();
    if scopes.is_empty()||scopes.len()>ROOTS_CAP||includes.windows_start_menu&&!includes.windows_installation_evidence{return Err(Error::InvalidRoots)}
    let mut stable=BTreeSet::new();
    let mut physical_roots=BTreeSet::new();
    let mut paths=BTreeSet::new();
    let mut scoped_paths=Vec::new();
    for r in scopes{
        let Some(path)=join::canonical(r.root)else{return Err(Error::InvalidRoots)};
        let logical=if cfg!(windows){path.to_ascii_lowercase()}else{path};
        if !ascii(r.root_id)||!ascii(r.expected_volume)||!stable.insert(r.root_id)||!paths.insert(logical.clone()){return Err(Error::InvalidRoots)}
        scoped_paths.push(logical);
        if r.snapshot["run"]["status"]=="completed"{
            let identity=r.snapshot["observations"].as_array().and_then(|a|a.iter().find(|r|r["path"]==".")).and_then(|r|Some((r["identity"]["volume_id"].as_str()?,r["identity"]["file_id"].as_str()?)));
            if identity.is_some_and(|k|!physical_roots.insert(k)){return Err(Error::InvalidRoots)}
        }
    }
    let descendant=|child:&str,parent:&str| -> Option<String>{
        let suffix=child.strip_prefix(parent)?;
        let rel=if parent.ends_with('/') {suffix}else{suffix.strip_prefix('/')?};
        (!rel.is_empty()).then_some(rel.into())
    };
    let normalized=|s:&str|if cfg!(windows){s.to_ascii_lowercase()}else{s.to_owned()};
    // Ancestor drive + independent explicit child is safe only if each
    // ancestor scan has a matching actual exclusion and physical disjointness.
    for (a,parent) in scopes.iter().enumerate(){
        for (b,child) in scopes.iter().enumerate(){
            if a==b {continue}
            let Some(rel)=descendant(&scoped_paths[b],&scoped_paths[a])else{continue};
            if parent.snapshot["run"]["status"]!="completed" || child.snapshot["run"]["status"]!="completed"{return Err(Error::InvalidRoots)}
            let actual=parent.snapshot["coverage"].as_array().is_some_and(|v|v.iter().any(|r|
                r["status"]=="excluded"&&r["reason"]=="explicit_user_exclusion"
                &&r["path"].as_str().is_some_and(|p|normalized(p)==rel)));
            if !actual{return Err(Error::InvalidRoots)}
            let mut abs=BTreeSet::new();
            let mut ids=BTreeMap::new();
            for (owner,r) in [(a,parent),(b,child)]{
                let rows=r.snapshot["observations"].as_array().ok_or(Error::InvalidSnapshot)?;
                if rows.len()>ROWS_CAP{return Err(Error::InvalidSnapshot)}
                for row in rows{
                    let p=row["path"].as_str().filter(|v|relative(v)).ok_or(Error::InvalidSnapshot)?;
                    let path=normalized(&join::canonical(&full(r.root,p)).ok_or(Error::InvalidSnapshot)?);
                    if owner==a&&(path==scoped_paths[b]||descendant(&path,&scoped_paths[b]).is_some()) ||
                        !abs.insert(path){return Err(Error::InvalidRoots)}
                    let physical=row["identity"]["volume_id"].as_str().zip(row["identity"]["file_id"].as_str())
                       .filter(|(volume,file)|*volume==r.expected_volume&&ascii(file)).ok_or(Error::InvalidRootIdentity)?;
                    if let Some(prev)=ids.insert(physical,owner){if prev!=owner{return Err(Error::InvalidRoots)}}
                }
            }
        }
    }
    let prepared=scopes.iter().map(|p|prepare(p,includes)).collect::<Result<Vec<_>,_>>()?;
    let (mut work,requests):(Vec<_>,Vec<_>)=prepared.into_iter().map(|p|{
        ((p.rid,p.input,p.complete,p.done,p.total,p.available,p.coverage),p.req)
    }).unzip();
    profile_prepare.finish("evidence_input_preparation",requests.len());
    let mut user_canceled=stop();
    let profile_registry=scan_profile::Span::start();
    let registry=if user_canceled{pandian_m1_win_providers::RegistrySession::default()}else{pandian_m1_win_providers::prepare_registry(&requests)};
    profile_registry.finish("registry_session",requests.len());
    let profile_menu=scan_profile::Span::start();
    let mut physical_counts=BTreeMap::new();
    for f in requests.iter().flat_map(|r|r.inputs.iter()){
        *physical_counts.entry((&f.volume_id,&f.file_id)).or_insert(0usize)+=1;
    }
    let menu_files=requests.iter().flat_map(|r|r.inputs.iter()).filter(|o|physical_counts.get(&(&o.volume_id,&o.file_id))==Some(&1)).map(|o|pandian_start_menu::KnownFile{path:o.path.clone(),volume_id:o.volume_id.clone(),file_id:o.file_id.clone()}).collect::<Vec<_>>();
    let menu_attempted=includes.windows_start_menu&&!menu_files.is_empty();
    let menu_result=pandian_start_menu::collect_paged(&menu_files,menu_attempted,menu_limits,||{
        user_canceled|=stop();user_canceled
    });
    profile_menu.finish("start_menu_session",menu_result.stats.items);
    let menu=&menu_result.output;
    let menu_empty=includes.windows_start_menu&&!menu_attempted;
    let menu_no_observed_exes=work.iter().all(|(_,_,_,_,total,_,_)|*total==0);
    let menu_evidence_complete=menu.coverage_complete||menu_empty&&menu_no_observed_exes;
    let mode=|enabled:bool|if !enabled{"not_selected"}else if cfg!(windows){"attempted"}else{"unsupported_platform"};
    let session_sources=json!({"registered_installations":mode(includes.windows_installation_evidence),
        "app_paths":mode(includes.windows_installation_evidence),"pe_version":mode(includes.windows_installation_evidence),
        "start_menu":if menu_empty{"not_run_no_scoped_executable"}else if menu_empty{"not_run_no_scoped_executable"}else{mode(includes.windows_start_menu)},"explicit_shortcut_dirs":"observed_selected_scope_files_only",
        "menu_counts":menu.counts,"menu_pages":menu_result.stats.pages,"menu_enumeration_opens":menu_result.stats.open_attempts,
        "menu_items":menu_result.stats.items,"menu_duplicate_directories_skipped":menu_result.stats.repeated_dirs,
        "menu_remaining_directories":menu_result.stats.pending_dirs,"menu_complete":if menu_attempted{Some(menu.coverage_complete)}else{None}});
    let rules=Rules::compile(None).map_err(|_|Error::RuleInputRejected)?;
    let mut roots=Vec::new();
    for (req,(rid,ref mut input,complete,done,total,available,coverage)) in requests.iter().zip(work.drain(..)){
        user_canceled|=stop();
        let profile_native=scan_profile::Span::start();
        let capture=native_stage::capture(req,total,available,done&&includes.windows_installation_evidence&&!user_canceled,includes.windows_start_menu&&!menu_no_observed_exes,&registry,menu);
        profile_native.finish("native_capture",capture.facts.len());
        let profile_merge=scan_profile::Span::start();
        let providers=source_policy::policy(includes.windows_installation_evidence,includes.windows_start_menu,!menu_no_observed_exes,done,
            menu_evidence_complete,menu_result.stats.canceled,user_canceled,&capture.counts);
        let current_sources=&providers["sources"];
        let scope_unique_allowed=complete&&current_sources["registry"]["status"]=="complete"
            &&current_sources["pe_version"]["status"]=="complete"
            &&current_sources.as_object().is_some_and(|m|m.values().all(|s|matches!(s["status"].as_str(),Some("complete"|"not_requested"))));
        let mut stage=evidence::merge_with_menu(input,&capture.facts,complete&&capture.coverage_complete,
            capture.menu_enumerated&&scope_unique_allowed);
        nested_stage::apply(&req.root,&capture,input,&mut stage,complete,&coverage);
        profile_merge.finish("evidence_merge_and_nested_proof",input.observations.len());
        let profile_recognition=scan_profile::Span::start();
        let mut normal_entries=BTreeMap::new();
        let mut recognition=if !done||user_canceled{json!({"candidates":[]})}else{
            let mut result=recognize(input,&rules).map_err(|_|Error::RuleInputRejected)?;
            if !capture.facts.is_empty() {
                evidence::roles(input,&mut result,&stage);
                nested_stage::confirm_projection(&result,&mut stage);
            }
            if let Some(active)=active{pandian_recognize_m1_dev::apply_active(input,&mut result,active).map_err(|_|Error::RuleInputRejected)?;}
            for (asset,entry) in &stage.accepted{
                if let Some(id)=input.observations.iter().find(|p|p.path==*entry).and_then(|r|r.identity.as_ref()){
                    if let Some(source)=stage.entry_status.get(asset){
                        normal_entries.insert(asset.clone(),VerifiedEntry{relative:entry.clone(),volume_id:id.volume_id.clone(),
                            file_id:id.file_id.clone(),source,requires_user_review:true,
                            exclusive_entry_proven:*source=="complete_scope_unique_installed_executable"});
                    }
                }
            }
            serde_json::to_value(result).map_err(|_|Error::EncodingFailed)?
        };
        profile_recognition.finish("recognition_roles_encoding",recognition["candidates"].as_array().map_or(0,Vec::len));
        let profile_projection=scan_profile::Span::start();
        // Add only current-session ordinary file identity for rule-verified
        // primary entries. The persistent bridge applies its own allowlist.
        attach_entry_receipts(&mut recognition,&normal_entries,includes.windows_start_menu,scope_unique_allowed);
        // Only the native adapter's exact same-input record contributes facts.
        // Package metadata and names are never carried into this anonymous surface.
        if done&&!user_canceled{
            let rows=capture.facts.iter().filter_map(|f|{
                let (volume,file_id)=f.identity.as_ref()?;
                let e=stage.per_exe.get(&f.relative)?;
                if e["provider_state"]!="observed_reopened"{return None}
                Some(json!({"path":f.relative,"identity":{"volume_id":volume,"file_id":file_id},"reopened":true,
                                        "pe":e["pe_version_present"]==true,
                    "pe_attempted_no_usable_fields":capture.pe_attempted.contains(&f.relative)&&e["pe_version_present"]!=true,
                    "registry_root":e["registry_root_match"]==true,
                    "scoped_registry_no_direct_match_attached":capture.anchored.contains(&f.relative)&&
                        providers["sources"]["registry"]["status"]=="complete"&&e["registry_root_match"]==false,
                    "registry_pe_agreement":e["registry_full_product_agreement_same_record"]==true,
                    "app_paths":e["app_paths_exact_target"]==true&&e["app_paths_physical_match"]==true&&e["app_paths_cross_scope_conflict"]!=true,
                    "shortcut":e["static_shortcut_corroboration"]==true,
                    "menu_preview":e["menu_preview_positive"]==true,
                    "conflict":e["app_paths_cross_scope_conflict"]==true||e["candidate_scope_entry_basis"]=="primary_entry_source_conflict",
                    "entry_unresolved":e["candidate_scope_entry_basis"]=="product_confirmed_entry_unknown"}))
            }).collect::<Vec<_>>();
            recognition["native_observation_states_v55"]=json!(rows);
        }
        // This separate private projection is not the anonymous attribution
        // surface; public summary/diagnostics must not export local labels.
        if done&&!user_canceled&&scope_unique_allowed&&capture.coverage_complete{
            let claims=evidence::product_receipts(input,&capture.facts,&stage,&recognition);
            attach_product_claims(&mut recognition,claims,includes.windows_start_menu);
        }
        recognition["provider_policy_v1"]=providers.clone();
        let exact_unique=normal_entries.values().filter(|p|p.exclusive_entry_proven).count();
        stage.counts.insert("exact_unique_scope_subset",exact_unique);
        stage.counts.insert("exact_direct_os_entry_subset",normal_entries.len().saturating_sub(exact_unique));
        let sources=json!({"provider_policy_v1":providers,"filesystem":if complete{"completed"}else{"not_complete"},
            "windows_installation":if !done{"not_run_filesystem_incomplete"}else{mode(includes.windows_installation_evidence)},
            "start_menu":if !done{"not_run_filesystem_incomplete"}else if menu_empty{"not_run_no_scoped_executable"}else{mode(includes.windows_start_menu)},
            "provider_coverage_complete":if includes.windows_installation_evidence&&done&&cfg!(windows){Some(capture.coverage_complete)}else{None},
            "source_counts":capture.counts,"classification_counts":stage.counts});
        recognition["source_coverage"]=sources.clone();
        profile_projection.finish("native_receipt_projection",recognition["candidates"].as_array().map_or(0,Vec::len));
        roots.push(RootResult{root_id:rid,recognition,sources,filesystem_complete:complete,normal_entries});
    }
    profile_session.finish("evidence_session_inclusive",roots.len());
    Ok(SessionResult{roots,session_sources})
}

#[cfg(test)]
mod r11_provider_contract {
 use super::*;
 use crate::evidence::{FileEvidence,Installation};
 fn read(p:&Path)->Value{serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()}
 /// Only this test target accepts the frozen, inert provider sidecars; the
 /// production CLI never accepts or reads them as installed-product evidence.
 #[test] fn original_r11_native_stage_contract(){
  let Some(base)=std::env::var_os("PANDIAN_R11_FIXTURE")else{return};
  let base=PathBuf::from(base);
  for layout in ["en","zh"]{
    let d=base.join(layout);let snapshot=read(&d.join("snapshot.json"));let providers=read(&d.join("provider.json"));
    let root=d.join("tree");let volume=snapshot["observations"].as_array().unwrap().iter().find(|o|o["path"]==".").unwrap()["identity"]["volume_id"].as_str().unwrap();
    let mut prep=prepare(&ScannedRoot{root_id:"fixture",root:&root,expected_volume:volume,snapshot:&snapshot},Includes{windows_installation_evidence:true,windows_start_menu:false}).unwrap();
    let mut facts=Vec::new();
    for pe in providers["pe"].as_array().unwrap(){
      let path=pe["path"].as_str().unwrap();let r=providers["registry"].as_array().unwrap().iter().find(|r|path.strip_prefix(r["install_location"].as_str().unwrap()).is_some_and(|v|v.starts_with('/'))).unwrap();
      let installed=r["install_location"].as_str().unwrap();let name=r["display_name"].as_str().unwrap();let pubn=r["publisher"].as_str().unwrap();let ver=r["display_version"].as_str().unwrap();
      let observed=prep.input.observations.iter().find(|r|r.path==path).unwrap();let i=observed.identity.as_ref().unwrap();
      let (n,p,v)=(pe["product_name"]==name,pe["publisher"]==pubn,pe["file_version"]==ver);
      facts.push(FileEvidence{relative:path.into(),identity:Some((i.volume_id.clone(),i.file_id.clone())),pe_version:true,installations:vec![Installation{root:installed.into(),key:format!("{name}\0{pubn}\0{ver}"),strong:n&&p&&v,product_name:name.into(),publisher:pubn.into(),version:ver.into(),name_agrees:n,publisher_agrees:p,version_agrees:v,display_version_compatible:v,registrations:1,user_views:1,..Default::default()}],..Default::default()});
    }
    let stage=evidence::merge_with_menu(&mut prep.input,&facts,true,true);
    assert_eq!(stage.accepted.len(),3);
    let mut result=recognize(&prep.input,&Rules::compile(None).unwrap()).unwrap();evidence::roles(&prep.input,&mut result,&stage);
    let mut recognition=serde_json::to_value(result).unwrap();let mut entries=BTreeMap::new();
    for (path,ep) in &stage.accepted{
      let id=prep.input.observations.iter().find(|o|o.path==*ep).unwrap().identity.as_ref().unwrap();
      entries.insert(path.clone(),VerifiedEntry{relative:ep.clone(),volume_id:id.volume_id.clone(),file_id:id.file_id.clone(),source:stage.entry_status[path],requires_user_review:true,exclusive_entry_proven:true});
    }
    attach_entry_receipts(&mut recognition,&entries,false,true);
    let proof=evidence::product_receipts(&prep.input,&facts,&stage,&recognition);assert_eq!(proof.len(),3, "{layout}: {recognition}");
    // Same spelling only, mismatch producer, multiple registrations at same
    // directory, changed physical identity, missing source identity all withheld.
    for mode in ["no_pe","mismatch","conflict","changed_id","not_strong"]{
      let mut negative=facts.clone();let f=&mut negative[0];
      match mode{"no_pe"=>f.pe_version=false,"mismatch"=>f.installations[0].publisher_agrees=false,"conflict"=>{let mut z=f.installations[0].clone();z.publisher="Other Unknown".into();f.installations.push(z);},"changed_id"=>f.identity.as_mut().unwrap().1="other".into(),"not_strong"=>f.installations[0].strong=false,_=>unreachable!()}
      assert_eq!(evidence::product_receipts(&prep.input,&negative,&stage,&recognition).len(),2,"{mode}");
    }
    recognition["product_claims_v70"]=json!({"state":"complete","menu_selected":false,"items":proof});
    recognition["provider_policy_v1"]=json!({"sources":{"registry":{"status":"complete","reason":"eligible_source_scope_processed"},"pe_version":{"status":"complete","reason":"eligible_source_scope_processed"},"app_paths":{"status":"complete","reason":"eligible_source_scope_processed"},"start_menu":{"status":"not_requested","reason":"user_source_not_selected"},"path":{"status":"not_requested","reason":"path_source_not_enabled"}}});
    std::fs::write(d.join("recognition-test-only.json"),serde_json::to_vec_pretty(&recognition).unwrap()).unwrap();
    println!("R11 {layout}: frozen sidecar -> native merge/recognition/entry receipts, three physical roots/entry IDs, five evidence withholding tests.");
  }
 }
 #[test] fn original_r01_native_stage_contract(){
  let Some(base)=std::env::var_os("PANDIAN_R01_FIXTURE")else{return};
  let base=PathBuf::from(base);
  for layout in ["en","zh"]{
    let d=base.join(layout);let snapshot=read(&d.join("snapshot.json"));let providers=read(&d.join("provider.json"));
    let root=d.join("tree");let volume=snapshot["observations"].as_array().unwrap().iter().find(|o|o["path"]==".").unwrap()["identity"]["volume_id"].as_str().unwrap();
    let mut prep=prepare(&ScannedRoot{root_id:"fixture",root:&root,expected_volume:volume,snapshot:&snapshot},Includes{windows_installation_evidence:true,windows_start_menu:false}).unwrap();
    // Real provider correlation algorithm, not an injected strong=true
    // Installation. Only paths and capture metadata are synthetic on Linux.
    // Physical IDs and shortcut byte witnesses are from the actual test files.
    use pandian_m1_win_providers as w;
    let witnesses=read(&d.join("shortcut-witnesses.json"));
    let winpath=|p:&str|PathBuf::from(format!("C:/R01/{p}"));
    let relative=|p:&Path|p.to_str().unwrap().strip_prefix("C:/R01/").unwrap().to_owned();
    let observation=|p:&str| -> w::ObservedFile {
      let o=snapshot["observations"].as_array().unwrap().iter().find(|o|o["path"]==p).unwrap();
      w::ObservedFile{path:winpath(p),parent:winpath(p.rsplit_once('/').map_or("",|v|v.0)),volume_id:o["identity"]["volume_id"].as_str().unwrap().into(),file_id:o["identity"]["file_id"].as_str().unwrap().into(),size:o["size_bytes"].as_u64().unwrap()}
    };
    let mut request=w::Request{root:"C:/R01".into(),directories:vec![],inputs:vec![],shortcut_dirs:vec![],shortcut_inputs:vec![],shortcut_inputs_incomplete:false,include_user_sources:true};
    let mut captured=w::Capture::default();
    for pe in providers["pe"].as_array().unwrap(){
      let ob=observation(pe["path"].as_str().unwrap());
      let info=w::VersionEvidence{product_name:pe["product_name"].as_str().map(str::to_owned),company_name:pe["publisher"].as_str().map(str::to_owned),file_version:pe["file_version"].as_str().map(str::to_owned),product_version:pe["file_version"].as_str().map(str::to_owned)};
      captured.files.push(w::FileEvidence{path:ob.path.clone(),volume_id:ob.volume_id.clone(),file_id:ob.file_id.clone(),size:ob.size,pe:Some(info),pe_read_attempted:true});request.inputs.push(ob);
    }
    for r in providers["registry"].as_array().unwrap(){
      for view in ["hkcu32","hkcu64"] {
        captured.registry.push(w::RegistryFact{install_root:winpath(r["install_location"].as_str().unwrap()),name:r["display_name"].as_str().unwrap().into(),publisher:r["publisher"].as_str().map(str::to_owned),version:r["display_version"].as_str().map(str::to_owned),view,system_component:false});
      }
    }
    for l in providers["shortcuts"].as_array().unwrap(){
      let path=l["path"].as_str().unwrap();let source=observation(path);let target=observation(l["target"].as_str().unwrap());
      captured.shortcuts.push(w::ShortcutFact{source_path:source.path.clone(),source_identity:Some((source.volume_id.clone(),source.file_id.clone())),source_receipt:Some((source.size,witnesses[path]["sha256"].as_str().unwrap().into())),target_path:target.path,volume_id:target.volume_id,file_id:target.file_id});
      request.shortcut_inputs.push(source);
    }
    // Mock only the native OS observation/verified-directory receipt, using the
    // original fixture's actual projected directory identities. Oracle unchanged.
    request.directories=prep.input.observations.iter().filter(|o|o.kind=="directory").filter_map(|o|{let i=o.identity.as_ref()?;Some(w::ObservedDir{path:if o.path=="."{request.root.clone()}else{winpath(&o.path)},volume_id:i.volume_id.clone(),file_id:i.file_id.clone()})}).collect();
    captured.checked_dirs=request.directories.clone();
    let report=w::correlate(&request,captured);
    assert_eq!(report.records.len(),4);
    assert!(report.records.iter().all(|r|r.installed.len()==1&&!r.installed[0].strong&&r.installed[0].shared_product_concordance),"{layout}: native same-install entry ambiguity not preserved");
    assert_eq!(report.unavailable.iter().find(|r|r.code=="registry_exact_entry_ambiguous").unwrap().count,4);
    assert_eq!(report.records.iter().map(|r|r.shortcuts.len()).sum::<usize>(),2);
    let facts=report.records.into_iter().map(|r|{
      let links=r.shortcuts.iter().filter_map(|l|{
        let (v,f)=l.source_identity.as_ref()?;let(size,sha)=l.source_receipt.as_ref()?;
        Some(json!({"path":relative(&l.source_path),"identity":{"volume_id":v,"file_id":f},"size":size,"sha256":sha,"maintenance_hint":l.maintenance_name_hint}))
      }).collect::<Vec<_>>();
      let daily=r.shortcuts.iter().any(|l|l.reliable&&!l.maintenance_name_hint);
      let installations=r.installed.into_iter().filter(|v|!v.system_component).map(|v|{let rel=relative(&v.install_root);native_stage::installation(v,rel)}).collect();
      FileEvidence{relative:relative(&r.path),identity:Some((r.volume_id,r.file_id)),installations,pe_version:r.pe.is_some(),scoped_shortcuts:links,trusted_shortcut:daily,selected_folder_shortcut:daily,..Default::default()}
    }).collect::<Vec<_>>();
    let stage=evidence::merge_with_menu(&mut prep.input,&facts,true,true);
    assert_eq!(stage.accepted.len(),1);
    let mut result=recognize(&prep.input,&Rules::compile(None).unwrap()).unwrap();evidence::roles(&prep.input,&mut result,&stage);
    let mut recognition=serde_json::to_value(result).unwrap();let mut entries=BTreeMap::new();
    for (path,ep) in &stage.accepted{
      let id=prep.input.observations.iter().find(|o|o.path==*ep).unwrap().identity.as_ref().unwrap();
      entries.insert(path.clone(),VerifiedEntry{relative:ep.clone(),volume_id:id.volume_id.clone(),file_id:id.file_id.clone(),source:stage.entry_status[path],requires_user_review:true,exclusive_entry_proven:false});
    }
    attach_entry_receipts(&mut recognition,&entries,false,true);
    let proof=evidence::product_receipts(&prep.input,&facts,&stage,&recognition);
    assert_eq!(proof.len(),1,"{layout}: {recognition}");
    let want=read(&d.join("expect.json"));let row=&proof[0];
    assert_eq!(want["main"][0]["path"],row["path"]);
    let expected=want["entries"].as_array().unwrap();
    assert_eq!(row["entry"],expected.iter().find(|e|e["role"]=="daily").unwrap()["path"]);
    assert_eq!(row["maintenance"].as_array().unwrap().len(),3,"{row}");
    assert_eq!(row["scoped_shortcuts"].as_array().unwrap().len(),2,"{row}");
    for e in expected.iter().filter(|e|e["role"]=="maintenance"){assert!(row["maintenance"].as_array().unwrap().iter().any(|m|m["path"]==e["path"]));}
    for mode in ["no_pe","mismatch","conflict","changed_id","not_strong"]{
      let mut negative=facts.clone();let f=negative.iter_mut().find(|f|f.relative==row["maintenance"][0]["path"]).unwrap();
      match mode{"no_pe"=>f.pe_version=false,"mismatch"=>f.installations[0].publisher_agrees=false,"conflict"=>{let mut z=f.installations[0].clone();z.publisher="Other Unknown".into();f.installations.push(z);},"changed_id"=>f.identity.as_mut().unwrap().1="other".into(),"not_strong"=>{f.installations[0].strong=false;f.installations[0].shared_product_concordance=false;},_=>unreachable!()}
      let got=evidence::product_receipts(&prep.input,&negative,&stage,&recognition);
      assert!(got.is_empty()||got[0]["maintenance"].as_array().unwrap().len()==2,"{mode}: {got:?}");
    }
    let mut wrong_link=facts.clone();let f=wrong_link.iter_mut().find(|f|!f.scoped_shortcuts.is_empty()).unwrap();f.scoped_shortcuts[0]["identity"]["file_id"]=json!("wrong_source");
    let got=evidence::product_receipts(&prep.input,&wrong_link,&stage,&recognition);assert_eq!(got[0]["scoped_shortcuts"].as_array().unwrap().len(),1);
    // As demonstrated by the real Windows failure, all actual correlated
    // registry entries have lost unique-entry status. Reject a fabricated
    // uniqueness basis and a direct source-less stage, never promote it.
    let mut forged=recognition.clone();
    for c in forged["candidates"].as_array_mut().unwrap(){for e in c["entries"].as_array_mut().unwrap(){if e["role"]=="primary"{e["source_basis"]=json!("registry_pe_unique_under_complete_scope");}}}
    assert!(evidence::product_receipts(&prep.input,&facts,&stage,&forged).is_empty());
    let mut no_links=facts.clone();for f in &mut no_links{f.trusted_shortcut=false;f.selected_folder_shortcut=false;f.scoped_shortcuts.clear();}
    let mut no_direct=prep.input.clone();let no_stage=evidence::merge_with_menu(&mut no_direct,&no_links,true,true);
    assert!(no_stage.accepted.is_empty());
    attach_product_claims(&mut recognition,proof,false);
    recognition["provider_policy_v1"]=json!({"sources":{"registry":{"status":"complete","reason":"eligible_source_scope_processed"},"pe_version":{"status":"complete","reason":"eligible_source_scope_processed"},"app_paths":{"status":"complete","reason":"eligible_source_scope_processed"},"start_menu":{"status":"not_requested","reason":"user_source_not_selected"},"path":{"status":"not_requested","reason":"path_source_not_enabled"}}});
    std::fs::write(d.join("recognition-test-only.json"),serde_json::to_vec_pretty(&recognition).unwrap()).unwrap();
    println!("R01 {layout}: frozen sidecar -> native merge/recognition/entry receipts, real provider correlation (4 shared-concordance, 0 strong), one product/four roles/two exact links; eight withholding tests.");
  }
 }
}

#[cfg(test)] mod registry_pipeline_bench;

#[cfg(all(test,target_os="linux"))] mod v89_formal_fixture;

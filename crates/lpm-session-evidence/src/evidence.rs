//! Per-observation Windows facts to typed rule signals and scoped normal entries.
//! Unknown and maintenance neighbors never become normal launch targets.
use pandian_recognize_m1_dev::{Candidate,Entry,Evidence,Input,Output,Product};
use std::collections::{BTreeMap,BTreeSet};
use serde_json::{json,Value};

#[derive(Clone,Default)]
pub struct Installation {
    pub root:String,pub key:String,pub strong:bool,pub shared_product_concordance:bool,
    pub product_name:String,pub publisher:String,pub version:String,
    pub name_agrees:bool,pub publisher_agrees:bool,pub version_agrees:bool,pub display_version_compatible:bool,
    pub registrations:usize,pub user_views:usize,pub machine_views:usize,
}
#[derive(Clone,Default)]
pub struct FileEvidence {
    pub relative:String,
    pub identity:Option<(String,String)>,
    pub installations:Vec<Installation>,
    pub pe_version:bool,
    pub scoped_shortcuts:Vec<Value>,
    pub trusted_shortcut:bool,pub menu_preview_positive:bool,pub selected_folder_shortcut:bool,pub menu_user:bool,pub menu_common:bool,
    pub os_launch_exact:bool,pub os_launch_physical:bool,pub os_launch_conflict:bool,
    pub os_launch_user:usize,pub os_launch_machine:usize,
}
/// Internal typed successful nested proof, never supplied by a caller or
/// inferred from directory containment. Issued only by nested_stage after
/// nearest boundary + exact OS source + full ordinary chain adjudication.
#[derive(Clone)]
pub(crate) struct NestedRegistration {
 pub entry:String,pub entry_identity:pandian_recognize_m1_dev::Identity,
 pub product:Product,pub chain:Vec<(String,pandian_recognize_m1_dev::Identity)>,pub source:&'static str,
}
#[derive(Default)]
pub struct Stage {
    pub counts:BTreeMap<&'static str,usize>,
    pub facts:BTreeMap<String,BTreeSet<&'static str>>,
    pub accepted:BTreeMap<String,String>,
    pub products:BTreeSet<String>,pub entry_status:BTreeMap<String,&'static str>,pub per_exe:BTreeMap<String,Value>,
    pub reviews:BTreeSet<String>,
    pub(crate) nested_registration:BTreeMap<String,NestedRegistration>,
}
pub fn count(map:&mut BTreeMap<&'static str,usize>,id:&'static str){*map.entry(id).or_default()+=1}
fn beneath(path:&str,root:&str)->bool{root=="."||path.strip_prefix(root).is_some_and(|s|s.starts_with('/'))}
fn leaf(p:&str)->&str {p.rsplit('/').next().unwrap_or(p)}
fn parent(p:&str)->&str {p.rsplit_once('/').map_or(".",|v|v.0)}
pub(crate) fn maintenance(path:&str)->bool {
    let v=leaf(path).to_ascii_lowercase();
    let mut stems=v.trim_end_matches(".exe").split(|c:char|!c.is_alphanumeric());
    ["unins","uninstall","updat","repair","crashreport","crashpad","setup","installer","git-credential","maintenance"].iter().any(|p|v.starts_with(p))
        || stems.any(|s|matches!(s,"uninstall"|"setup"|"update"|"updater"|"repair"|"crashreporter"|"helper"|"watchdog"|"broker"|"daemon"))
        || ["卸载","更新","安装","修复","崩溃"].iter().any(|s|v.contains(s))
}
pub(crate) fn signal(v:&mut Vec<String>,x:&str){if !v.iter().any(|s|s==x){v.push(x.into())}}
#[cfg(test)]
pub fn merge(input:&mut Input,files:&[FileEvidence],complete_scope:bool)->Stage{
    merge_with_menu(input,files,complete_scope,true)
}
pub(crate) fn merge_with_menu(input:&mut Input,files:&[FileEvidence],complete_scope:bool,menu_enumerated:bool)->Stage{
    let mut stage=Stage::default();
    let ix:BTreeMap<_,_>=input.observations.iter().enumerate().map(|(i,o)|(o.path.clone(),i)).collect();
    let mut scopes:BTreeMap<String,Vec<(&FileEvidence,&Installation)>>=BTreeMap::new();
    for record in files {
        let Some(&file)=ix.get(&record.relative)else{count(&mut stage.counts,"provider_unobserved");continue};
        let o=&input.observations[file];
        if o.kind!="file"||record.identity.is_none()||o.identity.as_ref().map(|i|(&i.volume_id,&i.file_id))!=record.identity.as_ref().map(|i|(&i.0,&i.1)){
            count(&mut stage.counts,"provider_identity_unverified_or_changed");continue
        }
        let mut views_user=0;
        let mut views_machine=0;
        let mut duplicates=0usize;
        for i in &record.installations{
            views_user+=i.user_views;views_machine+=i.machine_views;
            duplicates+=i.registrations.saturating_sub(1);
        }
        stage.per_exe.insert(record.relative.clone(),json!({"provider_state":"observed_reopened",
            "pe_version_present":record.pe_version,"registry_root_match":!record.installations.is_empty(),
            "registry_pe_name_match":record.installations.iter().any(|i|i.name_agrees),
            "registry_pe_publisher_match":record.installations.iter().any(|i|i.publisher_agrees),
            "registry_pe_version_agree":record.installations.iter().any(|i|i.version_agrees),
            "registry_pe_display_version_only_compatible":record.installations.iter().any(|i|i.display_version_compatible&&!i.version_agrees),
            "registry_full_product_agreement_same_record":record.installations.iter().any(|i|i.name_agrees&&i.publisher_agrees&&i.version_agrees),
            "registry_duplicate_registrations":duplicates,"registry_user_view_hits":views_user,"registry_machine_view_hits":views_machine,
            "app_paths_exact_target":record.os_launch_exact,"app_paths_physical_match":record.os_launch_physical,
            "app_paths_cross_scope_conflict":record.os_launch_conflict,"app_paths_user_sources":record.os_launch_user,
            "app_paths_machine_sources":record.os_launch_machine,"static_shortcut_corroboration":record.trusted_shortcut,
            "menu_preview_positive":record.menu_preview_positive,"exclusive_entry_proven":false,
            "explicit_folder_shortcut":record.selected_folder_shortcut,"start_menu_current_user_programs":record.menu_user,
            "start_menu_common_programs":record.menu_common,
            "maintenance_or_auxiliary_hint":maintenance(&record.relative),"scope_complete":complete_scope}));
        let facts=stage.facts.entry(record.relative.clone()).or_default();
        if record.pe_version{facts.insert("pe_version_metadata");}
        if record.os_launch_exact{facts.insert("app_paths_exact_target");}
        if record.os_launch_physical{facts.insert("app_paths_same_physical_file");}
        if record.os_launch_conflict{facts.insert("app_paths_scope_disagreement");}
        if record.selected_folder_shortcut{facts.insert("explicit_folder_shortcut_exact_target");}
        if record.menu_user{facts.insert("current_user_programs_shortcut_exact_target");}
        if record.menu_common{facts.insert("common_programs_shortcut_exact_target");}
        if maintenance(&record.relative){facts.insert("maintenance_name_rejected");}
        if !record.pe_version&&(record.trusted_shortcut||record.os_launch_exact) {
            stage.reviews.insert(parent(&record.relative).into());
        }
        for install in &record.installations {
            let Some(&root)=ix.get(&install.root)else{count(&mut stage.counts,"install_root_unobserved");continue};
            if input.observations[root].kind!="directory"||!beneath(&record.relative,&install.root){
                count(&mut stage.counts,"install_location_unmatched");continue
            }
            scopes.entry(install.root.clone()).or_default().push((record,install));
        }
        if record.installations.is_empty()&&record.pe_version {
            // Product metadata by itself does not authenticate the registration or installation location.
            stage.reviews.insert(parent(&record.relative).into());
        }
    }
    for (root,all) in scopes{
        let facts=stage.facts.entry(root.clone()).or_default();
        facts.insert("registry_scope_observed");
        // Product proof is independent of the primary executable. Fully
        // concordant producer metadata may be shared by several observed
        // binaries of ONE install; this is not evidence for any one entry.
        let complete_identity=|f:&FileEvidence,r:&Installation|f.pe_version&&r.name_agrees&&r.publisher_agrees&&r.version_agrees&&!maintenance(&f.relative);
        let firms=all.iter().filter(|(f,r)|complete_identity(f,r)).map(|(_,r)|r.key.as_str()).collect::<BTreeSet<_>>();
        if firms.len()!=1 {
            let reason=if firms.is_empty(){"registry_pe_not_corroborated"}else{"mixed_registered_product_families"};
            facts.insert(reason);
            stage.entry_status.insert(root.clone(),reason);
            stage.reviews.insert(root);
            continue
        }
        let firm=*firms.iter().next().unwrap();
        let mut choices:BTreeMap<String,(&FileEvidence,&Installation)>=BTreeMap::new();
        for (f,r) in all.iter().copied().filter(|(f,r)|complete_identity(f,r)&&r.key==firm){
            choices.entry(f.relative.clone()).or_insert((f,r));
        }
        let dir=&mut input.observations[ix[&root]];
        signal(&mut dir.signals,"installed");
        facts.insert("registry_pe_installed_product_agreement");
        stage.products.insert(root.clone());
        stage.reviews.remove(&root);
        // No deployment grouping is inferred across installation roots.
        // Keeping distinct roots distinct is safer than name/product equality.
        let shortcuts:Vec<_>=choices.values().copied().filter(|(f,_)|f.trusted_shortcut).collect();
        let app_paths:Vec<_>=choices.values().copied().filter(|(f,_)|f.os_launch_exact&&f.os_launch_physical&&!f.os_launch_conflict).collect();
        let corroborations=choices.values().filter(|(r,_)|r.trusted_shortcut||r.menu_preview_positive
            ||(r.os_launch_exact&&r.os_launch_physical&&!r.os_launch_conflict)).map(|(r,_)|r.relative.as_str()).collect::<BTreeSet<_>>();
        let os_disputed=choices.values().any(|(f,_)|f.os_launch_conflict||(f.os_launch_exact&&!f.os_launch_physical));
        let unique_scope_exe=menu_enumerated&&complete_scope&&input.observations.iter().filter(|o|
            o.kind=="file"&&beneath(&o.path,&root)&&leaf(&o.path).to_ascii_lowercase().ends_with(".exe")&&!maintenance(&o.path)).take(2).count()==1;
        let (selection,status)=if os_disputed||corroborations.len()>1 {(None,"primary_entry_source_conflict")}
            else if app_paths.len()==1 {(app_paths.first().copied(),"app_paths_same_physical_file")}
            else if shortcuts.len()==1 {(shortcuts.first().copied(),if shortcuts[0].0.selected_folder_shortcut&&!shortcuts[0].0.menu_user&&!shortcuts[0].0.menu_common{"explicit_folder_shortcut_exact_target"}else{"selected_safe_shortcut_exact_target"})}
            else if choices.len()==1&&unique_scope_exe&&choices.values().next().is_some_and(|(_,r)|r.strong){
                (choices.values().next().copied(),"complete_scope_unique_installed_executable")
            }else{(None,"product_confirmed_entry_unknown")};
        facts.insert(status);
        stage.entry_status.insert(root.clone(),status);
        for (f,_) in choices.values(){
            if let Some(row)=stage.per_exe.get_mut(&f.relative){
                row["candidate_product_ambiguity"]=json!(corroborations.len()>1||os_disputed||choices.len()>1);
                row["candidate_scope_entry_basis"]=json!(status);
                row["normal_entry_verified"]=json!(selection.is_some_and(|(entry,_)|entry.relative==f.relative));
                row["exclusive_entry_proven"]=json!(selection.is_some_and(|(entry,_)|entry.relative==f.relative)&&status=="complete_scope_unique_installed_executable");
            }
        }
        if let Some((selected,install))=selection {
            let dir=&mut input.observations[ix[&root]];
            signal(&mut dir.signals,"install_entry_agreement");
            if !install.product_name.is_empty()&&!install.publisher.is_empty()&&!install.version.is_empty(){
                dir.product=Some(Product{name:install.product_name.clone(),publisher:install.publisher.clone(),version:install.version.clone(),
                    origin:"uninstall_registry_and_pe".into()});
            }
            let file=&mut input.observations[ix[&selected.relative]];
            signal(&mut file.signals,"daily_entry");
            stage.accepted.insert(root.clone(),selected.relative.clone());
        }
    }
    for root in &stage.reviews{
        if let Some(&i)=ix.get(root){signal(&mut input.observations[i].signals,"plausible_launcher_without_source");}
    }
    for (file,facts) in &stage.facts {
        if facts.contains("maintenance_name_rejected"){
            if let Some(&i)=ix.get(file){signal(&mut input.observations[i].signals,"maintenance_entry");}
        }
    }
    count(&mut stage.counts,"evidence_stage_ran");
    stage.counts.insert("corroborated_primary",stage.accepted.len());
    stage.counts.insert("products_with_corroborated_installation",stage.products.len());
    stage.counts.insert("product_recommended_without_entry",stage.products.len().saturating_sub(stage.accepted.len()));
    stage.counts.insert("exact_approved_entry",stage.accepted.len());
    stage.counts.insert("review_scopes",stage.reviews.len());
    stage
}
pub fn roles(input:&Input,found:&mut Output,stage:&Stage){
    let registry_files=input.observations.iter().filter(|o|o.kind=="file").map(|o|(o.path.as_str(),o)).collect::<BTreeMap<_,_>>();
    for c in &mut found.candidates {
        let normal=stage.accepted.get(&c.path).filter(|_|c.kind=="app"&&c.delivery_form=="installed"&&c.owner.is_none());
        c.entries.retain_mut(|entry|{
            let Some(observed)=registry_files.get(entry.path.as_str())else{return false};
            if normal.is_some_and(|n|n==&entry.path) {entry.role="primary";entry.requires_review=true;return true}
            if maintenance(&entry.path){entry.role="maintenance";entry.requires_review=true;return true}
            if c.kind=="project"&&observed.signals.iter().any(|x|x=="service_entry")&&!leaf(&entry.path).to_ascii_lowercase().ends_with(".exe"){
                entry.role="primary";entry.requires_review=true;return true
            }
            entry.role="unknown";entry.requires_review=true;true
        });
        if let Some(path)=normal{
            if !c.entries.iter().any(|e|e.path==*path){c.entries.push(Entry{path:path.clone(),role:"primary",requires_review:true});}
        }
        if stage.reviews.contains(&c.path)&&normal.is_none(){
            c.tier="pending_review";c.reason="windows_entry_requires_verification";c.requires_review=true;
        }
        if c.kind=="app"&&c.delivery_form=="installed"&&normal.is_none(){
            c.reason=if stage.products.contains(&c.path){"installed_product_confirmed_entry_unverified"}else{"windows_entry_requires_verification"};
            if !stage.products.contains(&c.path){c.tier="pending_review";}
            c.requires_review=true;
        }
    }
    // A scoped registration/PE/shortcut disagreement must be visible even if
    // the declarative core emitted no row (never manufacture a classified app).
    for scope in &stage.reviews{
        if let Some(i)=input.observations.iter().find(|x|x.path==*scope){
            if !found.candidates.iter().any(|c|c.path==*scope){
                found.candidates.push(Candidate{path:scope.clone(),kind:"unknown".into(),delivery_form:"unknown".into(),
                    primary_purpose:"unknown".into(),tier:"pending_review",confidence:0.0,reason:"windows_evidence_unconfirmed",
                    evidence:vec![Evidence{rule:"provider.pending_review".into(),source:"builtin".into(),confidence:0.0,kind:"unknown".into(),delivery:"unknown".into(),pack_id:None,pack_version:None}],
                    entries:vec![],extraction_resource_hints:vec![],owner:None,identity:i.identity.clone(),protected:false,override_retained:false,requires_review:true,
                    invokes_local_runtime:false,declared_evidence:vec![],archive_state:None});
            }
        }
    }
    found.candidates.sort_by(|a,b|a.path.cmp(&b.path));
}

/// Local producer claims only, not authenticated publisher/signature. A
/// registered scope, the selected ordinary PE, and all matching registration
/// records must agree. The caller withholds this private projection on any
/// incomplete selected native-source coverage.
pub(crate) fn product_receipts(input:&Input,files:&[FileEvidence],stage:&Stage,recognition:&Value)->Vec<Value>{
    let mut out=Vec::new();
    let ix=input.observations.iter().map(|x|(x.path.as_str(),x)).collect::<BTreeMap<_,_>>();
    for (base,path) in &stage.accepted {
        if path==base || !beneath(path,base) || maintenance(path) {continue}
        let Some(dir)=ix.get(base.as_str()) else{continue};
        let Some(product)=dir.product.as_ref().filter(|p|p.origin=="uninstall_registry_and_pe") else{continue};
        let Some(file)=ix.get(path.as_str()) else{continue};
        let (Some(root_id),Some(file_id))=(&dir.identity,&file.identity) else{continue};
        if root_id.volume_id!=file_id.volume_id{continue}
        let Some(f)=files.iter().find(|f|f.relative==*path&&f.identity.as_ref().is_some_and(|i|i.0==file_id.volume_id&&i.1==file_id.file_id)) else{continue};
        if !f.pe_version||f.os_launch_conflict{continue}
        let same=|r:&Installation|r.product_name==product.name&&r.publisher==product.publisher&&r.version==product.version;
        let matches=f.installations.iter().filter(|r|r.root==*base).collect::<Vec<_>>();
        let direct=if let [r]=matches.as_slice(){if parent(path)!=base || !(r.strong||r.shared_product_concordance)||!r.name_agrees||!r.publisher_agrees||!r.version_agrees||!same(r){continue}Some(*r)}else if matches.is_empty(){None}else{continue};
        let nested=stage.nested_registration.get(base).filter(|n|n.entry==*path&&n.entry_identity==*file_id&&n.product.name==product.name&&n.product.publisher==product.publisher&&n.product.version==product.version&&n.product.origin==product.origin&&stage.entry_status.get(base)==Some(&n.source));
        if direct.is_none()&&nested.is_none(){continue}
        if direct.is_some()&&nested.is_some(){continue}
        if files.iter().flat_map(|v|&v.installations).filter(|r|r.root==*base).any(|r|!same(r)){continue}
        let candidate=recognition["candidates"].as_array().into_iter().flatten().find(|x|x["path"]==*base&&x["tier"]=="auto_recommended"&&x["kind"]=="app"&&x["delivery_form"]=="installed"&&x["owner"].is_null()&&x["override_retained"]!=true);
        let Some(candidate)=candidate else{continue};
        let Some(entry)=candidate["entries"].as_array().into_iter().flatten().find(|e|e["role"]=="primary"&&e["path"]==*path&&e["identity"]==json!(file_id)&&e["source_basis"].is_string()) else{continue};
        // Ambiguous registry-derived entry uniqueness is never permission to
        // select a primary. Only an exact corroborated independent OS source
        // already selected and identity-bound by the production stage may do so.
        let exact_os=matches!(entry["source_basis"].as_str(),Some("app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut"));
        if let Some(r)=direct {if !r.strong && !(r.shared_product_concordance && exact_os){continue}}
        if nested.is_some()&&!exact_os{continue}
        let mut row=json!({"path":base,"identity":root_id,"entry":path,"entry_identity":file_id,
            "name":product.name,"publisher":product.publisher,"version":product.version,
            "basis":"local_registry_pe_concordance","entry_basis":entry["source_basis"],"publisher_authenticated":false});
        if let Some(n)=nested{
            // This is a typed successful nested proof, not a copy of a direct
            // registry match or a claim that everything within the root is owned.
            row["registration_basis"]=json!("nested_registry_same_scan");
            row["directory_chain"]=json!(n.chain.iter().map(|(path,i)|json!({"path":path,"identity":i})).collect::<Vec<_>>());
        }
        let mut maintenance_entries=Vec::new();let mut shortcuts=Vec::new();
        let mut attach_links=|f:&FileEvidence,ep:&str,identity:&pandian_recognize_m1_dev::Identity,is_maintenance:bool|{
            for l in &f.scoped_shortcuts{
                let Some(p)=l["path"].as_str()else{continue};
                if l["maintenance_hint"]!=is_maintenance{continue}
                let Some(source)=ix.get(p).filter(|o|o.kind=="file"&&o.path.to_ascii_lowercase().ends_with(".lnk"))else{continue};
                if source.identity.as_ref().is_none_or(|i|json!(i)!=l["identity"]){continue}
                shortcuts.push(json!({"path":p,"identity":l["identity"],"size":l["size"],"sha256":l["sha256"],"target":ep,"target_identity":identity,"role":if is_maintenance{"maintenance"}else{"primary"}}));
            }
        };
        attach_links(f,path,file_id,false);
        for e in candidate["entries"].as_array().into_iter().flatten().filter(|e|e["role"]=="maintenance"){
            let Some(ep)=e["path"].as_str().filter(|p|beneath(p,base)&&maintenance(p))else{continue};
            let Some(observation)=ix.get(ep).filter(|v|v.kind=="file")else{continue};
            let Some(id)=observation.identity.as_ref().filter(|i|i.volume_id==root_id.volume_id)else{continue};
            let Some(m)=files.iter().find(|v|v.relative==ep&&v.identity.as_ref().is_some_and(|i|i.0==id.volume_id&&i.1==id.file_id))else{continue};
            let installed=m.installations.iter().filter(|r|r.root==*base).collect::<Vec<_>>();
            let [membership]=installed.as_slice()else{continue};
            if !m.pe_version||!(membership.strong||membership.shared_product_concordance)||!membership.name_agrees||!membership.publisher_agrees||!membership.version_agrees||!same(membership)||m.installations.iter().any(|r|(r.strong||r.shared_product_concordance)&&r.root!=*base){continue}
            maintenance_entries.push(json!({"path":ep,"identity":id,"role":"maintenance","basis":"registry_pe_same_install_maintenance","requires_review":true}));
            attach_links(m,ep,id,true);
        }
        maintenance_entries.sort_by_key(|e|e["path"].as_str().unwrap_or("").to_owned());
        shortcuts.sort_by_key(|e|e["path"].as_str().unwrap_or("").to_owned());
        // Omit empty fields, preserving previously frozen receipts for apps
        // with no newly verified maintenance/shortcut evidence.
        if !maintenance_entries.is_empty(){row["maintenance"]=json!(maintenance_entries);}
        if !shortcuts.is_empty(){row["scoped_shortcuts"]=json!(shortcuts);}
        out.push(row);
    }
    out
}

#[cfg(test)]
mod tests{
    use super::*;
    use pandian_recognize_m1_dev::{recognize,Identity,Observation,ObservationDetails,Rules};
    fn scene()->Input{
        Input{schema_version:"1.0".into(),manual_decisions:vec![],observations:[
            (".","directory"),("source","directory"),("source/real_app.exe","file"),("source/Other.exe","file"),("source/updater.exe","file"),
        ].into_iter().enumerate().map(|(i,(p,k))|Observation{path:p.into(),kind:k.into(),signals:vec![],text:None,references:vec![],
            product:None,details:ObservationDetails::default(),identity:Some(Identity{volume_id:"fixture".into(),file_id:format!("i{i}")})}).collect()}
    }
    fn fact(relative:&str,index:usize,firm:&str,strong:bool,shortcut:bool)->FileEvidence{
        FileEvidence{relative:relative.into(),identity:Some(("fixture".into(),format!("i{index}"))),
            pe_version:true,trusted_shortcut:shortcut,
            installations:vec![Installation{root:"source".into(),key:firm.into(),strong,product_name:"PRIVATE".into(),
                publisher:firm.into(),version:"1.0".into(),name_agrees:strong,publisher_agrees:strong,version_agrees:strong,display_version_compatible:strong,
                registrations:1,user_views:0,machine_views:1,shared_product_concordance:false}],..FileEvidence::default()}
    }
    #[test]
    fn same_folder_other_exe_and_maintenance_never_primary(){
        let mut input=scene();
        let stage=merge(&mut input,&[
            fact("source/real_app.exe",2,"A",true,true),
            fact("source/Other.exe",3,"Other",false,false),
            fact("source/updater.exe",4,"A",true,true),
        ],true);
        let mut out=recognize(&input,&Rules::compile(None).unwrap()).unwrap();
        roles(&input,&mut out,&stage);
        let root=out.candidates.iter().find(|v|v.path=="source").unwrap();
        assert_eq!(root.kind,"app");
        assert_eq!(root.entries.iter().filter(|e|e.role=="primary").map(|e|e.path.as_str()).collect::<Vec<_>>(),["source/real_app.exe"]);
        assert!(root.entries.iter().any(|e|e.path=="source/Other.exe"&&e.role=="unknown"));
        assert!(root.entries.iter().any(|e|e.path=="source/updater.exe"&&e.role=="maintenance"));
    }
    #[test]
    fn ambiguity_weak_signals_partial_scope_and_replaced_identity_never_auto(){
        for (records,complete) in [
            (vec![fact("source/real_app.exe",2,"A",true,true),fact("source/Other.exe",3,"B",true,true)],true),
            (vec![fact("source/real_app.exe",2,"A",false,true)],true),
            (vec![fact("source/real_app.exe",9,"A",true,true)],true),
        ]{
            let mut input=scene();
            let state=merge(&mut input,&records,complete);
            let mut out=recognize(&input,&Rules::compile(None).unwrap()).unwrap();
            roles(&input,&mut out,&state);
            assert!(!out.candidates.iter().any(|c|c.kind=="app"&&c.tier=="auto_recommended"));
            assert!(!out.candidates.iter().flat_map(|c|&c.entries).any(|e|e.role=="primary"));
        }
    }
    #[test]
    fn product_sufficient_without_primary_but_exact_os_match_is_separate() {
        let mut input=scene();
        let file=fact("source/real_app.exe",2,"A",true,false);
        let stage=merge(&mut input,&[file.clone()],false);
        assert!(stage.products.contains("source"));
        assert_eq!(stage.counts["product_recommended_without_entry"],1);
        assert!(stage.accepted.is_empty());
        let mut out=recognize(&input,&Rules::compile(None).unwrap()).unwrap();
        roles(&input,&mut out,&stage);
        let app=out.candidates.iter().find(|c|c.path=="source").unwrap();
        assert_eq!(app.tier,"auto_recommended");
        assert!(!app.entries.iter().any(|e|e.role=="primary"));
        let mut direct=file.clone();direct.os_launch_exact=true;direct.os_launch_physical=true;direct.os_launch_user=1;
        let mut input=scene();
        let stage=merge(&mut input,&[direct.clone()],false);
        assert_eq!(stage.accepted.get("source").map(String::as_str),Some("source/real_app.exe"));
        assert_eq!(stage.counts["exact_approved_entry"],1);
        let mut wrong=direct.clone();wrong.pe_version=false;
        let mut input=scene();let stage=merge(&mut input,&[wrong],true);
        assert!(stage.accepted.is_empty()&&stage.products.is_empty());
        let mut changed=direct.clone();changed.installations[0].version_agrees=false;
        let mut input=scene();let stage=merge(&mut input,&[changed],true);
        assert!(stage.products.is_empty());
        let mut other=fact("source/Other.exe",3,"A",true,true);
        other.os_launch_exact=true;other.os_launch_physical=true;other.os_launch_machine=1;
        let mut input=scene();let stage=merge(&mut input,&[direct.clone(),other],true);
        assert!(stage.products.contains("source")&&stage.accepted.is_empty());
        assert_eq!(stage.entry_status["source"],"primary_entry_source_conflict");
        direct.os_launch_conflict=true;
        let mut input=scene();let stage=merge(&mut input,&[direct],true);
        assert!(stage.products.contains("source")&&stage.accepted.is_empty());
    }

}


#[cfg(test)]
mod partial_menu_tests {
 use super::*;
 use pandian_recognize_m1_dev::{Identity,Observation,ObservationDetails};
 fn input()->Input{
    Input{schema_version:"1.0".into(),manual_decisions:vec![], observations:[(".", "directory", "0"),("A", "directory", "1"),
       ("A/a.exe", "file", "2"),("A/b.exe", "file", "3")].into_iter().map(|(p,k,i)|Observation{path:p.into(),kind:k.into(),signals:vec![],
         identity:Some(Identity{volume_id:"v".into(),file_id:i.into()}),references:vec![],text:None,details:ObservationDetails::default(),product:None}).collect()}}
 fn file(path:&str,id:&str)->FileEvidence{
    FileEvidence{relative:path.into(),identity:Some(("v".into(),id.into())),pe_version:true,
        installations:vec![Installation{root:"A".into(),key:"maker".into(),product_name:"Unrelated Paint".into(),publisher:"Workshop".into(),
         version:"1.2.3.4".into(),strong:true,name_agrees:true,publisher_agrees:true,version_agrees:true,..Default::default()}],..Default::default()}
 }
 #[test]
 fn partial_menu_keeps_exact_app_paths_but_never_proves_exclusivity(){
    let mut f=file("A/a.exe","2");f.os_launch_exact=true;f.os_launch_physical=true;
    let plan=merge_with_menu(&mut input(),&[f.clone(),file("A/b.exe","3")],true,false);
    assert_eq!(plan.accepted["A"],"A/a.exe");
    assert_eq!(plan.per_exe["A/a.exe"]["exclusive_entry_proven"],false);
    let mut alternate=file("A/b.exe","3");alternate.menu_preview_positive=true;
    assert!(!merge_with_menu(&mut input(),&[f,alternate],true,false).accepted.contains_key("A"));
 }
 #[test]
 fn partial_menu_never_promotes_menu_only_or_single_visible_exe(){
    let mut f=file("A/a.exe","2");f.menu_preview_positive=true;
    let mut one=input();one.observations.pop();
    let plan=merge_with_menu(&mut one,&[f],true,false);
    assert!(plan.products.contains("A"));
    assert!(!plan.accepted.contains_key("A"));
    assert_eq!(plan.counts["product_recommended_without_entry"],1);
 }
}

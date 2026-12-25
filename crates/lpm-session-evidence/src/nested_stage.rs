//! Trusted native facts only. Tests can inject the same typed capture, but CLI
//! users cannot provide a provider payload or seed an entry from expected labels.
use crate::{evidence::{self,Stage},native_stage::{Capture,under},nested_proof as proof};
use pandian_recognize_m1_dev::{Input,Product};
use serde_json::json;
use std::{collections::{BTreeMap,BTreeSet},path::Path};

fn parent(p:&str)->&str {p.rsplit_once('/').map_or(".",|(base,_)|base)}
fn id(vol:&str,file:&str)->Option<proof::FileId>{
    // Explicit Linux test-only native observation seam; numeric actual
    // dev/ino identities preserve physical equality in the test. Production
    // Windows always requires the win- prefix and no Linux provider is added.
    #[cfg(all(test,target_os="linux"))] let raw=vol.strip_prefix("win-").or_else(||vol.strip_prefix("dev-"))?;
    #[cfg(not(all(test,target_os="linux")))] let raw=vol.strip_prefix("win-")?;
    let v=u64::from_str_radix(raw,16).ok()?;
    let f=u128::from_str_radix(file,16).ok()?;
    (f!=0).then_some(proof::FileId{volume:v,file:f})
}
fn version(s:&str)->Option<[u16;4]> {
    let mut v=[0;4];let mut n=0;
    for (i,p) in s.split('.').enumerate(){
        if i>=4||p.is_empty()||!p.bytes().all(|b|b.is_ascii_digit()){return None}
        v[i]=p.parse().ok()?;n+=1;
    }
    (n>0&&v!=[0;4]).then_some(v)
}
fn product(name:&str,publisher:&str,v:&str)->Option<proof::Product> {
    let valid=|s:&str|!s.is_empty()&&s.len()<=512&&s.trim()==s&&!s.chars().any(char::is_control);
    (valid(name)&&valid(publisher)).then_some(proof::Product{name:name.to_owned(),publisher:publisher.to_owned(),version:version(v)?})
}
fn code(e:&proof::Withheld)->&'static str{
    use proof::Withheld::*;
    match e {IncompleteScope=>"incomplete_scope_or_provider",InvalidScope=>"unverified_scope_identity",InvalidEntry=>"unverified_or_aliased_executable",
        UnverifiedLaunch=>"no_exact_independent_os_launch",SourceConflict=>"os_source_conflict",BrokenChain=>"unverified_or_cross_volume_parent_chain",
        Boundary=>"independent_or_conflicting_product_boundary",NotRegistered=>"no_verified_registered_ancestor",IdentityMismatch=>"registered_directory_identity_changed",
        ProductMismatch=>"registry_pe_product_publisher_version_mismatch",CompetingEntries=>"multiple_credible_entries"}
}
pub fn apply(root:&Path,capture:&Capture,input:&mut Input,stage:&mut Stage,complete:bool,coverage:&[(String,&'static str)]){
    if capture.facts.is_empty(){return}
    let ix:BTreeMap<String,usize>=input.observations.iter().enumerate().map(|(i,o)|(o.path.clone(),i)).collect();
    let checked:BTreeMap<_,_>=capture.checked_dirs.iter().filter_map(|d|Some((under(&d.path,root)?,id(&d.volume_id,&d.file_id)?))).collect();
    let mut reg:BTreeMap<String,Vec<_>>=BTreeMap::new();
    let mut unresolved_registration=false;
    for r in &capture.registry{
        if let Some(p)=under(&r.install_root,root).filter(|p|ix.contains_key(p.as_str())){reg.entry(p).or_default().push(r);}else{unresolved_registration=true;}
    }
    // .git contents are never read. A visible private metadata entry or
    // independently recognized project structure is enough to withhold.
    let git:BTreeSet<String>=coverage.iter().filter(|(_,s)|*s=="private_git_metadata_not_read").map(|(p,_)|parent(p)).chain(
        input.observations.iter().filter(|p|p.path.rsplit('/').next().is_some_and(|n|n.eq_ignore_ascii_case(".git"))).map(|p|parent(&p.path))).map(str::to_owned).collect();
    let dirs=input.observations.iter().enumerate().filter_map(|(n,o)|{
        if o.kind!="directory"{return None}
        let physical=o.identity.as_ref().and_then(|v|id(&v.volume_id,&v.file_id))?;
        let mut product_rows=reg.get(&o.path).into_iter().flatten().map(|r|{
            if r.system_component {return None}
            product(&r.name,r.publisher.as_deref()?,r.version.as_deref()?)
        });
        let first=product_rows.next();
        let boundary=if git.contains(o.path.as_str())||o.details.git.is_some()||o.signals.iter().any(|s|matches!(s.as_str(),"node_service"|"python_service"|"go_workspace"|"csharp_solution"|"environment")){
            proof::Boundary::IndependentGitOrProduct
        }else{match first {
            None=>proof::Boundary::Clear,
            Some(Some(p)) if product_rows.all(|q|q.as_ref()==Some(&p))=>{
                proof::Boundary::Registered(proof::Registered{pinned_root:physical.clone(),product:p})},
            _=>proof::Boundary::ConflictOrUnknown,
        }};
        Some(proof::Directory{id:n as u32,parent:if o.path=="."{None}else{ix.get(parent(&o.path)).map(|v|*v as u32)},
            ordinary_rechecked:checked.get(&o.path)==Some(&physical),pinned:physical,boundary})
    }).collect();
    let mut analyzed=Vec::new();
    let mut attempted=BTreeSet::new();
    let mut preview_only=BTreeSet::new();
    for record in &capture.facts{
        let Some(&n)=ix.get(record.relative.as_str())else{continue};
        let mut p=parent(&record.relative);
        let mut nested=false;
        while p!="."{
            p=parent(p);
            if reg.contains_key(p){nested=true;break}
        }
        if let Some(row)=stage.per_exe.get_mut(&record.relative){
            row["nested_eligible_for_check"]=json!(nested);
            row["nested_same_scan_chain_observed"]=json!(capture.anchored.contains(&record.relative));
            row["nested_user_preference_used"]=json!(false);
            if !nested{
                row["nested_entry_status"]=json!(if unresolved_registration{"unresolved_registry_location_spelling"}else{"no_observed_registered_ancestor"});
            }
        }
        if nested{attempted.insert(n as u32);}
        let Some(&pid)=ix.get(parent(&record.relative))else{continue};
        let Some(physical)=record.identity.as_ref().and_then(|(v,f)|id(v,f))else{continue};
        let observed=input.observations[n].identity.as_ref().and_then(|i|id(&i.volume_id,&i.file_id));
        let pe=capture.pe.get(&record.relative).and_then(|v|product(v.product_name.as_deref()?,v.company_name.as_deref()?,v.product_version.as_deref()?));
        if record.menu_preview_positive&&!(record.os_launch_exact&&record.os_launch_physical&&!record.os_launch_conflict){
            preview_only.insert(n as u32);
        }
        let os=if record.os_launch_conflict || record.os_launch_exact&&!record.os_launch_physical {proof::OsEvidence::Conflict}
          else if record.os_launch_exact&&record.os_launch_physical {proof::OsEvidence::Confirmed{source:proof::OsSource::AppPathsExact,target_node:n as u32,pinned_target:physical.clone()}}
          else if record.menu_user||record.menu_common||record.selected_folder_shortcut||record.menu_preview_positive {proof::OsEvidence::Confirmed{source:proof::OsSource::StaticStartMenu,target_node:n as u32,pinned_target:physical.clone()}}
          else {proof::OsEvidence::Missing};
        analyzed.push(proof::Executable{id:n as u32,parent:pid as u32,pinned:physical.clone(),ordinary_rechecked:observed.as_ref()==Some(&physical)&&capture.anchored.contains(&record.relative),
            non_maintenance_confirmed:!evidence::maintenance(&record.relative),
            pe:pe.unwrap_or(proof::Product{name:String::new(),publisher:String::new(),version:[0;4]}),os});
    }
    let mut results=BTreeMap::new();
    let factory=if !complete||!capture.coverage_complete||unresolved_registration{Err(proof::Withheld::IncompleteScope)}else{
        checked.get(".").zip(ix.get(".")).map(|(physical,n)|proof::Scope{root:*n as u32,pinned_root:physical.clone(),complete:true,directories:dirs}).ok_or(proof::Withheld::InvalidScope)
    };
    let result=match factory.as_ref(){
        Ok(scope)=>proof::Adapter::new(scope).map(|a|a.prove(&analyzed)),
        Err(err)=>Err(err.clone()),
    };
    let path_at=|n:u32| input.observations.get(n as usize).map(|o|o.path.clone());
    // Persist edits outside the borrowed observation index/paths.
    let mut changes=Vec::new();
    for n in attempted{
        let Some(path)=path_at(n) else{continue};
        let result=result.as_ref().map_err(Clone::clone).and_then(|r|r.get(&n).cloned().unwrap_or(Err(proof::Withheld::InvalidEntry)));
        let (status,source)=match result{
            Ok(p)=>{
                let Some(base)=path_at(p.install) else{continue};
                if preview_only.contains(&n){("partial_menu_positive_preview_only",None)}
                else if base==parent(&path){("nearest_is_direct_installation",None)}
                else if stage.accepted.get(&base).is_some_and(|existing|existing!=&path) {
                    results.insert(base.clone(),());
                    ("competing_direct_entry",None)
                }else{
                    let actual=capture.facts.iter().find(|x|x.relative==path);
                    let source=match p.source {
                        proof::OsSource::AppPathsExact=>"app_paths_same_physical_file",
                        proof::OsSource::StaticStartMenu if actual.is_some_and(|r|r.menu_user)=>"start_menu_current_user_programs",
                        proof::OsSource::StaticStartMenu if actual.is_some_and(|r|r.menu_common)=>"start_menu_common_programs",
                        _=>"explicit_folder_shortcut_exact_target",
                    };
                    // Capture the exact upward chain certified by the existing
                    // adapter. Each node must be an observed, rechecked ordinary
                    // directory with the same actual identity, not a path guess.
                    let mut chain=Vec::new();let mut current=parent(&path);let mut valid=true;
                    loop {
                        let Some(o)=ix.get(current).and_then(|i|input.observations.get(*i)) else{valid=false;break};
                        let Some(identity)=o.identity.as_ref() else{valid=false;break};
                        if o.kind!="directory"||checked.get(current)!=id(&identity.volume_id,&identity.file_id).as_ref(){valid=false;break}
                        chain.push((current.to_owned(),identity.clone()));
                        if current==base{break}
                        if current=="."||chain.len()>=128{valid=false;break}
                        current=parent(current);
                    }
                    if !valid||chain.len()<2{("unverified_or_cross_volume_parent_chain",None)}else{
                        chain.reverse();
                        let Some(identity)=input.observations[n as usize].identity.clone()else{continue};
                        let Some(registration)=reg.get(&base).and_then(|r|r.first())else{continue};
                        let producer=Product{name:registration.name.clone(),publisher:registration.publisher.clone().unwrap_or_default(),version:registration.version.clone().unwrap_or_default(),origin:"uninstall_registry_and_pe".into()};
                        let witness=evidence::NestedRegistration{entry:path.clone(),entry_identity:identity,product:producer,chain,source};
                        changes.push((p.install as usize,n as usize,base,path.clone(),source,witness));
                        ("proved_current_scan",Some(source))
                    }
                }
            },
            Err(e)=>{
                if e==proof::Withheld::CompetingEntries{
                    let mut p=parent(&path);
                    loop{
                        if reg.contains_key(p){if stage.accepted.contains_key(p){results.insert(p.to_owned(),());}break;}
                        if p=="."{break}
                        p=parent(p);
                    }
                }
                (code(&e),None)
            }
        };
        evidence::count(&mut stage.counts,"nested_eligible_or_checked");
        evidence::count(&mut stage.counts,status);
        if let Some(row)=stage.per_exe.get_mut(&path){
            row["nested_entry_status"]=json!(status);
            row["nested_entry_source"]=json!(source);
            row["nested_user_preference_used"]=json!(false);
        }
    }
    // A conflicting direct proof may already have been provisionally assigned
    // by the legacy direct stage. Remove it before the same engine/ledger run.
    for (base,()) in results{
        let Some(p)=stage.accepted.remove(&base)else{continue};
        if let Some(f)=ix.get(p.as_str()){input.observations[*f].signals.retain(|v|v!="daily_entry");}
        if let Some(f)=ix.get(base.as_str()){input.observations[*f].signals.retain(|v|v!="install_entry_agreement");}
        if let Some(r)=stage.per_exe.get_mut(&p){r["normal_entry_verified"]=json!(false);}
        stage.entry_status.insert(base,"competing_nested_and_direct_entry");
    }
    for (d,e,base,path,source,witness) in changes{
        evidence::signal(&mut input.observations[d].signals,"installed");
        evidence::signal(&mut input.observations[d].signals,"install_entry_agreement");
        evidence::signal(&mut input.observations[e].signals,"daily_entry");
        if let Some(r)=reg.get(&base).and_then(|v|v.first()){
            input.observations[d].product=Some(Product{name:r.name.clone(),publisher:r.publisher.clone().unwrap_or_default(),
                version:r.version.clone().unwrap_or_default(),origin:"uninstall_registry_and_pe".into()});
        }
        stage.reviews.remove(&base);
        // This parent was previously proposed solely from PE with no registered
        // parent; remove the weaker duplicate only where no independent structure exists.
        stage.reviews.remove(parent(&path));
        stage.products.insert(base.clone());
        stage.accepted.insert(base.clone(),path.clone());
        stage.nested_registration.insert(base.clone(),witness);
        stage.entry_status.insert(base.clone(),source);
        stage.facts.entry(base).or_default().insert("registered_ancestor_same_scan");
        stage.facts.entry(path.clone()).or_default().insert(source);
        if let Some(r)=stage.per_exe.get_mut(&path){r["normal_entry_verified"]=json!(true);}
    }
    stage.counts.insert("corroborated_primary",stage.accepted.len());
    stage.counts.insert("exact_approved_entry",stage.accepted.len());
    stage.counts.insert("products_with_corroborated_installation",stage.products.len());
    stage.counts.insert("product_recommended_without_entry",stage.products.len().saturating_sub(stage.accepted.len()));
    stage.counts.insert("review_scopes",stage.reviews.len());
}

/// An entry proof is not an independent asset if the actual rule projection
/// suppressed the root or assigned an owner. Do not award that proof in JSONL.
pub fn confirm_projection(found:&pandian_recognize_m1_dev::Output,stage:&mut Stage){
    let unsupported=stage.accepted.iter()
        .filter(|(base,_)|stage.facts.get(*base).is_some_and(|r|r.contains("registered_ancestor_same_scan")))
        .filter(|(base,path)| !found.candidates.iter().any(|c|c.path.as_str()==base.as_str()&&c.kind=="app"&&c.owner.is_none()
            && c.entries.iter().any(|e|e.path.as_str()==path.as_str()&&e.role=="primary")))
        .map(|(base,path)|(base.clone(),path.clone())).collect::<Vec<_>>();
    for (base,path) in unsupported{
        stage.accepted.remove(&base);
        stage.nested_registration.remove(&base);
        stage.entry_status.insert(base,"nested_withheld_by_candidate_projection");
        if let Some(row)=stage.per_exe.get_mut(&path){
            row["nested_entry_status"]=json!("nested_withheld_by_candidate_projection");
            row["normal_entry_verified"]=json!(false);
        }
        evidence::count(&mut stage.counts,"nested_withheld_by_candidate_projection");
        if let Some(n)=stage.counts.get_mut("proved_current_scan"){*n=n.saturating_sub(1);}
    }
    stage.counts.insert("corroborated_primary",stage.accepted.len());
    stage.counts.insert("exact_approved_entry",stage.accepted.len());
    stage.counts.insert("product_recommended_without_entry",stage.products.len().saturating_sub(stage.accepted.len()));
}

#[cfg(all(test,target_os="linux"))]
mod tests {
    use super::*;
    use crate::evidence::FileEvidence;
    use pandian_m1_win_providers::{ObservedDir,RegistryFact,VersionEvidence};
    use pandian_recognize_m1_dev::{Identity,Observation,ObservationDetails,Rules,recognize};

    fn scene()->(Input,Capture) {
        let root=Path::new("/PLANTED_TEST");
        let rows=[(".",1,"directory"),("Suite",2,"directory"),("Suite/bin",3,"directory"),("Suite/bin/Main.exe",4,"file"),
            ("Another",5,"directory"),("Another/bin",6,"directory"),("Another/bin/Main.exe",7,"file"),("Suite/bin/Assist.exe",8,"file")];
        let ident=|n|Identity{volume_id:"win-00001337".into(),file_id:format!("{n:016x}")};
        let obs=rows.into_iter().map(|(p,n,k)|Observation{path:p.into(),kind:k.into(),signals:vec![],text:None,
            references:vec![],identity:Some(ident(n)),details:ObservationDetails::default(),product:None}).collect();
        let mut capture=Capture{coverage_complete:true,..Default::default()};
        for (p,n,k) in rows{
            let i=ident(n);
            if k=="directory"{capture.checked_dirs.push(ObservedDir{path:if p=="."{root.to_path_buf()}else{root.join(p)},volume_id:i.volume_id,file_id:i.file_id});}
            else{
                let app=p!="Suite/bin/Assist.exe";
                capture.facts.push(FileEvidence{relative:p.into(),identity:Some((i.volume_id,i.file_id)),pe_version:true,
                    os_launch_exact:app,os_launch_physical:app,..Default::default()});
                capture.pe.insert(p.into(),VersionEvidence{product_name:Some("Orchard Canvas".into()),company_name:Some("Ivory Lab".into()),
                    product_version:Some("1.2.3.4".into()),file_version:None});
                capture.anchored.insert(p.into());
            }
        }
        for p in ["Suite","Another"]{
            capture.registry.push(RegistryFact{install_root:root.join(p),name:"Orchard Canvas".into(),publisher:Some("Ivory Lab".into()),
                version:Some("1.2.3.4".into()),view:"hklm64",system_component:false});
        }
        (Input{schema_version:"1.0".into(),observations:obs,manual_decisions:vec![]},capture)
    }
    fn stage(i:&mut Input,c:&Capture,complete:bool,coverage:&[(String,&'static str)])->Stage{
        let mut s=crate::native_stage::apply(c,i,complete);
        apply(Path::new("/PLANTED_TEST"),c,i,&mut s,complete,coverage);
        s
    }
    #[test]
    fn identical_names_and_products_distinct_roots_reach_authoritative_engine(){
        let (mut i,c)=scene();let mut s=stage(&mut i,&c,true,&[]);
        let mut out=recognize(&i,&Rules::compile(None).unwrap()).unwrap();
        evidence::roles(&i,&mut out,&s);
        confirm_projection(&out,&mut s);
        for n in ["Suite","Another"]{
            let asset=out.candidates.iter().find(|a|a.path==n).expect("recognized installation");
            assert!(asset.owner.is_none());
            assert_eq!((asset.kind.as_str(),asset.tier),("app","auto_recommended"));
            let e=asset.entries.iter().find(|e|e.role=="primary").expect("approved entry");
            assert_eq!(e.path,format!("{n}/bin/Main.exe"));
            assert_eq!(s.accepted[n],e.path);
        }
    }
    #[test]
    fn forced_owner_cannot_elevate_outer_candidate_or_anonymous_entry(){
        let (mut i,c)=scene();let mut s=stage(&mut i,&c,true,&[]);
        let mut out=recognize(&i,&Rules::compile(None).unwrap()).unwrap();
        out.candidates.iter_mut().find(|r|r.path=="Suite").unwrap().owner=Some("Another".into());
        evidence::roles(&i,&mut out,&s);
        confirm_projection(&out,&mut s);
        assert!(!s.accepted.contains_key("Suite"));
        assert!(s.accepted.contains_key("Another"));
        assert_eq!(s.per_exe["Suite/bin/Main.exe"]["normal_entry_verified"],false);
        assert!(!out.candidates.iter().find(|r|r.path=="Suite").unwrap().entries.iter().any(|entry|entry.role=="primary"));
    }
    #[test]
    fn weak_source_changed_chain_partial_wrong_version_nearest_conflict_and_independent_boundary(){
        for (case,expected) in [
            ("weak","no_exact_independent_os_launch"),
            ("missing_guard","unverified_or_aliased_executable"),
            ("partial","incomplete_scope_or_provider"),
            ("other_version","registry_pe_product_publisher_version_mismatch"),
            ("ambiguity","multiple_credible_entries"),
            ("git","independent_or_conflicting_product_boundary"),
            ("case_unknown","incomplete_scope_or_provider")
        ]{
            let (mut i,mut c)=scene();
            let mut cov=vec![];
            match case {
                "weak"=>c.facts[0].os_launch_exact=false,
                "missing_guard"=>{c.anchored.remove("Suite/bin/Main.exe");},
                "other_version"=>{c.pe.get_mut("Suite/bin/Main.exe").unwrap().product_version=Some("2.2.3.4".into());},
                "ambiguity"=>{c.facts[2].menu_user=true;},
                "git"=>cov.push(("Suite/bin/.git".into(),"private_git_metadata_not_read")),
                "case_unknown"=>{let mut r=c.registry[0].clone();r.install_root="/PLANTED_TEST/sUITE/bin".into();c.registry.push(r);},
                _=>()
            }
            let s=stage(&mut i,&c,case!="partial",&cov);
            assert!(!s.accepted.contains_key("Suite"),"{case}");
            assert_eq!(s.per_exe["Suite/bin/Main.exe"]["nested_entry_status"],expected,"{case}");
            assert!(!i.observations.iter().find(|r|r.path=="Suite/bin/Main.exe").unwrap().signals.iter().any(|v|v=="daily_entry"));
        }
    }
}

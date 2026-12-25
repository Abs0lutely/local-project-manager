use std::{collections::{BTreeMap,BTreeSet},path::{Path,PathBuf}};

pub const MAX_INPUT:usize=512;
pub const MAX_SHORTCUT_DIRS:usize=16;
pub const MAX_SCOPED_SHORTCUTS:usize=256;

#[derive(Clone)]
pub struct ObservedFile{
    pub path:PathBuf,pub parent:PathBuf,pub volume_id:String,pub file_id:String,pub size:u64,
}
#[derive(Clone)]
pub struct ObservedDir {pub path:PathBuf,pub volume_id:String,pub file_id:String}
pub struct Request{
    pub root:PathBuf,pub directories:Vec<ObservedDir>,pub inputs:Vec<ObservedFile>,pub shortcut_dirs:Vec<PathBuf>,pub shortcut_inputs:Vec<ObservedFile>,pub shortcut_inputs_incomplete:bool,pub include_user_sources:bool,
}
#[derive(Clone,Default,PartialEq,Eq)]
pub struct VersionEvidence{
    pub product_name:Option<String>,pub company_name:Option<String>,
    pub file_version:Option<String>,pub product_version:Option<String>,
}
#[derive(Clone)]
pub struct RegistryFact{
    pub install_root:PathBuf,pub name:String,pub publisher:Option<String>,pub version:Option<String>,
    pub view:&'static str,pub system_component:bool,
}
#[derive(Clone)]
pub struct RegistryEvidence{
    pub install_root:PathBuf,pub name:String,pub publisher:Option<String>,pub version:Option<String>,
    pub views:Vec<&'static str>,pub strong:bool,pub shared_product_concordance:bool,pub system_component:bool,
    pub pe_name_agrees:bool,pub pe_publisher_agrees:bool,pub pe_version_agrees:bool,pub pe_display_version_compatible:bool,pub duplicate_observations:usize,
}
#[derive(Clone)]
pub struct ShortcutEvidence{
    pub source_path:PathBuf,pub source_identity:Option<(String,String)>,pub source_receipt:Option<(u64,String)>,pub reliable:bool,pub maintenance_name_hint:bool,
}
#[derive(Clone)]
pub struct Match{
    pub path:PathBuf,pub volume_id:String,pub file_id:String,
    pub pe:Option<VersionEvidence>,pub pe_read_attempted:bool,pub installed:Vec<RegistryEvidence>,
    pub shortcuts:Vec<ShortcutEvidence>,pub path_membership:bool,pub app_paths:app_paths::Evidence,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Reason{pub code:&'static str,pub count:usize}
#[derive(Default,Clone)]
pub struct Report{pub records:Vec<Match>,pub unavailable:Vec<Reason>,pub checked_dirs:Vec<ObservedDir>,pub scoped_registry:Vec<RegistryFact>,pub anchored_exes:BTreeSet<PathBuf>,pub registry_counts:BTreeMap<&'static str,usize>}
#[derive(Default)]
pub struct Capture {
    pub files:Vec<FileEvidence>,pub checked_dirs:Vec<ObservedDir>,pub anchored_exes:BTreeSet<PathBuf>,
    pub registry:Vec<RegistryFact>,
    pub shortcuts:Vec<ShortcutFact>,
    pub path_dirs:Vec<PathBuf>,
    pub app_paths:Vec<app_paths::Fact>,
    pub issues:Vec<Reason>,pub registry_counts:BTreeMap<&'static str,usize>,
}
pub struct FileEvidence{
    pub path:PathBuf,pub volume_id:String,pub file_id:String,pub size:u64,pub pe:Option<VersionEvidence>,pub pe_read_attempted:bool,
}
pub struct ShortcutFact{
    pub source_path:PathBuf,pub source_identity:Option<(String,String)>,pub source_receipt:Option<(u64,String)>,pub target_path:PathBuf,pub volume_id:String,pub file_id:String,
}

pub mod pe;
pub mod app_paths;
mod registry_index;
#[cfg(windows)]
mod win;

fn token(s:&str)->bool{
    !s.is_empty()&&s.len()<=96&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
}
fn component(s:&str)->bool{
    if s.is_empty()||s=="."||s==".."||s.len()>255||s.ends_with(['.',' '])||
        s.chars().any(|c|c.is_control()||matches!(c,'\\'|'/'|':'|'%'|'*'|'?'|'<'|'>'|'|'|'"')){return false;}
    let stem=s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    !["CON","PRN","AUX","NUL","CLOCK$","CONIN$","CONOUT$"].contains(&stem.as_str())
        &&!(stem.chars().count()==4&&(stem.starts_with("COM")||stem.starts_with("LPT"))
            &&stem.chars().last().is_some_and(|c|c.is_ascii_digit()||matches!(c,'¹'|'²'|'³')))
}
fn key(path:&Path)->Option<String>{
    let raw=path.to_str()?;
    let raw=raw.strip_prefix(r"\\?\").unwrap_or(raw);
    let input=raw.replace('\\',"/");
    let b=input.as_bytes();
    let drive=b.first().filter(|b|b.is_ascii_alphabetic())?;
    if &b.get(1..3)?!=b":/"||input.len()>32760{return None;}
    let trail=input[3..].trim_end_matches('/');
    if !trail.is_empty()&&!trail.split('/').all(component){return None;}
    Some(format!("{}:/{}",(*drive as char).to_ascii_lowercase(),trail.to_ascii_lowercase()))
}
fn within(child:&str,parent:&str)->bool {
    child==parent||child.strip_prefix(parent).is_some_and(|rest|
        if parent.ends_with('/') {!rest.is_empty()}else{rest.starts_with('/')})
}
fn parent_key(path:&str)->Option<String>{
    let (p,_)=path.rsplit_once('/')?;
    Some(if p.len()==2{format!("{p}/")}else{p.to_owned()})
}
fn bounded_text(s:&str)->Option<String>{
    let s=s.trim();
    if s.is_empty()||s.len()>512||s.chars().any(char::is_control){return None;}
    Some(s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase())
}
fn same(a:&str,b:&str)->bool{
    bounded_text(a).zip(bounded_text(b)).is_some_and(|(a,b)|a==b)
}
fn numbers(s:&str)->Option<[u16;4]>{
    let mut n=[0;4];let p=s.trim().split('.').collect::<Vec<_>>();
    if p.is_empty()||p.len()>4{return None;}
    for (idx,s) in p.iter().enumerate(){
        if s.is_empty()||!s.bytes().all(|b|b.is_ascii_digit()){return None;}
        n[idx]=s.parse().ok()?;
    }
    Some(n)
}
fn same_version(a:&str,b:&str)->bool{
    same(a,b)||numbers(a).zip(numbers(b)).is_some_and(|(a,b)|a==b)
}
fn reason(report:&mut Report,code:&'static str,count:usize){
    if count==0{return;}
    if let Some(x)=report.unavailable.iter_mut().find(|r|r.code==code){x.count=x.count.saturating_add(count);}
    else{report.unavailable.push(Reason{code,count});}
}
fn maintenance(path:&str)->bool{
    let name=path.rsplit('/').next().unwrap_or_default();
    ["uninstall","unins","repair","update","crashreport","remove","卸载","更新","升级","修复","崩溃"].iter().any(|s|name.starts_with(s))
}
fn allowed_view(v:&str)->bool{["hkcu32","hkcu64","hklm32","hklm64"].contains(&v)}
#[derive(Clone,Default)]
pub struct RegistrySession { records:BTreeMap<String,Vec<RegistryFact>>,issues:Vec<Reason> }
pub fn prepare_registry(requests:&[Request])->RegistrySession{
    #[cfg(windows)] {win::registry_session(requests)}
    #[cfg(not(windows))] {let _=requests;RegistrySession::default()}
}
pub fn collect_session(request:&Request,registry:&RegistrySession)->Report{
    #[cfg(windows)] {correlate(request,win::capture(request,Some(registry)))}
    #[cfg(not(windows))] {let _=registry;collect(request)}
}
pub fn collect(request:&Request)->Report{
    #[cfg(windows)] { correlate(request,win::capture(request,None)) }
    #[cfg(not(windows))] {let _=request;Report{
        unavailable:vec![Reason{code:"windows_provider_unavailable",count:1}],..Report::default()}}
}
pub fn correlate(request:&Request,capture:Capture)->Report{
    let mut output=Report::default();
    let Some(root)=key(&request.root)else{reason(&mut output,"selected_root_not_local_absolute",1);return output;};
    if request.inputs.len()>MAX_INPUT||request.shortcut_dirs.len()>MAX_SHORTCUT_DIRS||request.shortcut_inputs.len()>MAX_SCOPED_SHORTCUTS||request.shortcut_inputs_incomplete{
        reason(&mut output,"source_budget",1);
    }
    for issue in capture.issues{reason(&mut output,issue.code,issue.count);}
    output.registry_counts=capture.registry_counts;
    let mut observed_ancestors=BTreeSet::new();
    let observed_dirs:BTreeSet<_>=request.directories.iter().filter_map(|d|key(&d.path)).filter(|k|within(k,&root)).collect();
    for o in request.inputs.iter().take(MAX_INPUT){let Some(k)=key(&o.path).filter(|k|within(k,&root)&&k.ends_with(".exe"))else{continue};let mut next=parent_key(&k);while let Some(p)=next{if !within(&p,&root)||!observed_ancestors.insert(p.clone())||p==root{break}next=parent_key(&p);}}
    observed_ancestors.retain(|p|observed_dirs.contains(p));
    let mut index=registry_index::Index::build(&root,&observed_ancestors,if request.include_user_sources{&capture.registry}else{&[]});
    let verified=registry_index::verified_parents(&request.directories,&capture.checked_dirs);
    output.registry_counts.insert("registry_index_capture_rows",capture.registry.len());
    output.registry_counts.insert("registry_index_build_examined",index.examined);
    output.registry_counts.insert("registry_index_distinct_roots",index.buckets.len());
    reason(&mut output,"registry_index_capture_budget",usize::from(index.overflow));
    reason(&mut output,"registry_index_bucket_budget",index.oversized);
    reason(&mut output,"registry_provider_partial_scope",index.unobserved);
    reason(&mut output,"registry_provider_partial_invalid_fact",index.invalid);
    output.checked_dirs=capture.checked_dirs;output.anchored_exes=capture.anchored_exes;
    output.scoped_registry=std::mem::take(&mut index.scoped);
    let app_claims=app_paths::claims(capture.app_paths);
    let mut pinned=BTreeMap::new();
    let mut duplicates=BTreeSet::new();
    for e in capture.files.into_iter().take(MAX_INPUT){
        let Some(p)=key(&e.path).filter(|p|within(p,&root))else{continue;};
        if pinned.insert(p.clone(),e).is_some(){duplicates.insert(p);}
    }
    let allowed_shortcuts:BTreeSet<_>=request.shortcut_dirs.iter().take(MAX_SHORTCUT_DIRS).filter_map(|p|key(p)).collect();
    let scoped_shortcuts:BTreeMap<_,_>=request.shortcut_inputs.iter().take(MAX_SCOPED_SHORTCUTS).filter_map(|o|Some((key(&o.path)?.to_owned(),((o.volume_id.clone(),o.file_id.clone()),o.size)))).collect();
    let path_dirs:BTreeSet<_>=if request.include_user_sources {capture.path_dirs.iter().take(256).filter_map(|p|key(p)).filter(|p|within(p,&root)).collect()}else{BTreeSet::new()};
    let mut observed=BTreeMap::new();
    for o in request.inputs.iter().take(MAX_INPUT) {
        if let Some(k)=key(&o.path){*observed.entry(k).or_insert(0usize)+=1;}
    }
    for o in request.inputs.iter().take(MAX_INPUT){
        let Some(k)=key(&o.path).filter(|p|p.ends_with(".exe")&&within(p,&root)&&p!=&root)else{continue;};
        let Some(parent)=key(&o.parent).filter(|p|parent_key(&k).as_ref()==Some(p))else{continue;};
        if observed.get(&k)!=Some(&1)||duplicates.contains(&k){reason(&mut output,"duplicate_observation_untrusted",1);continue;}
        if !token(&o.volume_id)||!token(&o.file_id){reason(&mut output,"unverified_scan_identity",1);continue;}
        let Some(e)=pinned.get(&k).filter(|p|p.volume_id==o.volume_id&&p.file_id==o.file_id&&p.size==o.size)else{
            reason(&mut output,"provider_identity_changed_or_unverified",1);continue;
        };
        let pe=e.pe.clone();
        let mut installs:BTreeMap<(String,Option<String>,Option<String>,bool),RegistryEvidence>=BTreeMap::new();
        if request.include_user_sources {
            *output.registry_counts.entry("registry_index_direct_lookups").or_default()+=1;
            let exact=index.exact(&parent).unwrap_or(&[]);
            let authorized=verified.get(&parent).is_some_and(|(volume,_)|volume==&o.volume_id);
            if !exact.is_empty()&&!authorized{reason(&mut output,"registry_direct_boundary_identity_unverified",1);}
            let rows=if authorized&&exact.len()<=registry_index::MAX_ROOT_ROWS{exact}else{&[]};
            *output.registry_counts.entry("registry_index_candidate_rows_compared").or_default()+=rows.len();
            for r in rows.iter().copied(){
                let Some(name)=bounded_text(&r.name)else{continue;};
                let publisher=r.publisher.as_ref().and_then(|x|bounded_text(x));
                let version=r.version.as_ref().and_then(|x|bounded_text(x));
                let pe_name_agrees=pe.as_ref().and_then(|p|p.product_name.as_ref()).is_some_and(|n|same(&r.name,n));
                let pe_publisher_agrees=pe.as_ref().and_then(|p|p.company_name.as_ref()).zip(r.publisher.as_ref()).is_some_and(|(a,b)|same(a,b));
                let pe_version_agrees=r.version.as_ref().zip(pe.as_ref()).is_some_and(|(v,p)|p.product_version.as_ref().is_some_and(|pv|same_version(v,pv)));
                let pe_display_version_compatible=r.version.as_ref().zip(pe.as_ref()).is_some_and(|(v,p)|p.product_version.as_ref().into_iter().chain(p.file_version.as_ref()).any(|pv|same_version(v,pv)));
                let strong=!r.system_component&&pe_name_agrees&&pe_publisher_agrees&&pe_version_agrees;
                let q=installs.entry((name,publisher,version,r.system_component)).or_insert_with(||RegistryEvidence{
                    install_root:o.parent.clone(),name:r.name.clone(),
                    publisher:r.publisher.clone().filter(|p|bounded_text(p).is_some()),
                    version:r.version.clone().filter(|p|bounded_text(p).is_some()),views:Vec::new(),strong,shared_product_concordance:false,system_component:r.system_component,
                    pe_name_agrees,pe_publisher_agrees,pe_version_agrees,pe_display_version_compatible,duplicate_observations:0,
                });
                // The same canonical fact across views must not depend on enumeration order.
                let incoming=(&r.name,&r.publisher,&r.version);
                let current=(&q.name,&q.publisher,&q.version);
                if incoming<current{q.name=r.name.clone();q.publisher=r.publisher.clone().filter(|p|bounded_text(p).is_some());q.version=r.version.clone().filter(|p|bounded_text(p).is_some());}
                q.duplicate_observations+=1;
                if !q.views.contains(&r.view){q.views.push(r.view);}
            }
        }
        if installs.values().filter(|v|v.strong).count()>1{
            for r in installs.values_mut(){r.strong=false;}
            reason(&mut output,"conflicting_registry_locations",1);
        }
        let mut seen_links=BTreeSet::new();
        let shortcuts=capture.shortcuts.iter().take(256).filter_map(|s|{
            if key(&s.target_path).as_ref()!=Some(&k)||s.volume_id!=o.volume_id||s.file_id!=o.file_id{return None;}
            let source=key(&s.source_path)?;
            let scoped=s.source_identity.as_ref().zip(s.source_receipt.as_ref()).is_some_and(|(id,(size,sha))|within(&source,&root)&&scoped_shortcuts.get(&source)==Some(&(id.clone(),*size))&&sha.len()==64&&sha.bytes().all(|b|b.is_ascii_hexdigit()));
            let legacy=s.source_identity.is_none()&&parent_key(&source).is_some_and(|p|allowed_shortcuts.contains(&p));
            if !source.ends_with(".lnk")||!(scoped||legacy)||!seen_links.insert(source.clone()){return None;}
            Some(ShortcutEvidence{source_path:s.source_path.clone(),source_identity:if scoped{s.source_identity.clone()}else{None},source_receipt:if scoped{s.source_receipt.clone()}else{None},reliable:true,maintenance_name_hint:maintenance(&source)||maintenance(&k)})
        }).collect();
        let mut installed:Vec<_>=installs.into_values().collect();
        for r in &mut installed{r.views.sort_unstable();}
        output.records.push(Match{path:o.path.clone(),volume_id:o.volume_id.clone(),file_id:o.file_id.clone(),pe,pe_read_attempted:e.pe_read_attempted,installed,
            shortcuts,path_membership:path_dirs.contains(&parent),
            app_paths:app_paths::evidence(&o.path,&root,&o.volume_id,&o.file_id,&app_claims)});
    }
    let grouping_key=|p:&RegistryEvidence|(
        key(&p.install_root),bounded_text(&p.name),p.publisher.as_deref().and_then(bounded_text),p.version.as_deref().and_then(bounded_text)
    );
    let mut same_install_claim=BTreeMap::new();
    for m in &output.records {
        for i in m.installed.iter().filter(|r|r.strong) {
            *same_install_claim.entry(grouping_key(i)).or_insert(0usize)+=1;
        }
    }
    let mut withheld=0;
    for m in &mut output.records{
        for i in &mut m.installed {
            if i.strong&&same_install_claim.get(&grouping_key(i)).is_some_and(|n|*n>1){
                // Preserve only the originally corroborated product fact. It is not a unique entry receipt.
                i.strong=false;i.shared_product_concordance=true;withheld+=1;
            }
        }
    }
    reason(&mut output,"registry_exact_entry_ambiguous",withheld);
    output.records.sort_by(|a,b|a.path.cmp(&b.path));
    output.unavailable.sort_by_key(|x|x.code);
    output
}

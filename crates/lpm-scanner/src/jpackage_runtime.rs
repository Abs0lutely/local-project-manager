//! V92: conservative Windows jpackage default image-layout evidence.
//! OpenJDK 2c90cf519f15c4e118f7f76c27f95e04032eaf49:
//! ApplicationLayout, WinLauncher, AppLauncher, RuntimeReleaseFile,
//! ReleaseInfoPlugin. The launcher configuration may override app.runtime;
//! V92 scan projection never reads the configuration. V121 adds a separate
//! explicitly requested bounded probe below. No launcher or Java binary is run.
use super::*;
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},time::{Instant,Duration}};
const UPSTREAM:&str="openjdk/jdk@2c90cf519f15c4e118f7f76c27f95e04032eaf49";
const MAX_IMAGES:usize=64;
const MAX_READ:usize=1024*1024;
const RELEASE_MAX:usize=16384;
const MAX_LAUNCHERS:usize=8;
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|x|x.0)}
fn leaf(p:&str)->&str{p.rsplit('/').next().unwrap_or(p)}
fn rel(p:&str)->bool{p=="."||relative(p)}
fn at(root:&Path,p:&str)->PathBuf{if p=="."{root.to_owned()}else{root.join(p)}}
fn join(a:&str,b:&str)->String{if a=="."{b.into()}else{format!("{a}/{b}")}}
fn ident(v:&Value,vol:&str)->bool{v["volume_id"]==vol&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn word(v:&str,max:usize,extra:&[u8])->bool{!v.is_empty()&&v.len()<=max&&v.bytes().all(|b|b.is_ascii_alphanumeric()||extra.contains(&b))}
fn java_version(v:&str)->bool{
 if !word(v,80,b".+_-"){return false}
 let main=v.split(['-','+']).next().unwrap_or("");let parts=main.split('.').collect::<Vec<_>>();
 if parts.is_empty()||parts.len()>4||parts.iter().any(|p|p.is_empty()||p.len()>4||!p.bytes().all(|b|b.is_ascii_digit())||p.len()>1&&p.starts_with('0')){return false}
 parts[0].parse::<u16>().is_ok_and(|n|n>=9)
}
// Only the two authoritative release fields and two optional platform keys
// are interpreted. Other well-formed quoted values are discarded completely.
pub fn parse_release(bytes:&[u8])->Option<Value>{
 if bytes.is_empty()||bytes.len()>RELEASE_MAX{return None}
 let txt=std::str::from_utf8(bytes).ok()?;if txt.contains('\0'){return None}let mut seen=BTreeSet::new();let mut version=None;let mut modules=None;let mut arch=None;let mut os=None;
 for (line_index,line) in txt.lines().enumerate(){if line_index>=128{return None}let line=line.strip_suffix('\r').unwrap_or(line);
  if line.trim().is_empty()||line.starts_with('#'){continue}
  let(k,quoted)=line.split_once('=')?;if !word(k,96,b"_")||!k.bytes().all(|b|b.is_ascii_uppercase()||b.is_ascii_digit()||b==b'_')||!seen.insert(k)||seen.len()>128{return None}
  let v=quoted.strip_prefix('"')?.strip_suffix('"')?;if v.len()>8192||v.chars().any(char::is_control)||v.contains(['"','\\','$','`',';','|','&','<','>'])||v.contains("://"){return None}
  match k{
   "JAVA_VERSION"=>{if !java_version(v){return None}version=Some(v)}
   "MODULES"=>{let mut set=BTreeSet::new();for m in v.split_ascii_whitespace(){if !word(m,160,b"._")||!set.insert(m)||set.len()>256{return None}}if !set.contains("java.base"){return None}modules=Some(set.len())}
   "OS_ARCH"=>{if !matches!(v,"amd64"|"x86_64"){return None}arch=Some(v)}
   "OS_NAME"=>{if v!="Windows"{return None}os=Some(v)}
   // Standard known release metadata is ignored, not retained. New or
   // unsafe keys are left unknown rather than general config parsing.
   "IMPLEMENTOR"|"IMPLEMENTOR_VERSION"|"JAVA_RUNTIME_VERSION"|"JAVA_VERSION_DATE"|"SOURCE"|"BUILD_SOURCE"|"LIBC"|"JVM_VARIANT"|"JVM_VERSION"|"FULL_VERSION"|"JAVA_VENDOR"|"JAVA_VENDOR_VERSION"|"IMAGE_TYPE"=>{},
   _=>return None
  }
 }
 Some(json!({"java_version":version?,"module_count":modules?,"java_base":true,"os_arch":arch,"os_name":os}))
}
struct Budget{used:usize,start:Instant,hit:bool}
impl Budget{
 fn new()->Self{Self{used:0,start:Instant::now(),hit:false}}
 fn check(&mut self)->bool{if self.start.elapsed()>Duration::from_secs(1){self.hit=true;return false}true}
 fn charge(&mut self,n:usize)->bool{if !self.check()||self.used.saturating_add(n)>MAX_READ{self.hit=true;return false}self.used+=n;true}
}
fn dir(root:&Path,index:&BTreeMap<&str,&Value>,p:&str,vol:&str)->Option<Value>{
 let row=index.get(p)?;if !rel(p)||row["kind"]!="directory"||!ident(&row["identity"],vol)||observe_item_identity(&at(root,p)).as_ref()!=Some(&row["identity"]){return None}
 Some(json!({"path":p,"identity":row["identity"]}))
}
/// Bounded direct names only, no file contents or unobserved descendant walk.
/// A newly added directory or release file cannot silently reuse old proof.
const MAX_DIRECT_NAMES:usize=256;
const MAX_GUARD_DIRECTORIES:usize=16;
fn names_digest(xs:&BTreeSet<String>)->String{format!("{:x}",Sha256::digest(json!(xs).to_string().as_bytes()))}
pub fn directory_names_receipt(path:&Path)->Option<Value>{
 let dirs=Dir::chain(path).ok()?;let d=dirs.last()?;let stamp=d.stable_stamp().ok()?;let mut names=BTreeSet::new();
 for ent in fs::read_dir(d.access()).ok()?{let ent=ent.ok()?;let name=ent.file_name();let name=name.to_str().filter(|x|pathish(x))?;
  if !names.insert(name.to_owned())||names.len()>MAX_DIRECT_NAMES{return None}
 }
 if d.stable_stamp().ok().as_ref()!=Some(&stamp){return None}
 Some(json!({"stamp":stamp,"names_sha256":names_digest(&names),"count":names.len()}))
}
fn guard(root:&Path,index:&BTreeMap<&str,&Value>,children:&BTreeMap<&str,Vec<&str>>,base:&str,vol:&str,b:&mut Budget)->Option<Vec<Value>>{
 let initial=children.get(base)?;
 if initial.len()>MAX_DIRECT_NAMES{return None}
 let mut dirs=vec![base];for p in initial.iter().copied(){if index.get(p).is_some_and(|v|v["kind"]=="directory"){dirs.push(p)}}
 let nested=[join(base,"runtime/bin"),join(base,"runtime/bin/server"),join(base,"runtime/lib")];for p in &nested{dirs.push(p.as_str())}
 if dirs.len()>MAX_GUARD_DIRECTORIES{return None}
 let mut guard=Vec::new();
 for p in dirs{if !b.check(){return None}
  let id=dir(root,index,p,vol)?;let child=children.get(p);
  let expected=child.into_iter().flatten().map(|x|leaf(x).to_owned()).collect::<BTreeSet<_>>();
  if expected.len()>MAX_DIRECT_NAMES||child.is_some_and(|x|x.len()!=expected.len()){return None}
  let actual=directory_names_receipt(&at(root,p))?;
  if actual["stamp"]["identity"]!=id["identity"]||actual["names_sha256"]!=names_digest(&expected)||actual["count"].as_u64()!=Some(expected.len()as u64){return None}
  guard.push(json!({"path":p,"receipt":actual}));
 }
 b.check().then_some(guard)
}
// Deliberately metadata-only. For private membership a hardlinked shared
// physical file is a contradiction; leave it unknown, don't choose an owner.
fn ordinary(root:&Path,index:&BTreeMap<&str,&Value>,p:&str,vol:&str)->Option<Value>{
 let row=index.get(p)?;if !rel(p)||p=="."||row["kind"]!="file"||!ident(&row["identity"],vol)||row["size_bytes"].as_u64().filter(|n|*n>0).is_none(){return None}
 let stamp=observe_resource_stamp(&at(root,p))?;
 if stamp["identity"]!=row["identity"]||stamp["size_bytes"]!=row["size_bytes"]||stamp["link_count"]!=1{return None}
 Some(json!({"path":p,"identity":stamp["identity"],"size_bytes":stamp["size_bytes"],"link_count":stamp["link_count"]}))
}
fn release(root:&Path,proof:&Value,b:&mut Budget)->Option<Value>{
 let r=proof["path"].as_str().filter(|p|rel(p)&&*p!=".")?;let size=proof["size_bytes"].as_u64().filter(|n|*n<=RELEASE_MAX as u64)? as usize;
 if !b.charge(size.max(1).saturating_add(1)){return None}
 let p=at(root,r);let dirs=Dir::chain(p.parent()?).ok()?;let d=dirs.last()?;let name=p.file_name()?.to_str()?;
 let before=d.regular_stamp(name).ok()?;if before["identity"]!=proof["identity"]||before["size"].as_u64()!=Some(size as u64){return None}
 let(raw,cut)=d.read(name,size.max(1)).ok()?;if cut||raw.len()!=size||d.regular_stamp(name).ok().as_ref()!=Some(&before)||d.resource_stamp(name).ok().is_none_or(|s|s["identity"]!=proof["identity"]||s["size_bytes"]!=proof["size_bytes"]||s["link_count"]!=1){return None}
 if !b.check(){return None}
 let mut raw_proof=proof.clone();raw_proof["sha256"]=json!(format!("{:x}",Sha256::digest(&raw)));
 Some(json!({"file":raw_proof,"fields":parse_release(&raw)?}))
}
fn unavailable(state:&str,unknown:usize)->Value{json!({"adapter":"windows_jpackage_default_layout_v92","upstream":UPSTREAM,"state":state,"items":[],"unknown":unknown,"runtime_verified":false,"launcher_runtime_selection_known":false})}
/// This is deliberately a Windows image-layout adapter on all engineering
/// hosts. A host fixture is not a Windows provider or actual PE proof. A
/// later explicit ledger transaction requires the actual registered app.
pub fn project(root:&Path,snapshot:&Value,vol:&str,depth:u8)->Value{
 if snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false||!snapshot["coverage"].as_array().is_some_and(|v|!v.is_empty()&&v.iter().all(|r|r["status"]=="completed")){return unavailable("unknown_scope",0)}
 let mut budget=Budget::new();
 let Some(obs)=snapshot["observations"].as_array()else{return unavailable("unknown_scope",0)};
 let Some(root_id)=obs.iter().find(|r|r["path"]=="."&&r["kind"]=="directory").map(|r|r["identity"].clone()).filter(|v|ident(v,vol))else{return unavailable("unknown_scope",0)};
 if observe_item_identity(root).as_ref()!=Some(&root_id){return unavailable("unknown_scope",0)}
 let release_paths:Vec<_>=obs.iter().filter_map(|r|r["path"].as_str().filter(|p|rel(p)&&leaf(p)=="release"&&leaf(parent(p))=="runtime"&&r["kind"]=="file")).take(MAX_IMAGES+1).collect();
 if release_paths.len()>MAX_IMAGES{return unavailable("unknown_budget",MAX_IMAGES+1)}
 if release_paths.is_empty(){return json!({"adapter":"windows_jpackage_default_layout_v92","upstream":UPSTREAM,"state":"observed","root_identity":root_id,"scan_depth":depth,"items":[],"unknown":0,"read_budget_reserved_bytes":0,"runtime_verified":false,"launcher_runtime_selection_known":false})}
 let mut index=BTreeMap::new();let mut cfgs:BTreeMap<&str,Vec<&str>>=BTreeMap::new();let mut release_siblings:BTreeMap<&str,Vec<&str>>=BTreeMap::new();let mut children:BTreeMap<&str,Vec<&str>>=BTreeMap::new();
 for row in obs{
  if let Some(p)=row["path"].as_str().filter(|p|rel(p)){
   if index.insert(p,row).is_some(){return unavailable("unknown_scope",0)}
   if p!="."{let a=children.entry(parent(p)).or_default();if a.len()<=MAX_DIRECT_NAMES{a.push(p)}}
   if row["kind"]=="file"&&leaf(p)=="release"{let a=release_siblings.entry(parent(parent(p))).or_default();if a.len()<=64{a.push(parent(p))}}
   if row["kind"]=="file"&&leaf(parent(p))=="app"&&leaf(p).ends_with(".cfg"){
    let a=cfgs.entry(parent(parent(p))).or_default();if a.len()<=MAX_LAUNCHERS{a.push(p)}
   }
  }
 }
 let(mut items,mut unknown)=(vec![],0usize);
 for rr in release_paths{
  if !budget.check(){return unavailable("unknown_budget",unknown)}
  let runtime=parent(rr);let base=parent(runtime);
  let result=(||{
   // Require the complete independently observed layout *before* any release
   // content read. An ordinary sibling config proves existence, not its values.
   let cfg_paths=cfgs.get(base).filter(|v|!v.is_empty()&&v.len()<=MAX_LAUNCHERS)?;
   let mut dirs=vec![];for p in [base.to_owned(),join(base,"app"),runtime.into(),join(runtime,"bin"),join(runtime,"bin/server"),join(runtime,"lib")]{dirs.push(dir(root,&index,&p,vol)?)}
   let mut launchers=vec![];
   for cfg in cfg_paths{
    let stem=leaf(cfg).strip_suffix(".cfg").filter(|s|!s.is_empty()&&s.len()<=240)?;
    let ep=join(base,&format!("{stem}.exe"));
    if let (Some(entry),Some(config))=(ordinary(root,&index,&ep,vol),ordinary(root,&index,cfg,vol)){launchers.push(json!({"entry":entry,"configuration_metadata":config}))}
   }
   if launchers.is_empty(){return None}
   let r=ordinary(root,&index,rr,vol)?;
   let jli=ordinary(root,&index,&join(runtime,"bin/jli.dll"),vol)?;
   let jvm=ordinary(root,&index,&join(runtime,"bin/server/jvm.dll"),vol)?;
   let modules=ordinary(root,&index,&join(runtime,"lib/modules"),vol)?;
   let mut optional_members=Vec::new();
   for name in ["java.exe","javaw.exe","keytool.exe"]{
    let p=join(runtime,&format!("bin/{name}"));
    if index.contains_key(p.as_str()){optional_members.push(ordinary(root,&index,&p,vol)?);}
   }
   let mut physical=BTreeSet::new();
   for item in dirs.iter().chain([&r,&jli,&jvm,&modules]).chain(launchers.iter().flat_map(|v|[&v["entry"],&v["configuration_metadata"]])).chain(optional_members.iter()){
    if !physical.insert(item["identity"]["file_id"].as_str()?){return None}
   }
   let directory_guards=guard(root,&index,&children,base,vol,&mut budget)?;
   let release=release(root,&r,&mut budget)?;
   let siblings=release_siblings.get(base)?;
   if siblings.len()>64{return None}
   let mut other_runtime_layouts=Vec::new();
   for x in siblings.iter().filter(|v|**v!=runtime){
    // Metadata only; don't read these other release files or assume selection.
    other_runtime_layouts.push(json!({"path":*x,"identity":index.get(*x).map(|v|v["identity"].clone()).unwrap_or(Value::Null),"basis":"sibling_release_filename_only"}));
   }
   Some(json!({"image_root":base,"image_identity":dirs[0]["identity"],"runtime":runtime,"runtime_identity":dirs[2]["identity"],"directories":dirs,"release":release,"jli":jli,"jvm":jvm,"modules":modules,"launchers":launchers,"optional_members":optional_members,"directory_guards":directory_guards,"other_runtime_layouts":other_runtime_layouts,"standard_layout_only":true,"runtime_verified":false,"launcher_runtime_selection_known":false,"configuration_contents_read":false}))
  })();
  if let Some(v)=result{items.push(v)}else{unknown+=1}
  if budget.hit{return unavailable("unknown_budget",unknown)}
 }
 if !budget.check()||observe_item_identity(root).as_ref()!=Some(&root_id){return unavailable("unknown_scope",unknown)}
 json!({"adapter":"windows_jpackage_default_layout_v92","upstream":UPSTREAM,"state":"observed","root_identity":root_id,"scan_depth":depth,"items":items,"unknown":unknown,"read_budget_reserved_bytes":budget.used,"runtime_verified":false,"launcher_runtime_selection_known":false})
}

// V121 on-demand, explicitly requested local declaration probe. The V92
// scanned layout and the association ledger stay metadata-only.
// Official basis: AppLauncher.cpp findJvmLib/createCfgFile and CfgFile.cpp
// exact property/section parsing at the pinned OpenJDK commit above.
// We implement a deliberately small conservative subset, not the launcher.
const CFG_MAX:usize=8192;
fn config_declaration(raw:&[u8])->&'static str{
 if raw.is_empty()||raw.len()>CFG_MAX{return "invalid_or_ambiguous"}
 let Ok(txt)=std::str::from_utf8(raw)else{return "invalid_or_ambiguous"};
 if txt.starts_with('\u{feff}')||txt.chars().any(|c|c.is_control()&&!matches!(c,'\r'|'\n'|'\t')){return "invalid_or_ambiguous"}
 let(mut section,mut app_seen,mut field)=("",false,None);let mut sections=BTreeSet::new();
 for (n,line) in txt.lines().enumerate(){
  if n>=256||line.len()>4096{return "invalid_or_ambiguous"}
  let line=line.strip_suffix('\r').unwrap_or(line);
  if line.is_empty()||line.starts_with(';'){continue}
  if line.contains('\r'){return "invalid_or_ambiguous"}
  if line.starts_with('['){
   if !matches!(line,"[Application]"|"[JavaOptions]"|"[ArgOptions]"|"[AppCDSJavaOptions]"|"[AppCDSGenerateCacheJavaOptions]")||!sections.insert(line){return "invalid_or_ambiguous"}
   section=line;if line=="[Application]"{app_seen=true}continue
  }
  if section.is_empty()||line.trim().is_empty()||line.starts_with(' ')||line.starts_with('\t'){return "invalid_or_ambiguous"}
  // No general configuration parsing. Only compare the one allowed key;
  // never copy, expand, format, or record any other property values.
  let key=line.split_once('=').map_or(line,|x|x.0);
  if key.trim().eq_ignore_ascii_case("app.runtime")||key.starts_with("app.runtime"){
   if key!="app.runtime"||section!="[Application]"||field.is_some(){return "invalid_or_ambiguous"}
   let Some((_,value))=line.split_once('=')else{return "invalid_or_ambiguous"};
   // Reserved ROOTDIR and BINDIR refer to the image root for the already
   // verified root-level launcher. No path expansion or user env access.
   field=Some(if matches!(value,"$ROOTDIR/runtime"|"$ROOTDIR\\runtime"|"$BINDIR/runtime"|"$BINDIR\\runtime"){ "explicit_same_image" }else{"unsupported_reference"});
  }
 }
 if !app_seen{return "invalid_or_ambiguous"}
 field.unwrap_or("not_declared")
}
/// Caller must supply exact, currently rechecked V92 structural observations.
/// Read only the selected ordinary CFG with pinned directory/file handles and
/// bounded bytes. Return a categorical result, never contents or raw value.
pub fn inspect_config_declaration(root:&Path,root_identity:&Value,base:&str,runtime:&Value,app_dir:&Value,entry:&Value,config:&Value)->Option<Value>{
 let start=Instant::now();
 if !rel(base)||observe_item_identity(root).as_ref()!=Some(root_identity){return None}
 let ep=entry["path"].as_str().filter(|p|rel(p)&&*p!=".")?;
 let stem=leaf(ep).strip_suffix(".exe").filter(|s|pathish(s))?;
 let expected_ep=join(base,&format!("{stem}.exe"));
 let expected_cfg=join(base,&format!("app/{stem}.cfg"));let expected_rt=join(base,"runtime");
 if ep!=expected_ep||config["path"]!=expected_cfg||runtime["path"]!=expected_rt||app_dir["path"]!=join(base,"app"){return None}
 let vol=root_identity["volume_id"].as_str()?;
 if [runtime,app_dir,entry,config].iter().any(|v|!ident(&v["identity"],vol)){return None}
 if observe_item_identity(&at(root,&expected_rt)).as_ref()!=Some(&runtime["identity"])||observe_item_identity(&at(root,&join(base,"app"))).as_ref()!=Some(&app_dir["identity"]){return None}
 let current_entry=observe_resource_stamp(&at(root,ep))?;
 if current_entry["identity"]!=entry["identity"]||current_entry["size_bytes"]!=entry["size_bytes"]||current_entry["link_count"]!=1||entry["link_count"]!=1{return None}
 let size=config["size_bytes"].as_u64().filter(|n|(1..=CFG_MAX as u64).contains(n))? as usize;
 if config["link_count"]!=1{return None}
 let cp=at(root,&expected_cfg);let dirs=Dir::chain(cp.parent()?).ok()?;let d=dirs.last()?;
 if d.stable_stamp().ok()?["identity"]!=app_dir["identity"]{return None}
 let name=cp.file_name()?.to_str()?;
 let before=d.regular_stamp(name).ok()?;let r=d.resource_stamp(name).ok()?;
 if before["identity"]!=config["identity"]||before["size"].as_u64()!=Some(size as u64)||r["identity"]!=config["identity"]||r["size_bytes"]!=config["size_bytes"]||r["link_count"]!=1{return None}
 let(raw,_,links)=d.read_witnessed_unique(name,&before,size).ok()?;
 if links!=1||raw.len()!=size||start.elapsed()>Duration::from_secs(1)||observe_item_identity(root).as_ref()!=Some(root_identity)||observe_item_identity(&at(root,&expected_rt)).as_ref()!=Some(&runtime["identity"])||observe_item_identity(&at(root,&join(base,"app"))).as_ref()!=Some(&app_dir["identity"])||observe_resource_stamp(&at(root,ep)).as_ref()!=Some(&current_entry){return None}
 let state=config_declaration(&raw);drop(raw);
 Some(json!({"state":state,"configuration_contents_read":true,"single_allowed_field":"Application.app.runtime","read_bytes":size,"runtime_verified":false,"launcher_runtime_selection_known":false,"other_config_values_retained":false,"raw_config_retained":false}))
}

pub mod scoped_pe;
pub mod backup_copy;
pub mod playwright_cache;
pub mod jpackage_runtime;
mod strict_config;
pub mod size_measure;
mod pinned;
mod archives;
mod git_status;
mod cmake_literals;
mod installed_record;
pub mod chunked;
pub mod shallow_inventory;
pub mod python_project_structure;

use pinned::{clean_absolute,is_link,Dir};
use serde_json::{json,Value};
use std::{collections::{BTreeMap,BTreeSet}, fs,io::{self,BufWriter,Write}, path::{Component,Path,PathBuf}};

const DOC:usize=8192;
const OBS_LIMIT:usize=110_000;
const MAX_TEXT_TOTAL:usize=8*1024*1024;

pub struct Config {
    pub root:PathBuf, pub stage:PathBuf, pub depth:u8, pub exclude:BTreeSet<String>,
    pub cancel_file:Option<PathBuf>,
}
#[derive(Default)]
struct Walk {
    checkpoint_metadata_only:bool,items:BTreeMap<String,Value>, connections:Vec<(String,String,&'static str)>, archives:Vec<(String,Vec<archives::Member>)>, coverage:Vec<Value>, seen:usize, text_bytes:usize, archive_reads:usize, canceled:bool, limited:bool, protected_identity:Option<Value>, protected_dir_ids:Vec<Value>, protected_paths:BTreeSet<String>, blocked_dirs:BTreeSet<String>, #[allow(dead_code)] simulation_mount:Option<u64>,
}
fn join(a:&str,b:&str)->String {if a=="."{b.to_owned()}else{format!("{a}/{b}")}}
fn errkind(e:&io::Error)->&'static str{
    match e.kind(){io::ErrorKind::PermissionDenied=>"permission_denied",io::ErrorKind::NotFound=>"missing",
        io::ErrorKind::NotConnected=>"offline_or_nonlocal",io::ErrorKind::InvalidInput=>"unsafe_path",
        io::ErrorKind::Unsupported=>"unsupported_platform",_=>"io"}
}
fn cancel(f:Option<&Path>)->bool { f.is_some_and(|p|match fs::symlink_metadata(p){Ok(_)=>true,Err(e)=>e.kind()!=io::ErrorKind::NotFound}) }
fn add_cov(s:&mut Walk,path:&str,status:&str,reason:&str){s.coverage.push(json!({"path":path,"status":status,"reason":reason}));}
fn flavor(name:&str)->Option<&'static str>{
    match name{
        "package.json"=>Some("node"),"pyproject.toml"|"requirements.txt"|"setup.py"=>Some("python"),
        "Cargo.toml"=>Some("rust"),"go.mod"=>Some("go"),"CMakeLists.txt"=>Some("cmake"),
        "pom.xml"|"build.gradle"|"build.gradle.kts"=>Some("jvm"),
        n if n.ends_with(".csproj")||n.ends_with(".sln")=>Some("dotnet"),_=>None,
    }
}
fn docs(name:&str)->bool {
    let lower=name.to_ascii_lowercase();
    if lower=="readme"{return true}
    let is_text=[".md",".txt",".rst",".adoc"].iter().any(|ext|lower.ends_with(ext));
    is_text && (["readme.","exercise","chapter","notes"].iter().any(|p|lower.starts_with(p))||
        ["使用说明","课程说明","练习","章节"].iter().any(|p|name.starts_with(p)))
}
fn detect_role(file:&str)->Option<&'static str> {
    let low=file.to_ascii_lowercase();
    if ![".exe",".bat",".cmd",".ps1",".sh",".py",".js",".jar",".lnk"].iter().any(|s|low.ends_with(s)){return None}
    if ["uninstall","update","repair","升级","更新","卸载","修复"].iter().any(|s|low.contains(s)){return Some("maintenance_name_hint")}
    if ["start","launch","run","main","app","server","启动"].iter().any(|s|low.contains(s)){return Some("startup_name_hint")}
    Some("unverified_program_name")
}
fn pathish(c:&str)->bool {
    !c.is_empty()&&c.len()<=1024&&c!="."&&c!=".."&&
    !c.contains(['\\',':','/','<','>','"','|','*','?'])&&!c.chars().any(char::is_control)
}
fn path_in_filter(paths:&BTreeSet<String>,path:&str)->bool {
    #[cfg(windows)] {let path=path.to_lowercase();return paths.iter().any(|p|{let p=p.to_lowercase();p==path||path.strip_prefix(&p).is_some_and(|x|x.starts_with('/'))})}
    #[cfg(not(windows))] {paths.iter().any(|p|p==path||path.strip_prefix(p).is_some_and(|x|x.starts_with('/')))}
}
fn excluded(c:&Config,path:&str)->bool {path_in_filter(&c.exclude,path)}
fn relative(s:&str)->bool {!s.is_empty()&&s.split('/').all(pathish)}
fn edge_rel(from:&str,to:&str)->Option<String>{
    if to.is_empty()||to.contains('\\')||to.contains(':')||to.starts_with('/') {return None}
    let mut parts:Vec<&str>=if from=="."{vec![]}else{from.split('/').collect()};
    for p in to.split('/') {
        match p{"."=>{},".."=>{parts.pop()?;}, p if pathish(p)=>parts.push(p),_=>return None}
    }
    if parts.is_empty(){Some(".".into())}else{Some(parts.join("/"))}
}
fn in_root_reference(root:&Dir,from:&str,to:&str)->Option<String>{
    let p=Path::new(to);
    if !p.is_absolute(){return edge_rel(from,to);}
    // Reference text only; never open the submitted absolute path. Convert
    // exactly matching root prefix to the pinned relative namespace.
    let rel=p.strip_prefix(root.original()).ok()?;
    let mut names=Vec::new();
    for c in rel.components(){
        let Component::Normal(n)=c else{return None};
        names.push(n.to_str().filter(|n|pathish(n))?);
    }
    (!names.is_empty()).then(||names.join("/"))
}
fn brief(root:&Dir,path:&str)->Option<String>{
    let (b,cut)=root.read_relative(path,DOC).ok()?;
    (!cut).then(|| String::from_utf8(b).ok()).flatten()
}
fn runtime_hint(d:&Dir,name:&str)->Option<(String,Option<String>)>{
    // A tiny recognizer, not a shell parser. Don't retain arguments, lines,
    // substitutions, variables or any blob. Compound expressions are unknown.
    let lower=name.to_ascii_lowercase();
    if detect_role(name)!=Some("startup_name_hint")||![".bat",".cmd",".sh"].iter().any(|e|lower.ends_with(e)){return None}
    let (bytes,cut)=d.read(name,2048).ok()?;
    if cut{return None}
    let src=std::str::from_utf8(&bytes).ok()?;
    let is_python=|t:&str|["python","python3","python.exe","python3.exe"].contains(&t.to_ascii_lowercase().as_str());
    let mut hints=BTreeSet::new();
    for raw in src.lines(){
        let line=raw.trim().trim_start_matches('@').trim();
        if line.starts_with('#')||line.contains(['&','|','>','<','`']){continue}
        let token=if let Some(t)=line.strip_prefix('"'){t.split_once('"').map(|v|v.0)}else{line.split_whitespace().next()};
        let Some(token)=token else{continue};
        if is_python(token){hints.insert(("bare_interpreter".to_owned(),None));continue}
        let target=token.strip_prefix("%~dp0").or_else(||token.strip_prefix("./"))
            .or_else(||token.strip_prefix(".\\")).unwrap_or(token).replace('\\',"/");
        if !target.contains('/') {continue}
        if relative(&target)&&target.rsplit('/').next().is_some_and(is_python) {
            hints.insert(("local_interpreter_unverified".to_owned(),Some(target)));
        }
    }
    if hints.len()==1{hints.pop_first()}else{None}
}
/// Only a tiny literal Windows batch wrapper; never execute or expand it.
/// Store paths, not script lines or arguments. Complex control flow is unknown.
fn literal_wrapper(d:&Dir,name:&str)->Option<(String,String,String)>{
 use sha2::{Sha256,Digest};
 if detect_role(name)!=Some("startup_name_hint")||![".bat",".cmd"].iter().any(|x|name.to_ascii_lowercase().ends_with(x)){return None}
 let (bytes,cut)=d.read(name,2048).ok()?;if cut{return None}let text=std::str::from_utf8(&bytes).ok()?;
 let mut command=None;let mut exited=false;let mut echo_seen=false;
 for raw in text.lines(){
   let raw=raw.trim();let line=raw.strip_prefix('@').unwrap_or(raw).trim();
   if line.is_empty(){continue}
   if exited{return None}
   if line.eq_ignore_ascii_case("echo off"){if command.is_some()||echo_seen{return None}echo_seen=true;continue}
   if line.eq_ignore_ascii_case("exit /b 0"){if command.is_none(){return None}exited=true;continue}
   if line.contains(['&','|','<','>','^','%','!','$','"','`','(',')'])||line.contains(char::from(39)){return None}
   let pieces:Vec<_>=line.split_ascii_whitespace().collect();let [exe,script]=pieces.as_slice()else{return None};
   let exe=exe.replace('\\',"/");let script=script.replace('\\',"/");
   if command.is_some()||!relative(&exe)||!relative(&script)||!exe.contains('/')||!script.contains('/')||
    !matches!(leaf(&exe).to_ascii_lowercase().as_str(),"python.exe"|"python3.exe")||!leaf(&script).to_ascii_lowercase().ends_with(".py"){return None}
   command=Some((exe,script));
 }
 command.map(|(a,b)|(a,b,format!("{:x}",Sha256::digest(&bytes))))
}
fn metadata(s:&mut Walk,d:&Dir,name:&str,path:&str,bytes:u64)->Value{
    let mut row=json!({"path":path,"kind":"file","size_bytes":bytes});
    if let Some(role)=detect_role(name){ row["details"]["launcher_role"]=json!(role); }
    if let Some(stack)=flavor(name) {row["details"]["manifest"]=json!(stack);}
    if name=="pyvenv.cfg" {row["details"]["environment_marker"]=json!("python_venv");}
    let lower=name.to_ascii_lowercase();
    if lower.ends_with(".zip")||lower.ends_with(".7z")||lower.ends_with(".rar"){
        row["details"]["archive_name_only"]=json!(true);
        if s.archive_reads<128{
            s.archive_reads+=1;
            match archives::inspect(d,name,bytes){
                Some(archives::Report::Structural(members))=>{
                    row["details"]["archive_integrity"]=json!("structure_only");
                    add_signal(&mut row,"archive_complete");
                    if !members.is_empty(){s.archives.push((path.to_owned(),members));}
                }
                Some(archives::Report::Protected)=>{
                    row["details"]["archive_integrity"]=json!("multipart_unverified");
                    add_signal(&mut row,"archive_partial");
                }
                None=>{},
            }
        }
    }
    if lower.ends_with(".safetensors")||lower.ends_with(".gguf")||lower.ends_with(".ckpt"){row["details"]["resource_name_only"]=json!("model"); row["details"]["bytes"]=json!(bytes);}
    if let Some((mode,target))=runtime_hint(d,name){
        row["details"]["entry_mode"]=json!(mode);
        if let Some(t)=target{row["details"]["relative_interpreter"]=json!(t);}
    }
    if let Some((exe,script,hash))=literal_wrapper(d,name){row["details"]["literal_wrapper_interpreter"]=json!(exe);row["details"]["literal_wrapper_script"]=json!(script);row["details"]["literal_wrapper_sha256"]=json!(hash);}
    if name=="settings.json"&&s.connections.len()<8192 {
        if let Ok((b,false))=d.read(name,DOC){
            if let Ok(v)=serde_json::from_slice::<Value>(&b){
                let base=path.rsplit_once('/').map_or(".",|v|v.0);
                for (k,kind) in [("model","model_resource"),("model_path","model_resource"),("env_path","environment"),
                    ("environment_path","environment"),("environment","environment")] {
                    if let Some(rel)=v[k].as_str().filter(|x|x.len()<=512){
                        let rel=rel.replace('\\',"/");
                        if let Some(t)=edge_rel(base,&rel).filter(|t|t!="."&&t!=base) {s.connections.push((base.to_owned(),t,kind));}
                    }
                }
            }
        }
    }
    let want_text=docs(name)||name=="CMakeLists.txt";
    let want_manifest=name=="package.json";
    if (want_text||want_manifest)&&s.text_bytes<MAX_TEXT_TOTAL{
        match d.read(name,DOC){
            Ok((blob,cut))=>{
                if want_text {
                    let raw=std::str::from_utf8(&blob).or_else(|e|if e.error_len().is_none()&&cut{std::str::from_utf8(&blob[..e.valid_up_to()])}else{Err(e)});
                    if let Ok(t)=raw{let t=t.trim_start_matches('\u{feff}'); let remaining=MAX_TEXT_TOTAL-s.text_bytes; if t.len()<=remaining{row["text"]=json!(t);s.text_bytes+=t.len();}}
                    row["details"]["content_truncated"]=json!(cut);
                    #[cfg(windows)] if d.extended_file_io(name){row["details"]["windows_extended_path_used"]=json!(true);}
                    if !cut{use sha2::{Sha256,Digest};row["details"]["content_sha256"]=json!(format!("{:x}",Sha256::digest(&blob)));}
                }
                if want_manifest&&!cut{
                    if let Ok(v)=serde_json::from_slice::<Value>(&blob){
                        let standard:serde_json::Map<String,Value>=["name","version","scripts","dependencies","devDependencies","workspaces","main","type"]
                            .into_iter().filter(|k|v.get(k).is_some()).map(|k|(k.to_owned(),Value::Null)).collect();
                        row["text"]=json!(Value::Object(standard).to_string());
                        // Key names/counts, never commands, dependency URLs, or configuration values.
                        let keys=v["scripts"].as_object().into_iter().flatten().map(|(k,_)|k)
                            .filter(|k|["start","serve","dev","build","test","preview"].contains(&k.as_str())).collect::<Vec<_>>();
                        row["details"]["script_keys"]=json!(keys);
                        row["details"]["dependency_counts"]=json!({
                            "runtime":v["dependencies"].as_object().map_or(0,|d|d.len()),
                            "development":v["devDependencies"].as_object().map_or(0,|d|d.len())});
                    }
                }
            }
            Err(e)=>add_cov(s,path,"failed",errkind(&e)),
        }
    }
    row
}
fn inspect_directory(s:&mut Walk,c:&Config,base:&Dir,rel:&str,depth:u8,check:&mut impl FnMut(usize)->bool,observe:&mut impl FnMut(usize))->Vec<(String,String)>{
    if check(s.seen){s.canceled=true;return vec![]}
    #[cfg(target_os="linux")] if s.simulation_mount.is_some()&&s.simulation_mount!=base.mount_id(){s.limited=true;add_cov(s,rel,"failed","cross_mount_scope");return vec![]}
    if s.protected_identity.as_ref().is_some_and(|id|base.identity().as_ref()==Some(id)){s.limited=true;add_cov(s,rel,"failed","protected_catalog_alias");return vec![]}
    let mut row=json!({"path":rel,"kind":"directory"});
    if let Some(identity)=base.identity(){row["identity"]=identity;}
    s.items.entry(rel.into()).or_insert(row);
    let iteration_stamp=base.stable_stamp().ok();
    let listing=match fs::read_dir(base.access()){
        Ok(i)=>i,
        Err(e)=>{add_cov(s,rel,"failed",errkind(&e));return vec![]}
    };
    let mut children=Vec::new();
    let mut failed=false;
    for got in listing {
        s.seen+=1;
        observe(s.seen);
        if check(s.seen){s.canceled=true;return vec![]}
        if s.seen>=OBS_LIMIT{s.limited=true;add_cov(s,rel,"skipped","observation_limit");return vec![]}
        let entry=match got{Ok(x)=>x,Err(e)=>{failed=true;add_cov(s,rel,"failed",errkind(&e));continue}};
        let native=entry.file_name();
        let Some(name)=native.to_str().filter(|x|pathish(x))else{failed=true;add_cov(s,rel,"skipped","unrepresentable_child_name");continue};
        let path=join(rel,name);
        if path.len()>32760 {add_cov(s,rel,"skipped","unrepresentable_child_path");continue}
        if excluded(c,&path){
            add_cov(s,&path,"excluded",if path_in_filter(&s.protected_paths,&path){"protected_application_directory"}else{"explicit_user_exclusion"});continue;
        }
        let ty=match entry.file_type(){Ok(t)=>t,Err(e)=>{failed=true;add_cov(s,&path,"failed",errkind(&e));continue}};
        let linked=ty.is_symlink()||{
            #[cfg(windows)] {match entry.metadata(){Ok(m)=>is_link(&m),Err(e)=>{failed=true;add_cov(s,&path,"failed",errkind(&e));continue}}}
            #[cfg(not(windows))] {false}
        };
        if linked {add_cov(s,&path,"skipped","symlink_or_reparse");continue}
        if ty.is_dir() {
            if name==".git"{add_cov(s,&path,"excluded","git_objects_not_traversed");continue}
            if depth>=c.depth {
                s.items.insert(path.clone(),json!({"path":path,"kind":"directory"}));
                add_cov(s,&path,"depth_limited","configured_depth");continue;
            }
            children.push((name.to_owned(),path));
        } else if ty.is_file() {
            let info=match entry.metadata(){Ok(m) if m.is_file()&&!is_link(&m)=>m,
                Ok(_)=>{add_cov(s,&path,"skipped","entry_changed");continue},
                Err(e)=>{add_cov(s,&path,"failed",errkind(&e));continue},
            };
            let mut row=if s.checkpoint_metadata_only{json!({"path":path,"kind":"file","size_bytes":info.len()})}else{metadata(s,base,name,&path,info.len())};
            #[cfg(target_os="linux")]
            if let Some(identity)=pinned::linux_identity(&info){row["identity"]=identity;}
            #[cfg(target_os="linux")] {
                use std::os::unix::fs::PermissionsExt;
                if info.permissions().mode()&0o100 != 0 {row["unix_user_executable"]=json!(true);}
            }
            #[cfg(windows)]
            if let Some(identity)=base.identity_at(name){row["identity"]=identity;}
            s.items.insert(path,row);
        } else {add_cov(s,&path,"skipped","not_a_regular_entry");}
    }
    if check(s.seen){s.canceled=true;return vec![]}
    if !failed{
        if iteration_stamp.is_some()&&base.stable_stamp().ok()==iteration_stamp{
           if let Some(row)=s.items.get_mut(rel){
              if children.iter().any(|(name,_)|name.to_ascii_lowercase().ends_with(".dist-info")){row["details"]["record_base_stamp"]=iteration_stamp.clone().unwrap();}
              // New question-only receipt; no eligibility from an unstamped directory.
              if s.coverage.len()<128{row["directory_receipt_v124"]=iteration_stamp.unwrap();}
           }
        }
        add_cov(s,rel,"completed","directory_enumeration_finished");
    }
    children.sort_unstable();
    children
}
fn admit_child(s:&mut Walk,c:&Config,base:&Dir,name:&str,path:&str)->Option<Dir>{
    let child=match base.child(name){Ok(d)=>d,Err(e)=>{add_cov(s,path,"failed",errkind(&e));return None}};
    if child.identity().is_some_and(|id|s.protected_dir_ids.contains(&id)){
        s.blocked_dirs.insert(path.into());add_cov(s,path,"excluded","protected_application_directory");return None;
    }
    #[cfg(target_os="linux")] if s.simulation_mount.is_some()&&s.simulation_mount!=child.mount_id(){
        s.blocked_dirs.insert(path.into());add_cov(s,path,"skipped","cross_mount_scope");return None;
    }
    if matches!(name,"node_modules"|".pnpm"|".venv"|"__pycache__"|"target"|"build"|"dist"){
        let marker=|name:&str|!excluded(c,&join(path,name)) && child.read_relative(name,4096).ok().filter(|(_,cut)|!*cut).is_some();
        let independent=marker(".git/HEAD")
            &&["package.json","pyproject.toml","Cargo.toml","go.mod","CMakeLists.txt"].iter().any(|x|marker(x))
            &&["server.js","main.py","app.py","main.go","src/main.rs"].iter().any(|x|marker(x));
        if !independent{
            let mut r=json!({"path":path,"kind":"directory"});
            if name==".venv"&&marker("pyvenv.cfg"){r["signals"]=json!(["environment"]);}
            s.items.insert(path.into(),r);add_cov(s,path,"excluded","dependency_or_build_boundary");return None;
        }
    }
    Some(child)
}
fn inspect(s:&mut Walk,c:&Config,base:&Dir,rel:&str,depth:u8,check:&mut impl FnMut(usize)->bool,observe:&mut impl FnMut(usize)){
    for (name,path) in inspect_directory(s,c,base,rel,depth,check,observe){
        if let Some(child)=admit_child(s,c,base,&name,&path){inspect(s,c,&child,&path,depth+1,check,observe);}
        if s.canceled||s.limited{return}
    }
}

// Narrow local-origin metadata. No Git invocation, include resolution, network
// request, credential or unsupported URL is emitted.
fn public_git_origin(config:&str)->Option<String>{
    let mut section="";let mut url=None;
    for line in config.lines(){
        let line=line.trim();if line.is_empty()||line.starts_with(['#',';']){continue}
        if let Some(h)=line.strip_prefix('[').and_then(|s|s.strip_suffix(']')){
            section=h;if h.starts_with("include")||h.starts_with("url "){return None}continue
        }
        let (key,val)=line.split_once('=')?;
        if section==r#"remote "origin""#&&key.trim()=="url"{
          let v=val.trim();let rest=v.strip_prefix("https://")?;
          if rest.is_empty()||rest.len()>512||rest.contains(['@','?','#','\\','"'])||rest.chars().any(|c|c.is_control()||c.is_whitespace())||!rest.contains('/')||url.replace(v.to_owned()).is_some(){return None}
        }
    }
    url
}
fn git_metadata(root:&Dir,text:&impl Fn(&str)->Option<String>,common:&str,local:&str,head:&str)->Option<Value>{
    let main=Dir::chain(&root.original().join(common)).ok()?.last()?.identity()?;
    let own=Dir::chain(&root.original().join(local)).ok()?.last()?.identity()?;
    let current=text(&join(local,"HEAD"))?;if current.trim()!=head.trim(){return None}
    let commit=if let Some(r)=head.trim().strip_prefix("ref: "){if !r.starts_with("refs/heads/")||!relative(r){return None}text(&join(common,r))?.trim().to_owned()}else{head.trim().to_owned()};
    if !matches!(commit.len(),40|64)||!commit.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    let config=text(&join(common,"config"))?;
    Some(json!({"common_relative":common,"local_relative":local,"common_identity":main,"local_identity":own,"head_commit":commit,"remote_url":public_git_origin(&config)}))
}
fn add_git(s:&mut Walk,root:&Dir,c:&Config){
    let text=|p:&str|(!excluded(c,p)).then(||brief(root,p)).flatten();
    let ids:Vec<_>=s.coverage.iter().filter(|c|c["status"]=="completed")
        .filter_map(|c|c["path"].as_str().map(str::to_owned)).collect();
    let mut git=BTreeMap::new();
    let valid_head=|x:&str|x.trim().strip_prefix("ref: refs/heads/").map_or(
        matches!(x.trim().len(),40|64)&&x.trim().bytes().all(|b|b.is_ascii_hexdigit()),|v|!v.is_empty()&&v.len()<=255&&!v.chars().any(char::is_control));
    for dir in &ids {
        if let Some(head)=text(&join(dir,".git/HEAD")).filter(|x|valid_head(x)){
            git.insert(dir.clone(),(join(dir,".git"),head));
        }
    }
    let mut status_count=0;
    for (dir,(common,head)) in &git{
        let status=if status_count<64{status_count+=1;git_status::assess(s,root,c,dir,common,common,head)}
            else{json!({"dirty":"unknown","status_basis":"run_repository_budget"})};
        let meta=git_metadata(root,&text,common,common,head);
        let row=s.items.get_mut(dir).expect("observed");row["signals"]=json!(["git_repo"]);
        row["details"]["git"]=json!({"kind":"local_repository_metadata","branch":head.trim().strip_prefix("ref: refs/heads/"),
            "dirty":status["dirty"],"status_basis":status["status_basis"],"upstream":"unknown","ledger":meta});
    }
    for dir in ids {
        if git.contains_key(&dir){continue}
        let Some(line)=text(&join(&dir,".git"))else{continue};
        let Some(pointer)=line.trim().strip_prefix("gitdir: ")else{continue};
        let Some(metadata_path)=in_root_reference(root,&dir,pointer)else{continue};
        let Some(common_hint)=text(&join(&metadata_path,"commondir"))else{continue};
        let Some(common)=in_root_reference(root,&metadata_path,common_hint.trim())else{continue};
        let Some(back)=text(&join(&metadata_path,"gitdir"))else{continue};
        let back=back.trim();
        let reverses=in_root_reference(root,&metadata_path,back).is_some_and(|v|v==join(&dir,".git"));
        let Some((owner,_))=git.iter().find(|(_,v)|v.0==common)else{continue};
        if !reverses||!metadata_path.starts_with(&format!("{common}/worktrees/")){continue}
        let Some(head)=text(&join(&metadata_path,"HEAD")).filter(|x|valid_head(x))else{continue};
        let status=if status_count<64{status_count+=1;git_status::assess(s,root,c,&dir,&common,&metadata_path,&head)}
            else{json!({"dirty":"unknown","status_basis":"run_repository_budget"})};
        let meta=git_metadata(root,&text,&common,&metadata_path,&head);
        let row=s.items.get_mut(&dir).expect("observed");
        row["signals"]=json!(["git_repo"]);row["references"]=json!([{"target":owner,"relation":"worktree_of"}]);
        row["details"]["git"]=json!({"kind":"in_root_worktree_metadata","branch":head.trim().strip_prefix("ref: refs/heads/"),
            "dirty":status["dirty"],"status_basis":status["status_basis"],"upstream":"unknown","ledger":meta});
    }
}
fn confirm_runtime(s:&mut Walk,root:&Dir){
    let found:Vec<_>=s.items.iter().filter_map(|(path,row)|{
        let rel=row["details"]["relative_interpreter"].as_str()?;
        let base=path.rsplit_once('/').map_or(".",|x|x.0);
        let target=join(base,rel);
        (s.items.get(&target).is_some_and(|r|r["kind"]=="file")).then(||path.clone())
    }).collect();
    for p in found{
        let row=s.items.get_mut(&p).expect("observed");
        row["details"]["entry_mode"]=json!("local_interpreter_observed");
        row["signals"]=json!(["invokes_local_runtime"]);
    }
    // Record a relation from a directly observed daily wrapper to a directly
    // nested source project only after both concrete files are observed.
    let mut hashed=0usize;
    let targets:Vec<_>=s.items.iter().filter_map(|(loc,row)|{
       let exe=row["details"]["literal_wrapper_interpreter"].as_str()?;
       let script=row["details"]["literal_wrapper_script"].as_str()?;
       let base=parent(loc);let program=join(base,exe);let source=join(base,script);let child=parent(&source);
       if child==base||parent(child)!=base{return None}
       let id=|path:&str|s.items.get(path).is_some_and(|v|v["kind"]=="file"&&v["identity"]["file_id"].is_string());
       if !id(loc)||!id(&program)||!id(&source)||!s.items.get(child).is_some_and(|v|v["kind"]=="directory"&&v["identity"]["file_id"].is_string()){return None}
       let manifest=["pyproject.toml","requirements.txt","setup.py"].iter().map(|n|join(child,n)).find(|path|id(path))?;
       let mut proofs=Vec::new();
       for (name,cap) in [(loc.clone(),2048usize),(program,4*1024*1024),(source.clone(),256*1024),(manifest,256*1024)]{
          let observed=s.items.get(&name)?;
          let size=observed["size_bytes"].as_u64().filter(|n|*n<=cap as u64)? as usize;
          if hashed.saturating_add(size)>16*1024*1024{return None}hashed+=size;
          let receipt=observe_file_receipt(&root.original().join(&name),cap)?;
          if receipt["identity"]!=observed["identity"]||receipt["size"]!=observed["size_bytes"]{return None}
          if name==*loc&&receipt["sha256"]!=row["details"]["literal_wrapper_sha256"]{return None}
          proofs.push(json!({"path":name,"max_bytes":cap,"receipt":receipt}));
       }
       Some((loc.clone(),child.to_owned(),proofs))
    }).take(128).collect();
    for (loc,child,proofs) in targets{if let Some(row)=s.items.get_mut(&loc){row["details"]["distribution_witnesses"]=json!(proofs);add_edge(row,&child,"launches_source");}}

}
fn add_signal(row:&mut Value,tag:&str) {
    if !row["signals"].is_array(){row["signals"]=json!([]);}
    let list=row["signals"].as_array_mut().unwrap();
    if !list.contains(&json!(tag)){list.push(json!(tag));}
}
fn add_edge(row:&mut Value,target:&str,relation:&str){
    if !row["references"].is_array(){row["references"]=json!([]);}
    let list=row["references"].as_array_mut().unwrap();
    let edge=json!({"target":target,"relation":relation});
    if list.len()<128&&!list.contains(&edge){list.push(edge)}
}
fn parent(p:&str)->&str {p.rsplit_once('/').map_or(".",|v|v.0)}
fn leaf(p:&str)->&str {p.rsplit('/').next().unwrap_or(p)}
fn structural(s:&mut Walk,root:&Dir) {
    let dirs:Vec<_>=s.items.iter().filter(|(_,r)|r["kind"]=="directory").map(|(p,_)|p.clone()).collect();
    let mut labels=Vec::new();
    let mut edges=Vec::new();
    let mut solutions:BTreeMap<String,Vec<String>>=BTreeMap::new();
    for path in s.items.keys().filter(|n|leaf(n).ends_with(".sln")){
        solutions.entry(parent(path).to_owned()).or_default().push(path.to_owned());
    }
    let workspaces:Vec<_>=s.items.keys().filter(|n|leaf(n)=="go.work").cloned().collect();
    for path in workspaces{
        if let Some(work)=brief(root,&path){
            let owner=parent(&path);
            let mut in_use=false;
            for line in work.lines(){
                let raw=line.split("//").next().unwrap_or("").trim();
                if raw=="use ("{in_use=true;continue}
                if raw==")"{in_use=false;continue}
                let Some(loc)=(if in_use{Some(raw)}else{raw.strip_prefix("use ")})else{continue};
                let Some(rel)=loc.strip_prefix("./").filter(|r|relative(r))else{continue};
                let member=join(owner,rel);
                if s.items.get(&join(&member,"go.mod")).is_some_and(|r|r["kind"]=="file"){
                    edges.push((member,owner.to_owned(),"workspace_member"));
                }
            }
        }
    }
    for (owner,files) in &solutions {
        for path in files{
            let Some(solution)=brief(root,path)else{continue};
            for line in solution.lines().map(str::trim).filter(|l|l.starts_with("Project(\"")){
                let Some((_,args))=line.split_once('=')else{continue};
                let Some(loc)=args.split('"').nth(3)else{continue};
                let rel=loc.replace('\\',"/");
                if !relative(&rel)||!rel.to_ascii_lowercase().ends_with(".csproj"){continue}
                let manifest=join(owner,&rel);
                let member=parent(&manifest);
                if member!=owner&&s.items.get(&manifest).is_some_and(|r|r["kind"]=="file"){
                    edges.push((member.to_owned(),owner.to_owned(),"workspace_member"));
                }
            }
        }
    }
    for p in dirs{
        let seen=|name:&str|s.items.contains_key(&join(&p,name));
        if seen("pyvenv.cfg"){labels.push((p.clone(),"environment"));}
        if seen("conda-meta/history"){labels.push((p.clone(),"environment"));labels.push((p.clone(),"conda_env"));}
        if seen("package.json")&&["server.js","main.js","app.js","server.ts"].iter().any(|n|seen(n)){
            labels.push((p.clone(),"node_service"));labels.push((p.clone(),"service_entry"));
            for n in ["server.js","main.js","app.js","server.ts"]{if seen(n){labels.push((join(&p,n),"service_entry"));}}
        }
        if (seen("requirements.txt")||seen("pyproject.toml"))&&["server.py","main.py","app.py"].iter().any(|n|seen(n)){
            labels.push((p.clone(),"python_service"));labels.push((p.clone(),"service_entry"));
            for n in ["server.py","main.py","app.py"]{if seen(n){labels.push((join(&p,n),"service_entry"));}}
        }
        if seen("go.work"){labels.push((p.clone(),"go_workspace"));}
        if solutions.contains_key(&p){labels.push((p.clone(),"csharp_solution"));}
        let read_plan=|loc:&str|{
            let row=s.items.get(&join(loc,"CMakeLists.txt"))?;
            if row["details"]["content_truncated"]!=false{return None}
            let plan=cmake_literals::parse(row["text"].as_str()?)?;
            let sources=plan.executables.values().chain(plan.libraries.values()).flatten();
            if !sources.into_iter().all(|name|s.items.get(&join(loc,name)).is_some_and(|r|r["kind"]=="file")){return None}
            Some(plan)
        };
        let Some(plan)=read_plan(&p)else{continue};
        if !plan.executables.is_empty(){labels.push((p.clone(),"service_entry"));}
        // Any unsupported included child makes the relationship unproved:
        // unknown code could condition, redefine, alias or introduce targets.
        let mut children=Vec::new();let mut all_names:BTreeSet<_>=plan.executables.keys().chain(plan.libraries.keys()).cloned().collect();
        let mut all_known=true;
        for child in &plan.children{
            let sub=join(&p,child);
            let Some(childplan)=read_plan(&sub)else{all_known=false;break};
            if s.items.get(&sub).is_none_or(|r|r["kind"]!="directory")||!childplan.children.is_empty()||childplan.executables.keys().chain(childplan.libraries.keys()).any(|name|!all_names.insert(name.clone())){all_known=false;break}
            children.push((sub,childplan));
        }
        if !all_known{continue}
        let linked:BTreeSet<_>=plan.links.iter().filter(|(target,_)|plan.executables.contains_key(target)).flat_map(|(_,libraries)|libraries.iter().cloned()).collect();
        for (sub,child) in children{
            if !child.libraries.is_empty()&&child.executables.is_empty()&&child.libraries.keys().all(|x|linked.contains(x)){
                labels.push((sub.clone(),"static_component"));edges.push((sub,p.clone(),"bundled_component"));
            }
        }
    }
    for (path,row) in &s.items{
        if row["kind"]!="file"||leaf(path)!="training.toml"{continue;}
        let Some(doc)=brief(root,path)else{continue};
        for l in doc.lines(){
            let Some((key,raw))=l.split_once('=')else{continue};
            if key.trim()!="output"{continue}
            let Some(name)=raw.trim().strip_prefix('"').and_then(|s|s.strip_suffix('"')).filter(|x|relative(x))else{continue};
            let t=join(parent(path),name);
            if s.items.get(&t).is_some_and(|r|r["details"]["resource_name_only"]=="model"){
                // A local manifest claims training output. Never create ownership/dedup automatically.
                labels.push((t,"user_trained"));
            }
        }
    }
    for (p,l) in labels{if let Some(row)=s.items.get_mut(&p){add_signal(row,l)}}
    for (p,target,relation) in edges{if let Some(row)=s.items.get_mut(&p){add_edge(row,&target,relation);}}
}
fn archive_relationships(s:&mut Walk,root:&Dir){
    if s.archives.is_empty(){return}
    let mut observed:BTreeMap<&str,Vec<(&str,u64)>>=BTreeMap::new();
    for (path,row) in &s.items{
        if row["kind"]!="file"{continue;}
        if let Some(bytes)=row["size_bytes"].as_u64(){observed.entry(parent(path)).or_default().push((leaf(path),bytes));}
    }
    let mut edges=Vec::new();
    let mut budget=2*1024*1024;
    for (path,mut members) in std::mem::take(&mut s.archives){
        if members.len()<2||members.len()>32||members.iter().any(|m|!m.stored||m.size>65536){continue}
        members.sort_by(|a,b|a.name.cmp(&b.name));
        if !members.windows(2).all(|x|x[0].name!=x[1].name){continue}
        let sig:Vec<_>=members.iter().map(|m|(m.name.as_str(),u64::from(m.size))).collect();
        let dirs:Vec<_>=observed.iter().filter(|(dir,files)|**dir!="."&&**files==sig).map(|(&dir,_)|dir).take(2).collect();
        if dirs.len()!=1{continue}
        let mut chain=Vec::new();
        if parent(&path)!="." {
            for seg in parent(&path).split('/') {
                let parent: &Dir=chain.last().unwrap_or(root);
                let Ok(d)=parent.child(seg)else{chain.clear();break};
                chain.push(d);
            }
            if chain.len()!=parent(&path).split('/').count(){continue;}
        }
        let archive: &Dir=chain.last().unwrap_or(root);
        let sizes:usize=members.iter().map(|m|m.size as usize).sum();
        if sizes>budget{continue}
        budget-=sizes;
        if members.iter().all(|m|archive.read_range(leaf(&path),m.offset,m.size as usize).ok().is_some_and(|src|
            root.read_relative(&join(dirs[0],&m.name),m.size as usize).ok().is_some_and(|(dst,cut)|!cut&&src==dst))){
            edges.push((path,dirs[0].to_owned()));
        }
    }
    for (path,target) in edges {
        if let Some(row)=s.items.get_mut(&path){add_edge(row,&target,"archive_of");}
    }
}
fn confirm_resources(s:&mut Walk){
    let edges: BTreeSet<_>=std::mem::take(&mut s.connections).into_iter().collect();
    for (source,target,tag) in edges {
        if !s.items.contains_key(&source) {continue}
        let Some(dest)=s.items.get_mut(&target)else{continue};
        if tag=="environment"&&dest["kind"]!="directory" {continue}
        if tag=="model_resource"&&dest["kind"]=="file"&&dest["details"]["resource_name_only"]!="model"{continue}
        let array=if dest["signals"].is_array(){dest["signals"].as_array_mut().unwrap()}else{
            dest["signals"]=json!([]);dest["signals"].as_array_mut().unwrap()
        };
        if !array.contains(&json!(tag)){array.push(json!(tag));}
        let owner=s.items.get_mut(&source).unwrap();
        if !owner["references"].is_array(){owner["references"]=json!([]);}
        let by=owner["references"].as_array_mut().unwrap();
        let edge=json!({"target":target,"relation":"uses_resource"});
        if !by.contains(&edge){by.push(edge)}
    }
}
fn path_inside(a:&Path,b:&Path)->bool{
    #[cfg(windows)] {
        let a=a.to_string_lossy().replace('/' ,"\\").to_ascii_lowercase(); let b=b.to_string_lossy().replace('/' ,"\\").to_ascii_lowercase();
        a==b||a.strip_prefix(b.trim_end_matches('\\')).is_some_and(|s|s.starts_with('\\'))
    }
    #[cfg(not(windows))] {a.starts_with(b)}
}
pub fn scan(c:&Config,hook:impl FnMut(usize)->bool)->io::Result<Value>{
    scan_with_observer(c,hook,|_|{})
}
pub fn scan_with_observer(c:&Config,mut hook:impl FnMut(usize)->bool,mut observe:impl FnMut(usize))->io::Result<Value>{
    if c.depth>32||!clean_absolute(&c.root)||!clean_absolute(&c.stage)||path_inside(&c.stage,&c.root)
        ||c.exclude.iter().any(|x|!relative(x))||c.cancel_file.as_ref().is_some_and(|p|!clean_absolute(p)||path_inside(p,&c.root)) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"absolute root and separate existing stage/control paths; depth 0..32; relative exclusions"));
    }
    let stage=Dir::chain(&c.stage)?;
    let stage_guard=stage.last().ok_or_else(||io::Error::other("stage missing"))?;
    let control=if let Some(p)=&c.cancel_file {
        p.file_name().and_then(|n|n.to_str()).filter(|n|pathish(n)).ok_or_else(||io::Error::other("invalid cancellation filename"))?;
        Some(Dir::chain(p.parent().ok_or_else(||io::Error::other("cancellation parent missing"))?)?)
    } else {None};
    let protected_cancel=control.as_ref().and_then(|guards|guards.last()).zip(c.cancel_file.as_ref())
        .map(|(guard,p)|guard.access().join(p.file_name().expect("validated cancellation leaf")));
    let mut state=Walk::default();
    let mut check=|n|hook(n)||cancel(protected_cancel.as_deref());
    let mut code="completed";
    if check(0){state.canceled=true}
    else{match Dir::chain(&c.root){
        Ok(guards)=>{
            let root=guards.last().ok_or_else(||io::Error::other("root missing"))?;
            inspect(&mut state,c,root,".",0,&mut check,&mut observe);
            if !state.canceled&&!state.limited {
                add_git(&mut state,root,c);
                confirm_runtime(&mut state,root);
                confirm_resources(&mut state);
                installed_record::inspect_records(&mut state,root);
                structural(&mut state,root);
                archive_relationships(&mut state,root);
                if check(state.seen){state.canceled=true}
            }
        },
        Err(e)=>{
            code=if matches!(e.kind(),io::ErrorKind::NotFound|io::ErrorKind::NotConnected){"offline"}else{"failed"};
            add_cov(&mut state,".",code,errkind(&e));
        }
    }}
    if state.canceled{code="canceled";add_cov(&mut state,".",code,"explicit_cancel");}
    else if state.limited {code="limited";}
    else if code=="completed"&&!state.coverage.iter().any(|d|d["path"]=="."&&d["status"]=="completed"){code="failed"}
    state.coverage.sort_by(|a,b|(a["path"].as_str(),a["status"].as_str()).cmp(&(b["path"].as_str(),b["status"].as_str())));
    let observations=if code=="completed"{state.items.into_values().collect::<Vec<_>>()}else{vec![]};
    let mut result=json!({"schema_version":"1.0",
        "run":{"status":code,"entries_enumerated":state.seen,"depth":c.depth,"scope":"explicit_single_local_root",
          "provider":"filesystem_only","baseline_written":false,"can_auto_apply":false,"incomplete":state.coverage.iter().any(|c|c["status"]!="completed")}});
    // Move the large values into the envelope rather than serializing/cloning the forest twice via json!().
    let envelope=result.as_object_mut().expect("envelope");
    envelope.insert("observations".to_owned(),Value::Array(observations));
    envelope.insert("coverage".to_owned(),Value::Array(state.coverage));
    let work=tempfile::Builder::new().prefix("pandian-scan-").tempdir_in(stage_guard.access())?;
    let name=work.path().file_name().ok_or_else(||io::Error::other("private stage missing"))?;
    let output=c.stage.join(name).join(if code=="completed"{"observations.json"}else{"coverage.json"});
    result["run"]["stage_file"]=json!(output);
    let f=fs::OpenOptions::new().write(true).create_new(true).open(work.path().join("pending.json"))?;
    let mut writer=BufWriter::new(f);
    serde_json::to_writer(&mut writer,&result)?;
    writer.flush()?;
    writer.get_ref().sync_all()?;
    drop(writer);
    // Last checkpoint before any named staged observations become visible.
    if code=="completed"&&check(state.seen){
        result["observations"]=json!([]);
        result["coverage"].as_array_mut().expect("coverage array").push(json!({"path":".","status":"canceled","reason":"explicit_cancel"}));
        result["run"]["status"]=json!("canceled");
        result["run"]["incomplete"]=json!(true);
        result["run"]["stage_file"]=json!(null);
        return Ok(result); // private pending file is removed by TempDir.
    }
    fs::rename(work.path().join("pending.json"),work.path().join(output.file_name().expect("output leaf")))?;
    let _keep=work.keep();
    Ok(result)
}

/// Simulation-only in-memory scan. Inputs are registered literal scopes, not renderer paths.
/// Pin both directory chains through the walk and refuse aliases of the catalog.
pub fn simulation_scope(root:&Path, data:&Path, volume:&str)->io::Result<Vec<Value>>{
    let a=Dir::chain(root)?;let b=Dir::chain(data)?;
    let ad=a.last().ok_or_else(||io::Error::other("empty chain"))?;let bd=b.last().ok_or_else(||io::Error::other("empty chain"))?;
    if !ad.simulation_local()||!bd.simulation_local(){return Err(io::Error::other("unconfirmed local filesystem"))}
    #[cfg(target_os="linux")] {
      let ma=ad.mount_id().ok_or_else(||io::Error::other("mount identity unavailable"))?;
      let mb=bd.mount_id().ok_or_else(||io::Error::other("mount identity unavailable"))?;
      if ma!=mb&&ad.identity().and_then(|v|v["volume_id"].as_str().map(str::to_owned))==bd.identity().and_then(|v|v["volume_id"].as_str().map(str::to_owned)){return Err(io::Error::other("possible bind alias"))}
    }
    let identities=|x:&[Dir]|x.iter().map(|d|d.identity().ok_or_else(||io::Error::other("directory identity unavailable"))).collect::<io::Result<Vec<_>>>();
    let a=identities(&a)?;let b=identities(&b)?;
    let ai=a.last().ok_or_else(||io::Error::other("empty chain"))?;
    let bi=b.last().ok_or_else(||io::Error::other("empty chain"))?;
    if a.len()<2 || ai["volume_id"]!=volume || a.contains(bi)||b.contains(ai)||path_inside(root,data)||path_inside(data,root) {
      return Err(io::Error::new(io::ErrorKind::PermissionDenied,"unsafe scope or volume mismatch"));
    }
    Ok(a)
}
pub fn simulation_snapshot(root:&Path,data:&Path,volume:&str,depth:u8,exclude:BTreeSet<String>,expected:&[Value],mut stop:impl FnMut(usize)->bool)->io::Result<Value>{
    if depth>32||exclude.iter().any(|x|!relative(x)){return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid depth or literal exclusion"))}
    let a=Dir::chain(root)?;let b=Dir::chain(data)?;
    let actual=simulation_scope(root,data,volume)?;
    if actual!=expected || a.iter().map(Dir::identity).collect::<Option<Vec<_>>>().as_deref()!=Some(expected) {return Err(io::Error::other("scope identity changed"))}
    let protected=b.last().and_then(Dir::identity).ok_or_else(||io::Error::other("catalog identity unavailable"))?;
    if actual.contains(&protected) {return Err(io::Error::new(io::ErrorKind::PermissionDenied,"protected catalog"))}
    let c=Config{root:root.into(),stage:data.into(),depth,exclude,cancel_file:None};
    let mut state=Walk{protected_identity:Some(protected),..Default::default()};
    let dir=a.last().ok_or_else(||io::Error::other("root missing"))?;
    #[cfg(target_os="linux")] {state.simulation_mount=Some(dir.mount_id().ok_or_else(||io::Error::other("mount identity unavailable"))?);}
    inspect(&mut state,&c,dir,".",0,&mut stop,&mut |_|{});
    if !state.canceled&&!state.limited&&!stop(state.seen) {
        add_git(&mut state,dir,&c);confirm_runtime(&mut state,dir);confirm_resources(&mut state);installed_record::inspect_records(&mut state,dir);structural(&mut state,dir);archive_relationships(&mut state,dir);
    }
    let stopped=state.canceled||stop(state.seen);
    if stopped{add_cov(&mut state,".","skipped","observation_control_stopped");}
    let budget=stopped||state.limited;
    let code=if budget{"limited"}else if state.coverage.iter().any(|d|d["path"]=="."&&d["status"]=="completed"){"completed"}else{"failed"};
    let incomplete=code!="completed"||state.coverage.iter().any(|v|v["status"]!="completed");
    let partial=partial_witness(&state.items,code);
    Ok(json!({"schema_version":"1.0","run":{"status":code,"incomplete":incomplete,"entries_enumerated":state.seen,"provider":"filesystem_only","baseline_written":false,"stage_file":null},"observations":if code=="completed"{state.items.into_values().collect::<Vec<_>>()}else{vec![]},"coverage":state.coverage,"partial_observation_footprint_v53":partial}))
}
/// When discovery declines recognition of a partial walk, retain only a
/// bounded positive metadata footprint. Never send this to recognition or
/// infer that missing rows are negative evidence.
fn partial_witness(items:&BTreeMap<String,Value>,code:&str)->Value{
 if code=="completed"{return Value::Null}
 let total=items.len();
 let mut rows=Vec::new();let mut bytes=0usize;
 for (path,o) in items{
    if rows.len()>=20_000 {break}
    if path.len()>4096||!matches!(o["kind"].as_str(),Some("directory"|"file")){continue;}
    let minimal=json!({"path":path,"kind":o["kind"],"identity":o["identity"]});
    let size=minimal.to_string().len().saturating_add(1);
    if bytes.saturating_add(size)>4*1024*1024{continue;}bytes+=size;
    rows.push(minimal);
 }
 json!({"observed_total":total,"items":rows})
}
/// A selection may be saved without enumerating its children. Pin and verify only directory chain.
pub fn registerable_scope(root:&Path,data:&Path)->io::Result<String>{
 let dirs=Dir::chain(root)?;
 let id=dirs.last().and_then(Dir::identity).ok_or_else(||io::Error::other("root identity unavailable"))?;
 let vol=id["volume_id"].as_str().ok_or_else(||io::Error::other("volume unavailable"))?;
 simulation_scope(root,data,vol)?;
 Ok(vol.to_owned())
}

/// Reobserve the exact pinned directory stamp, never its contents.
pub fn observe_directory_receipt(path:&Path)->Option<Value>{
 let chain=Dir::chain(path).ok()?;chain.last()?.stable_stamp().ok()
}

/// Ordinary file metadata only (no payload read); pinned parent and
/// no-follow metadata identity/size/mtime/change-time for corroboration.
pub fn observe_regular_metadata_stamp(path:&Path)->Option<Value>{
 if !clean_absolute(path){return None}
 let chain=Dir::chain(path.parent()?).ok()?;let d=chain.last()?;let name=path.file_name()?.to_str()?;
 let stamp=d.regular_stamp(name).ok()?;
 if d.regular_stamp(name).ok().as_ref()!=Some(&stamp){return None}
 Some(stamp)
}

/// Scoped full-byte receipt; capped before reading, pinned no-follow
/// access and before/after stable stamp (never execute or read outside caller scope).
pub fn observe_file_receipt(path:&Path,limit:usize)->Option<Value>{
 use sha2::{Sha256,Digest};
 if !clean_absolute(path)||limit==0||limit>4*1024*1024{return None}
 let dirs=Dir::chain(path.parent()?).ok()?;let d=dirs.last()?;let name=path.file_name()?.to_str()?;
 let before=d.regular_stamp(name).ok()?;let size=before["size"].as_u64().filter(|n|*n<=limit as u64)?;
 let (bytes,cut)=d.read(name,limit).ok()?;
 if cut||bytes.len() as u64!=size||d.regular_stamp(name).ok().as_ref()!=Some(&before){return None}
 Some(json!({"identity":before["identity"],"size":size,"sha256":format!("{:x}",Sha256::digest(&bytes))}))
}

/// Local archive receipt: no extraction, execution or paths derived from archive bytes.
pub fn observe_archive_receipt(path:&Path)->Option<Value>{
 use sha2::{Digest,Sha256};
 if !clean_absolute(path){return None}
 let chain=Dir::chain(path.parent()?).ok()?;let d=chain.last()?;let name=path.file_name()?.to_str()?;
 let lower=name.to_ascii_lowercase();let format=if lower.ends_with(".zip"){"zip"}else if lower.ends_with(".7z"){"7z"}else if lower.ends_with(".rar"){"rar"}else{return None};
 let before=d.regular_stamp(name).ok()?;let size=before["size"].as_u64()?;let stamp=d.resource_stamp(name).ok()?;
 if stamp["identity"]!=before["identity"]||stamp["size_bytes"]!=size{return None}
 let(mut state,mut basis,mut payload,mut members,mut digest)=("unknown","full_byte_budget_exceeded",false,Vec::new(),Value::Null);
 if size<=4*1024*1024{
  let (bytes,cut)=d.read(name,4*1024*1024).ok()?;if cut||bytes.len() as u64!=size{return None}
  digest=json!(format!("{:x}",Sha256::digest(&bytes)));
  match format{
   "zip"=>if let Some(m)=archives::verified_zip_members(&bytes){state="complete";basis="zip_flat_members_crc_and_bytes_verified";payload=true;members=m}else{basis="zip_unsupported_or_invalid"},
   "7z"=>if archives::structurally_complete_7z(&bytes){state="complete";basis="7z_header_crc_structure_only"}else{basis="7z_structure_unverified"},
   "rar"=>if lower.rsplit_once(".part").is_some_and(|(_,tail)|tail.strip_suffix(".rar").is_some_and(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_digit())))&&bytes.starts_with(b"Rar!\x1A\x07"){state="partial_missing";basis="rar_multipart_unverified"}else{basis="rar_structure_unverified"},
   _=>unreachable!()
  }
 }
 if d.regular_stamp(name).ok().as_ref()!=Some(&before)||d.resource_stamp(name).ok().as_ref()!=Some(&stamp){return None}
 Some(json!({"format":format,"health_status":state,"integrity_basis":basis,"payload_verified":payload,"stamp":stamp,"file_stamp":before,"sha256":digest,"members":members}))
}

/// Explicit local archive recovery-source comparison; no extraction, no
/// program execution. Only the chosen archive container (bounded full CRC)
/// and one chosen ordinary target file are read, using expected same-handle
/// identities before any bytes. Existing V71 receipt bytes remain unchanged.
pub fn verify_zip_recovery(source_root:&Path,source_root_id:&Value,archive_rel:&str,archive_receipt:&Value,target_root:&Path,target_root_id:&Value,target_rel:&str,target_file:&Value)->Option<Value>{
 use sha2::{Sha256,Digest};use std::time::{Instant,Duration};
 if !relative(archive_rel)||!relative(target_rel)||target_rel.contains('/')||!archive_rel.to_ascii_lowercase().ends_with(".zip"){return None}
 if archive_receipt["format"]!="zip"||archive_receipt["health_status"]!="complete"||archive_receipt["payload_verified"]!=true{return None}
 let start=Instant::now();
 fn read(root:&Path,root_id:&Value,rel:&str,expected:&Value,limit:usize)->Option<(Vec<u8>,Value,u64)>{
  let parent_path=root.join(rel);let root_chain=Dir::chain(root).ok()?;
  let root_dir=root_chain.last()?;if root_dir.identity().as_ref()!=Some(root_id)||!root_dir.simulation_local(){return None}
  let chain=Dir::chain(parent_path.parent()?).ok()?;
  if chain.len()<root_chain.len()||root_chain.iter().zip(&chain).any(|(a,b)|a.identity()!=b.identity())||chain.last()?.volume_instance()!=root_dir.volume_instance(){return None}
  let d=chain.last()?;d.read_witnessed(parent_path.file_name()?.to_str()?,expected,limit).ok()
 }
 // Reject same physical source/target before touching their payloads.
 let source_id=&archive_receipt["stamp"]["identity"];
 let target_id=&target_file["physical"]["identity"];
 if source_id==target_id||source_id["volume_id"]!=source_root_id["volume_id"]||target_id["volume_id"]!=target_root_id["volume_id"]{return None}
 let (archive,archive_stamp,archive_links)=read(source_root,source_root_id,archive_rel,&archive_receipt["file_stamp"],4*1024*1024)?;
 if archive_stamp["identity"]!=*source_id||archive_links!=archive_receipt["stamp"]["link_count"].as_u64()?||archive.len() as u64!=archive_receipt["stamp"]["size_bytes"].as_u64()?||archive_receipt["sha256"]!=format!("{:x}",Sha256::digest(&archive)){return None}
 let (members,decoded,crc)=archives::verified_zip_selected(&archive,target_rel)?;
 if json!(members)!=archive_receipt["members"]||start.elapsed()>Duration::from_secs(5){return None}
 let (target,stamp,links)=read(target_root,target_root_id,target_rel,&target_file["stamp"],65536)?;
 if stamp["identity"]!=*target_id||links!=target_file["physical"]["link_count"].as_u64()?||target!=decoded||start.elapsed()>Duration::from_secs(5){return None}
 // Final path metadata checks catch changes after the other file was read.
 let source_again=Dir::chain(source_root.join(archive_rel).parent()?).ok()?;
 let target_again=Dir::chain(target_root.join(target_rel).parent()?).ok()?;
 if source_again.last()?.regular_stamp(archive_rel.rsplit('/').next()?).ok()?!=archive_stamp||target_again.last()?.regular_stamp(target_rel).ok()?!=stamp{return None}
 if observe_item_identity(source_root).as_ref()!=Some(source_root_id)||observe_item_identity(target_root).as_ref()!=Some(target_root_id){return None}
 Some(json!({"source_archive_identity":source_id,"target_identity":target_id,"archive_sha256":archive_receipt["sha256"],"archive_blake3":blake3::hash(&archive).to_hex().to_string(),"member_sha256":format!("{:x}",Sha256::digest(&decoded)),"member_blake3":blake3::hash(&decoded).to_hex().to_string(),"target_blake3":blake3::hash(&target).to_hex().to_string(),"member_crc32":format!("{crc:08x}"),"member_size":target.len(),"direct_byte_equality":true,"archive_all_members_crc_verified":true,"archive_bytes_read":archive.len(),"target_bytes_read":target.len(),"content_returned":false,"files_written":false}))
}
/// Bounded metadata-only, no model-file contents are read.
pub fn observe_resource_stamp(path:&Path)->Option<Value>{
 if !clean_absolute(path){return None}let dirs=Dir::chain(path.parent()?).ok()?;dirs.last()?.resource_stamp(path.file_name()?.to_str()?).ok()
}
/// Exact bounded config declaration only. No config content returned.
pub fn resource_config_claim(root:&Path,rel:&str,training:bool)->Option<Value>{
 use sha2::{Digest,Sha256};
 if !relative(rel){return None}let absolute=root.join(rel);let dirs=Dir::chain(absolute.parent()?).ok()?;let d=dirs.last()?;let name=absolute.file_name()?.to_str()?;
 if (training&&name!="training.toml")||(!training&&name!="settings.json"){return None}
 let stamp=d.regular_stamp(name).ok()?;let (bytes,cut)=d.read(name,DOC).ok()?;if cut||bytes.len() as u64!=stamp["size"].as_u64()?||d.regular_stamp(name).ok().as_ref()!=Some(&stamp){return None}
 let text=std::str::from_utf8(&bytes).ok()?;let base=parent(rel);
 let mut targets=BTreeSet::new();
 if training{
    let mut found=0;for l in text.lines(){let Some((key,raw))=l.split_once('=')else{continue};if key.trim()!="output"{continue}found+=1;let r=raw.trim().strip_prefix('"')?.strip_suffix('"')?;if !relative(r){return None}targets.insert(join(base,r));}if found!=1{return None}
 }else{
    let parsed=strict_config::parse(text)?;
    for key in ["model","model_path"]{if let Some(x)=parsed.get(key){let r=x.as_str()?.replace('\\',"/");targets.insert(edge_rel(base,&r)?);}}if targets.len()!=1{return None}
 }
 Some(json!({"config_path":rel,"identity":stamp["identity"],"sha256":format!("{:x}",Sha256::digest(&bytes)),"targets":targets,"training":training}))
}

/// Explicit local environment path, validated as a literal config reference, not runtime binding.
pub fn suite_environment_claim(root:&Path,rel:&str)->Option<Value>{
 use sha2::{Digest,Sha256};
 if !relative(rel){return None}let p=root.join(rel);let dirs=Dir::chain(p.parent()?).ok()?;let d=dirs.last()?;let name=p.file_name()?.to_str()?;
 if name!="settings.json"{return None}let before=d.regular_stamp(name).ok()?;let(bytes,cut)=d.read(name,DOC).ok()?;
 if cut||bytes.len() as u64!=before["size"].as_u64()?||d.regular_stamp(name).ok().as_ref()!=Some(&before){return None}
 let parsed=strict_config::parse(std::str::from_utf8(&bytes).ok()?)?;let target=edge_rel(parent(rel),parsed["environment"].as_str()?)?;
 Some(json!({"config_path":rel,"identity":before["identity"],"sha256":format!("{:x}",Sha256::digest(&bytes)),"target":target,"runtime_verified":false}))
}
/// Reobserve only the exact physical object identity; no content, links, or executable launch.
/// Caller must already restrict path to a selected, pinned root and validate scope identity.
pub fn observe_item_identity(path:&Path)->Option<Value>{
    if !clean_absolute(path){return None}
    if let Ok(dirs)=Dir::chain(path){return dirs.last().and_then(Dir::identity)}
    observe_regular_identity(path)
}

/// One explicitly selected physical regular file; bounded hash when small,
/// metadata receipt (not claimed content verification) for large executables.
pub fn observe_component_stamp(path:&Path)->Option<Value>{
 if !clean_absolute(path){return None}
 let dirs=Dir::chain(path.parent()?).ok()?;let d=dirs.last()?;let name=path.file_name()?.to_str()?;
 let first=d.regular_stamp(name).ok()?;let r=d.resource_stamp(name).ok()?;
 if first["identity"]!=r["identity"]||first["size"]!=r["size_bytes"]||d.regular_stamp(name).ok().as_ref()!=Some(&first){return None}
 let sha=if first["size"].as_u64()?<=4*1024*1024{observe_file_receipt(path,4*1024*1024)?["sha256"].clone()}else{Value::Null};
 if d.regular_stamp(name).ok().as_ref()!=Some(&first){return None}
 Some(json!({"identity":r["identity"],"link_count":r["link_count"],"stamp":first,"sha256":sha}))
}
/// Exact observed ordinary file only; never return a directory identity.
pub fn observe_regular_identity(path:&Path)->Option<Value>{
    if !clean_absolute(path){return None}
    let parent=path.parent()?;
    let name=path.file_name()?.to_str()?;
    let dirs=Dir::chain(parent).ok()?;
    let dir=dirs.last()?;
    #[cfg(windows)]{dir.identity_at(name)}
    #[cfg(target_os="linux")]{
        let f=dir.open_at(name,libc::O_PATH).ok()?;
        let m=f.metadata().ok()?;
        if !m.is_file()||is_link(&m){return None}
        pinned::linux_identity(&m)
    }
    #[cfg(not(any(windows,target_os="linux")))]{None}
}

/// Whole-drive or folder scan only after independent scope service produced an
/// identity-anchored explicit plan. All app-owned protected directories below
/// the selected root are pinned and excluded, including actual physical aliases.
pub fn planned_snapshot(root:&Path,volume:&str,expected_root:&Value,depth:u8,mut excludes:BTreeSet<String>,protected:&[(PathBuf,Option<String>,Value)],mut stop:impl FnMut(usize)->bool)->io::Result<Value>{
 if depth>32||excludes.iter().any(|p|!relative(p)){return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid scope plan"))}
 let guards=Dir::chain(root)?;let dir=guards.last().ok_or_else(||io::Error::other("root missing"))?;
 if !dir.simulation_local()||dir.identity().as_ref()!=Some(expected_root)||expected_root["volume_id"]!=volume{return Err(io::Error::other("scope identity changed"))}
 let mut protect_handles=Vec::new();let mut ids=vec![];let mut protected_paths=BTreeSet::new();
 for (abs,relative_name,expected) in protected{
   let chain=Dir::chain(abs)?;
   let leaf=chain.last().and_then(Dir::identity).ok_or_else(||io::Error::other("protected scope identity unavailable"))?;
   if &leaf!=expected||guards.iter().any(|d|d.identity().as_ref()==Some(&leaf)){return Err(io::Error::other("protected scope identity changed or root is protected"))}
   ids.push(leaf);
   if let Some(rel)=relative_name{
      if !relative(rel)||!path_inside(abs,root){return Err(io::Error::other("invalid protected scope relative prefix"))}
      excludes.insert(rel.clone());protected_paths.insert(rel.clone());
   }else if path_inside(abs,root){return Err(io::Error::other("missing protected exclusion"))}
   protect_handles.push(chain);
 }
 let mut c=Config{root:root.into(),stage:root.into(),depth,exclude:excludes,cancel_file:None};
 let mut state=Walk{protected_dir_ids:ids,protected_paths,..Default::default()};
 #[cfg(target_os="linux")] {state.simulation_mount=Some(dir.mount_id().ok_or_else(||io::Error::other("mount identity unavailable"))?);}
 inspect(&mut state,&c,dir,".",0,&mut stop,&mut |_|{});
 c.exclude.extend(state.blocked_dirs.iter().cloned());
 if !state.canceled&&!state.limited&&!stop(state.seen){
   add_git(&mut state,dir,&c);confirm_runtime(&mut state,dir);confirm_resources(&mut state);installed_record::inspect_records(&mut state,dir);structural(&mut state,dir);archive_relationships(&mut state,dir);
 }
 let stopped=state.canceled||stop(state.seen);
 if stopped{add_cov(&mut state,".","skipped","observation_control_stopped");}
 let budget=stopped||state.limited;
 let code=if budget{"limited"}else if state.coverage.iter().any(|d|d["path"]=="."&&d["status"]=="completed"){"completed"}else{"failed"};
 let incomplete=code!="completed"||state.coverage.iter().any(|v|v["status"]!="completed");
 let partial=partial_witness(&state.items,code);
 Ok(json!({"schema_version":"1.0","run":{"status":code,"incomplete":incomplete,"entries_enumerated":state.seen,"provider":"filesystem_only","baseline_written":false},"observations":if code=="completed"{state.items.into_values().collect::<Vec<_>>()}else{vec![]},"coverage":state.coverage,"partial_observation_footprint_v53":partial}))
}

#[cfg(all(test,target_os="linux"))]
mod partial_witness_tests {
 use super::*;
 #[test]
 fn partial_real_walk_retains_only_positive_metadata_without_recognizer_payload(){
    let d=tempfile::tempdir().unwrap();let root=d.path().join("observe");
    fs::create_dir(&root).unwrap();
    for i in 0..160{fs::write(root.join(format!("obs-{i:03}.exe")),b"PLANTED_CONTENT_NOT_READ").unwrap();}
    let identity=observe_item_identity(&root).unwrap();
    let volume=identity["volume_id"].as_str().unwrap();
    let limited=planned_snapshot(&root,volume,&identity,5,BTreeSet::new(),&[],|n|n>=64).unwrap();
    assert_eq!(limited["run"]["status"],"limited");assert_eq!(limited["observations"],json!([]));
    let w=&limited["partial_observation_footprint_v53"];
    assert!(w["observed_total"].as_u64().unwrap()>1);
    let rows=w["items"].as_array().unwrap();assert!(rows.iter().any(|r|r["kind"]=="file"&&r["identity"]["file_id"].is_string()));
    assert!(rows.iter().all(|v|v.get("text").is_none()&&v.get("signals").is_none()));
    assert!(!w.to_string().contains("PLANTED_CONTENT_NOT_READ"));
 }
}

pub mod shallow_zip_format;
pub mod shallow_msi_format;
pub mod shallow_gguf_format;

pub mod shallow_safetensors_format;

pub mod shallow_obsidian;
pub mod shallow_ai_bundle;
pub mod shallow_independent_entry;
pub mod shallow_portable_statement;
pub mod conda_base;
pub mod cargo_project_structure;
pub mod node_project_structure;

//! Small static launcher/package structure witness. Never executes a script
//! or reads an application source file, model payload or arbitrary document.
use crate::{clean_absolute,relative,pinned::Dir};
use serde_json::{json,Value};
use std::{collections::BTreeMap,io::{Read,Seek,SeekFrom},path::Path};
#[path="shallow_bundle_resource_probe.rs"] mod resource_probe;
pub use resource_probe::resource_dir;
pub const MAX_LAUNCHER_BYTES:usize=16*1024;
pub const MAX_LAUNCHERS:usize=8;
fn same_volume(dir:&Dir,root:&Value,instance:&str)->bool{
    dir.identity().is_some_and(|i|i["volume_id"]==root["volume_id"])&&dir.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance))
}
fn anchored(chain:&[Dir],root:&[Dir])->bool{chain.len()>=root.len()&&root.iter().zip(chain).all(|(a,b)|a.identity()==b.identity())}
fn local_path(token:&str)->Option<String>{
    let s=token.strip_prefix("%~dp0").or_else(||token.strip_prefix("%~DP0")).unwrap_or(token);
    let s=s.strip_prefix(".\\").or_else(||s.strip_prefix("./")).unwrap_or(s).replace('\\',"/");
    if s.is_empty()||s.contains(['%',':','!','^','&','|','<','>','\0','*','?'])||!relative(&s){return None}
    Some(s)
}
fn tokens(line:&str)->Option<Vec<String>>{
    let line=line.trim().strip_prefix('@').unwrap_or(line.trim());
    if line.is_empty()||line.contains(['&','|','<','>','^','!','\0']){return None;}
    let mut parts=Vec::new();let mut word=String::new();let mut quoted=false;
    for c in line.chars(){
        match c{
            '"'=>quoted=!quoted,
            c if c.is_ascii_whitespace()&&!quoted=>{if !word.is_empty(){parts.push(std::mem::take(&mut word));}},
            c=>word.push(c)
        }
    }
    if quoted{return None}if !word.is_empty(){parts.push(word)}
    Some(parts)
}
fn parse(line:&str)->Option<(String,String,Option<String>)>{
    let t=tokens(line)?;
    let runtime=local_path(t.first()?)?;let application=local_path(t.get(1)?)?;
    if !runtime.to_ascii_lowercase().ends_with("/python.exe")||!application.to_ascii_lowercase().ends_with(".py") {return None;}
    // Deliberately only a single static direct command, ignoring complex
    // shell expansions; arbitrary other arguments are not recorded.
    if t.iter().skip(2).any(|a|a.contains('%')&&!a.starts_with("%~dp0")&&!a.starts_with("%~DP0")){return None}
    let mut resource=None;
    for p in t[2..].windows(2){
        if ["--model-dir","--model_dir","--model-path","--model_path","--models-dir","--models_dir"].contains(&p[0].as_str()){
            let path=local_path(&p[1])?;
            if resource.replace(path).is_some(){return None;}
        }
    }
    Some((runtime,application,resource))
}
fn key(s:&str)->String{s.to_ascii_lowercase()}
fn under(path:&str,dir:&str)->bool{path.strip_prefix(dir).is_some_and(|s|s.starts_with('/'))}
pub fn model_resource_path(path:&str)->bool{
    let p=path.to_ascii_lowercase();
    let Some((dir,file))=p.rsplit_once('/')else{return false};
    dir.split('/').any(|part|matches!(part,"models"|"pretrained_models"|"model_weights"|"checkpoints"))&&
        [".safetensors",".gguf",".pth",".ckpt",".pt",".onnx"].iter().any(|s|file.ends_with(s))
}
fn checked_file<'a>(base:&Path,chain:&[Dir],root:&Value,instance:&str,relative_path:&str,expected_size:u64)->Option<(Dir,String,Value)>{
    if !relative(relative_path)||expected_size==0{return None;}
    let path=base.join(relative_path);
    let name=path.file_name()?.to_str()?.to_owned();
    let chain_now=Dir::chain(path.parent()?).ok()?;
    if !anchored(&chain_now,chain){return None;}
    let dir=chain_now.into_iter().last()?;
    if !same_volume(&dir,root,instance){return None}
    let stamp=dir.regular_stamp(&name).ok()?;
    if stamp["identity"]["volume_id"]!=root["volume_id"]||stamp["size"].as_u64()!=Some(expected_size)||dir.regular_stamp(&name).ok().as_ref()!=Some(&stamp){return None}
    Some((dir,name,stamp))
}
fn witness(path:&str,stamp:&Value)->Value{json!({"relative_path":path,"identity":stamp["identity"],"size_bytes":stamp["size"]})}
fn pe_header(dir:&Dir,name:&str,stamp:&Value)->bool{
    let Some(size)=stamp["size"].as_u64()else{return false};
    if size<90{return false;}
    let Ok(mut file)=dir.regular(name)else{return false};
    if crate::pinned::stable_stamp(&file,false).ok().as_ref()!=Some(stamp){return false;}
    let mut dos=[0u8;64];if file.read_exact(&mut dos).is_err(){return false;}
    if &dos[..2]!=b"MZ"{return false;}
    let offset=u32::from_le_bytes(dos[60..64].try_into().unwrap()) as u64;
    if !(64..=65536).contains(&offset)||offset+26>size{return false;}
    let mut pe=[0u8;26];if file.seek(SeekFrom::Start(offset)).is_err()||file.read_exact(&mut pe).is_err(){return false;}
    let machine=u16::from_le_bytes([pe[4],pe[5]]);
    let sections=u16::from_le_bytes([pe[6],pe[7]]);
    let optional=u16::from_le_bytes([pe[20],pe[21]]) as u64;
    let magic=u16::from_le_bytes([pe[24],pe[25]]);
    &pe[..4]==b"PE\0\0"&&matches!(machine,0x14c|0x8664|0xaa64)&&sections>0&&optional>=2&&
        matches!(magic,0x10b|0x20b)&&offset+24+optional<=size&&crate::pinned::stable_stamp(&file,false).ok().as_ref()==Some(stamp)&&dir.regular_stamp(name).ok().as_ref()==Some(stamp)
}
/// Paths are relative to the candidate root and already present in R4. A
/// capped launcher count limits reads per root. Only an already authenticated local
/// runtime/app with a literal model argument or paired media tool can trigger the
/// bounded metadata fallback on model directories the same shallow walk saw.
pub fn observe(root:&Path,identity:&Value,instance:&str,base_rel:&str,launchers:&[(String,u64)],files:&BTreeMap<String,(String,u64)>,resource_dirs:&[String])->Option<Value>{
    if !clean_absolute(root)||!(base_rel=="."||relative(base_rel)){return None}
    let roots=Dir::chain(root).ok()?;let anchor=roots.last()?;
    if anchor.identity().as_ref()!=Some(identity)||!same_volume(anchor,identity,instance){return None}
    let base=if base_rel=="."{root.to_owned()}else{root.join(base_rel)};
    let chain=Dir::chain(&base).ok()?;let dir=chain.last()?;
    if !anchored(&chain,&roots)||!same_volume(dir,identity,instance){return None}
    let id=dir.identity()?;let stamp=dir.stable_stamp().ok()?;
    let mut proof=json!({"directory_identity":id,"directory_stamp":stamp,"status":"pending","reason":"ai_bundle_static_binding_unconfirmed",
        "launcher":null,"runtime":null,"application":null,"resource":null,"resource_binding":null,"resource_reference":null,"supporting_tool":null,
        "launcher_bytes_read":0,"launcher_text_retained":false,"resource_contents_read":false,"execution_verified":false});
    let mut total=0usize;
    let mut probed=false;
    for (launcher,size) in launchers.iter().take(MAX_LAUNCHERS){
        if *size==0||*size>MAX_LAUNCHER_BYTES as u64{continue}
        let Some((parent,name,launch_stamp))=checked_file(&base,&chain,identity,instance,launcher,*size)else{continue};
        let Ok((bytes,_,_))=parent.read_witnessed(&name,&launch_stamp,MAX_LAUNCHER_BYTES)else{continue};
        total+=bytes.len();
        // UTF-8/ASCII only. Unknown code pages and nonliteral paths are pending.
        let Ok(text)=std::str::from_utf8(&bytes)else{continue};
        for line in text.trim_start_matches('\u{feff}').lines(){
            let Some((runtime,app,declared))=parse(line)else{continue};
            let Some((runtime_path,runtime_size))=files.get(&key(&runtime))else{continue};
            let Some((app_path,app_size))=files.get(&key(&app))else{continue};
            let Some((rt_parent,rt_name,rt_stamp))=checked_file(&base,&chain,identity,instance,runtime_path,*runtime_size)else{continue};
            if !pe_header(&rt_parent,&rt_name,&rt_stamp){continue;}
            let Some((_,_,app_stamp))=checked_file(&base,&chain,identity,instance,app_path,*app_size)else{continue};
            proof["launcher"]=witness(launcher,&launch_stamp);proof["runtime"]=witness(runtime_path,&rt_stamp);proof["application"]=witness(app_path,&app_stamp);
            proof["reason"]=json!("ai_bundle_resource_unconfirmed");
            let tool_path=runtime_path.rsplit_once('/').map(|(d,_)|format!("{d}/ffmpeg.exe"));
            let tool=tool_path.and_then(|p|files.get(&key(&p))).and_then(|(p,n)|{
                let (d,name,s)=checked_file(&base,&chain,identity,instance,p,*n)?;
                (s["identity"]!=rt_stamp["identity"]&&pe_header(&d,&name,&s)).then(||witness(p,&s))
            });
            for (resource_path,n) in files.values().filter(|(p,_)|model_resource_path(p)){
                let explicit=declared.as_ref().is_some_and(|path|key(resource_path)==key(path)||under(&key(resource_path),&key(path)));
                if !explicit&&tool.is_none(){continue}
                let Some((_,_,resource_stamp))=checked_file(&base,&chain,identity,instance,resource_path,*n)else{continue};
                let identities=[&launch_stamp["identity"],&rt_stamp["identity"],&app_stamp["identity"],&resource_stamp["identity"]];
                if identities.iter().enumerate().any(|(i,x)|identities[..i].contains(x)){continue}
                proof["resource"]=witness(resource_path,&resource_stamp);
                proof["resource_binding"]=json!(if explicit{"explicit_model_argument"}else{"local_tool_and_model_layout"});
                proof["resource_reference"]=if explicit{json!(declared)}else{Value::Null};
                proof["supporting_tool"]=tool.clone().unwrap_or(Value::Null);
                proof["status"]=json!("verified");proof["reason"]=json!("ai_python_bundle_structure_v1");
                break
            }
            if proof["status"]!="verified"&&!probed&&(tool.is_some()||declared.is_some()){
                probed=true;
                if let Some((path,_,s,hint))=resource_probe::probe(&base,&chain,identity,instance,resource_dirs,declared.as_deref(),tool.is_some()){
                    let explicit=declared.as_ref().is_some_and(|d|key(&path)==key(d)||under(&key(&path),&key(d)));
                    let distinct=[&launch_stamp["identity"],&rt_stamp["identity"],&app_stamp["identity"],&s["identity"]];
                    if (explicit||tool.is_some())&&!distinct.iter().enumerate().any(|(i,x)|distinct[..i].contains(x)){
                        proof["resource"]=witness(&path,&s);
                        proof["resource_binding"]=json!(if explicit{"explicit_model_argument"}else{"local_tool_and_model_layout"});
                        proof["resource_reference"]=if explicit{json!(declared)}else{Value::Null};
                        proof["supporting_tool"]=tool.clone().unwrap_or(Value::Null);
                        proof["resource_probe"]=hint;proof["status"]=json!("verified");
                        proof["reason"]=json!("ai_python_bundle_structure_v1");
                    }
                }
            }
            if proof["status"]=="verified"{break}
        }
        if proof["status"]=="verified"{break}
    }
    proof["launcher_bytes_read"]=json!(total);
    if dir.stable_stamp().ok().as_ref()!=Some(&stamp)||Dir::chain(root).ok()?.last()?.identity().as_ref()!=Some(identity)||
       Dir::chain(&base).ok()?.last()?.identity().as_ref()!=Some(&id)||!anchor.volume_instance()?.eq_ignore_ascii_case(instance){return None}
    Some(proof)
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn s4a_static_launcher_literals_only(){
  assert_eq!(parse(r#""%~dp0runtime\python.exe" "%~dp0webui.py" --model-dir "%~dp0models""#),Some(("runtime/python.exe".into(),"webui.py".into(),Some("models".into()))));
  assert!(parse(r"runtime\python.exe webui.py").is_some());
  for bad in [r"C:\Python\python.exe webui.py",r"runtime\python.exe ..\webui.py",r"runtime\python.exe %APP%",r"runtime\python.exe webui.py & calc",r"runtime\python.exe webui.py --model-dir ..\models",r"call runtime\python.exe webui.py"]{assert!(parse(bad).is_none(),"{bad}")}
 }
}

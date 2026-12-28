//! Pinned Cargo manifest read and metadata-only local Rust source witness.
//! The generic planner callback is pure and supplied by the existing rules
//! crate, avoiding a second TOML dependency or scanner-side Cargo invocation.
use crate::{clean_absolute,relative,pinned::Dir};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::path::Path;
pub struct Plan{pub package:String,pub workspace_declared:bool,pub targets:Vec<(String,&'static str,&'static str)>}
const LIMIT:usize=64*1024;
fn same_volume(d:&Dir,root:&Value,instance:&str)->bool{
    d.identity().is_some_and(|i|i["volume_id"]==root["volume_id"])&&d.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance))
}
fn anchored(chain:&[Dir],roots:&[Dir])->bool{chain.len()>=roots.len()&&roots.iter().zip(chain).all(|(a,b)|a.identity()==b.identity())}
pub fn verify(root:&Path,root_id:&Value,instance:&str,base_rel:&str,size:u64,parse:impl FnOnce(&[u8])->Result<Plan,&'static str>)->Result<Value,&'static str>{
    if !clean_absolute(root)||!(base_rel=="."||relative(base_rel)){return Err("cargo_directory_unconfirmed")}
    if size==0||size>LIMIT as u64{return Err("cargo_manifest_budget")}
    let anchors=Dir::chain(root).map_err(|_|"cargo_directory_unconfirmed")?;
    let anchor=anchors.last().ok_or("cargo_directory_unconfirmed")?;
    if anchor.identity().as_ref()!=Some(root_id)||!same_volume(anchor,root_id,instance){return Err("cargo_directory_unconfirmed")}
    let base=if base_rel=="."{root.to_path_buf()}else{root.join(base_rel)};
    let chain=Dir::chain(&base).map_err(|_|"cargo_directory_unconfirmed")?;
    let dir=chain.last().ok_or("cargo_directory_unconfirmed")?;
    if !anchored(&chain,&anchors)||!same_volume(dir,root_id,instance){return Err("cargo_directory_unconfirmed")}
    let id=dir.identity().ok_or("cargo_directory_unconfirmed")?;
    let dir_stamp=dir.stable_stamp().map_err(|_|"cargo_directory_unconfirmed")?;
    let witness=dir.regular_stamp("Cargo.toml").map_err(|_|"cargo_manifest_unconfirmed")?;
    if witness["identity"]["volume_id"]!=root_id["volume_id"]||witness["size"].as_u64()!=Some(size){return Err("cargo_manifest_unconfirmed")}
    let (bytes,stamp,_)=dir.read_witnessed("Cargo.toml",&witness,LIMIT).map_err(|_|"cargo_manifest_unconfirmed")?;
    let plan=parse(&bytes)?;
    if plan.targets.len()>16{return Err("cargo_target_unconfirmed")}
    for (path,kind,basis) in plan.targets{
        if !relative(&path)||!path.ends_with(".rs")||path.split('/').count()>4||
            !matches!(kind,"lib"|"bin")||!matches!(basis,"default"|"explicit"){continue}
        let source=base.join(&path);
        let Some(parent)=source.parent()else{continue};let Some(name)=source.file_name().and_then(|s|s.to_str())else{continue};
        let Ok(source_chain)=Dir::chain(parent)else{continue};
        if !anchored(&source_chain,&chain){continue}
        let Some(source_dir)=source_chain.last()else{continue};
        if !same_volume(source_dir,root_id,instance){continue}
        // Opening only metadata handles -- never open or hash Rust source text.
        let Ok(entry)=source_dir.regular_stamp(name)else{continue};
        if entry["identity"]["volume_id"]!=root_id["volume_id"]||entry["identity"]==stamp["identity"]||
            !entry["size"].as_u64().is_some_and(|n|n>0)||source_dir.regular_stamp(name).ok().as_ref()!=Some(&entry){continue}
        if dir.stable_stamp().ok().as_ref()!=Some(&dir_stamp)||dir.regular_stamp("Cargo.toml").ok().as_ref()!=Some(&stamp)||
            Dir::chain(root).ok().and_then(|v|v.last()?.identity()).as_ref()!=Some(root_id)||
            Dir::chain(&base).ok().and_then(|v|v.last()?.identity()).as_ref()!=Some(&id)||
            !anchor.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance)){return Err("cargo_directory_unconfirmed")}
        return Ok(json!({"directory_identity":id,"directory_stamp":dir_stamp,"package_name":plan.package,
            "manifest":{"path":"Cargo.toml","identity":stamp["identity"],"size_bytes":size,
                "sha256":format!("{:x}",Sha256::digest(&bytes))},
            "source_target":{"relative_path":path,"kind":kind,"basis":basis,"identity":entry["identity"],"size_bytes":entry["size"]},
            "workspace_declared":plan.workspace_declared,"workspace_members_verified":false,"manifest_text_retained":false,
            "source_contents_read":false,"execution_verified":false}));
    }
    Err("cargo_target_unconfirmed")
}

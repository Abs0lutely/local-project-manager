//! Read one pinned bounded package.json and verify only local target metadata.
use crate::{clean_absolute,relative,pinned::Dir};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::path::Path;
pub struct Plan{pub package:String,pub private:Option<bool>,pub metadata_basis:&'static str,pub targets:Vec<(String,&'static str)>}
const LIMIT:usize=64*1024;
fn same_volume(d:&Dir,root:&Value,instance:&str)->bool{
    d.identity().is_some_and(|i|i["volume_id"]==root["volume_id"])&&d.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance))
}
fn anchored(chain:&[Dir],roots:&[Dir])->bool{chain.len()>=roots.len()&&roots.iter().zip(chain).all(|(a,b)|a.identity()==b.identity())}
fn regular(dir:&Dir,name:&str,root:&Value)->Option<Value>{
    let stamp=dir.regular_stamp(name).ok()?;
    if stamp["identity"]["volume_id"]!=root["volume_id"]||!stamp["size"].as_u64().is_some_and(|n|n>0)||dir.regular_stamp(name).ok().as_ref()!=Some(&stamp){return None}
    Some(stamp)
}
fn witness(path:&str,stamp:&Value)->Value{json!({"relative_path":path,"identity":stamp["identity"],"size_bytes":stamp["size"]})}
pub fn verify(root:&Path,root_id:&Value,instance:&str,base_rel:&str,size:u64,parse:impl FnOnce(&[u8])->Result<Plan,&'static str>)->Result<Value,&'static str>{
    if !clean_absolute(root)||!(base_rel=="."||relative(base_rel)){return Err("node_directory_unconfirmed")}
    if size==0||size>LIMIT as u64{return Err("node_manifest_budget")}
    let anchors=Dir::chain(root).map_err(|_|"node_directory_unconfirmed")?;
    let anchor=anchors.last().ok_or("node_directory_unconfirmed")?;
    if anchor.identity().as_ref()!=Some(root_id)||!same_volume(anchor,root_id,instance){return Err("node_directory_unconfirmed")}
    let base=if base_rel=="."{root.to_path_buf()}else{root.join(base_rel)};
    let chain=Dir::chain(&base).map_err(|_|"node_directory_unconfirmed")?;
    let dir=chain.last().ok_or("node_directory_unconfirmed")?;
    if !anchored(&chain,&anchors)||!same_volume(dir,root_id,instance){return Err("node_directory_unconfirmed")}
    let id=dir.identity().ok_or("node_directory_unconfirmed")?;
    let dir_stamp=dir.stable_stamp().map_err(|_|"node_directory_unconfirmed")?;
    let expected=dir.regular_stamp("package.json").map_err(|_|"node_manifest_unconfirmed")?;
    if expected["identity"]["volume_id"]!=root_id["volume_id"]||expected["size"].as_u64()!=Some(size){return Err("node_manifest_unconfirmed")}
    let (bytes,stamp,_)=dir.read_witnessed("package.json",&expected,LIMIT).map_err(|_|"node_manifest_unconfirmed")?;
    let plan=parse(&bytes)?;
    if plan.targets.len()>16{return Err("node_target_unconfirmed")}
    for (path,basis) in plan.targets{
        if !relative(&path)||path.split('/').count()>4{continue}
        let source=base.join(&path);
        let Some(parent)=source.parent()else{continue};let Some(leaf)=source.file_name().and_then(|s|s.to_str())else{continue};
        let Ok(source_chain)=Dir::chain(parent)else{continue};
        if !anchored(&source_chain,&chain){continue}
        let Some(source_dir)=source_chain.last()else{continue};
        if !same_volume(source_dir,root_id,instance){continue}
        let Some(entry)=regular(source_dir,leaf,root_id)else{continue};
        if entry["identity"]==stamp["identity"]{continue}
        let vite_layout=if basis=="vite_layout"{
            let Some(html)=regular(dir,"index.html",root_id)else{continue};
            let Some((config,cs))=["vite.config.ts","vite.config.js","vite.config.mjs","vite.config.mts","vite.config.cjs","vite.config.cts"].into_iter().find_map(|n|regular(dir,n,root_id).map(|s|(n,s)))else{continue};
            let identities=[&entry["identity"],&stamp["identity"],&html["identity"],&cs["identity"]];
            if identities.iter().enumerate().any(|(i,v)|identities[..i].contains(v)){continue}
            json!({"config":witness(config,&cs),"html":witness("index.html",&html),"contents_read":false})
        }else{Value::Null};
        if dir.stable_stamp().ok().as_ref()!=Some(&dir_stamp)||dir.regular_stamp("package.json").ok().as_ref()!=Some(&stamp)||
            Dir::chain(root).ok().and_then(|v|v.last()?.identity()).as_ref()!=Some(root_id)||
            Dir::chain(&base).ok().and_then(|v|v.last()?.identity()).as_ref()!=Some(&id)||
            !anchor.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance)){return Err("node_directory_unconfirmed")}
        return Ok(json!({"directory_identity":id,"directory_stamp":dir_stamp,"package_name":plan.package,"private":plan.private,"metadata_basis":plan.metadata_basis,
            "manifest":{"path":"package.json","identity":stamp["identity"],"size_bytes":size,"sha256":format!("{:x}",Sha256::digest(&bytes))},
            "source_target":{"relative_path":path,"basis":basis,"identity":entry["identity"],"size_bytes":entry["size"]},
            "vite_layout":vite_layout,"manifest_text_retained":false,"source_contents_read":false,"execution_verified":false}));
    }
    Err("node_target_unconfirmed")
}

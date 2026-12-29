//! Bounded ZIP container-format evidence, not integrity, payload or installer verification.
use crate::{clean_absolute,relative,pinned::{Dir,stable_stamp}};
use serde_json::{json,Value};
use std::{io::{Read,Seek,SeekFrom},path::Path};

pub fn observe(root:&Path,identity:&Value,instance:&str,rel:&str,expected_size:u64)->Option<Value>{
    observe_format(root, identity, instance, rel, expected_size, "zip",
        "zip_header_and_directory_bounds_v1", |f,n|(zip_structure(f,n),None))
}

pub fn observe_msi(root:&Path,identity:&Value,instance:&str,rel:&str,expected_size:u64)->Option<Value>{
    observe_format(root, identity, instance, rel, expected_size, "msi",
        "msi_installer_database_structure_v1", |f,n|(crate::shallow_msi_format::check(f,n),None))
}

pub fn observe_gguf(root:&Path,identity:&Value,instance:&str,rel:&str,expected_size:u64)->Option<Value>{
    observe_format(root, identity, instance, rel, expected_size, "gguf",
        "gguf_model_structure_v1", crate::shallow_gguf_format::check_with_identity)
}

pub fn observe_safetensors(root:&Path,identity:&Value,instance:&str,rel:&str,expected_size:u64)->Option<Value>{
    observe_format(root, identity, instance, rel, expected_size, "safetensors",
        "safetensors_model_header_v1", |f,n|(crate::shallow_safetensors_format::check(f,n),None))
}

fn observe_format(root:&Path,identity:&Value,instance:&str,rel:&str,expected_size:u64,
    format:&'static str, reason:&'static str, check:impl FnOnce(&mut std::fs::File,u64)->(FormatCheck,Option<Value>))->Option<Value>{
    if !clean_absolute(root)||!relative(rel)||rel=="." {return None}
    let roots=Dir::chain(root).ok()?;
    let anchor=roots.last()?;
    if anchor.identity().as_ref()!=Some(identity)||!anchor.volume_instance()?.eq_ignore_ascii_case(instance){return None}
    let path=root.join(rel);
    let dirs=Dir::chain(path.parent()?).ok()?;
    let dir=dirs.last()?;
    if dirs.len()<roots.len()||roots.iter().zip(&dirs).any(|(a,b)|a.identity()!=b.identity())||
        !dir.volume_instance()?.eq_ignore_ascii_case(instance){return None}
    let name=path.file_name()?.to_str()?;
    let first=dir.regular_stamp(name).ok()?;
    if first["size"].as_u64()!=Some(expected_size)||first["identity"]["volume_id"]!=identity["volume_id"] {return None}
    // A metadata-proven ordinary file remains a candidate when content cannot be read.
    let (outcome,gguf_identity)=match dir.regular(name){
        Ok(mut f)=>{
            if stable_stamp(&f,false).ok()?!=first{return None}
            let result=check(&mut f,expected_size);
            if stable_stamp(&f,false).ok()?!=first{return None}
            result
        },
        Err(_)=>(FormatCheck::Pending("content_unavailable"),None),
    };
    if dir.regular_stamp(name).ok()?!=first||
       Dir::chain(root).ok()?.last()?.identity().as_ref()!=Some(identity)||
       !anchor.volume_instance()?.eq_ignore_ascii_case(instance){return None}
    let (status,reason,checked)=match outcome{
        FormatCheck::Verified(n)=>("verified",reason,Some(n)),
        FormatCheck::Pending(reason)=>("pending",reason,None),
        FormatCheck::Rejected(reason)=>("rejected",reason,None),
    };
    let mut proof=json!({"file_identity":first["identity"],"size_bytes":expected_size,
        "status":status,"reason":reason,"format":if status=="verified"{format}else{"unknown"},
        "metadata_stamp":first,"bytes_checked":checked,
        "payload_verified":false,"installer_verified":false});
    if let Some(identity)=gguf_identity{proof["gguf_identity"]=identity;}
    Some(proof)
}
fn u16_at(b:&[u8],n:usize)->Option<u16>{Some(u16::from_le_bytes(b.get(n..n+2)?.try_into().ok()?))}
fn u32_at(b:&[u8],n:usize)->Option<u32>{Some(u32::from_le_bytes(b.get(n..n+4)?.try_into().ok()?))}
/// Support ordinary single-disk non-ZIP64 ZIPs, with up to 4096-byte comment.
/// Read at most 4118 tail bytes, 4 first bytes and 46 central header bytes.
pub(crate) enum FormatCheck{Verified(u64),Pending(&'static str),Rejected(&'static str)}
fn zip_structure(f:&mut (impl Read+Seek),size:u64)->FormatCheck{
    match check_structure(f,size){
        Ok(result)=>result,
        Err(_)=>FormatCheck::Pending("content_unavailable"),
    }
}
fn check_structure(f:&mut (impl Read+Seek),size:u64)->std::io::Result<FormatCheck>{
    let mut head=[0;4];
    let initial=size.min(4) as usize;
    f.seek(SeekFrom::Start(0))?;f.read_exact(&mut head[..initial])?;
    let plausible=[b"PK\x03\x04",b"PK\x05\x06",b"PK\x07\x08",b"PK\x06\x06"].iter()
        .any(|sig|sig.starts_with(&head[..initial]));
    if initial>=2&&&head[..2]==b"MZ"{return Ok(FormatCheck::Pending("zip_structure_unsupported"))}
    if initial==0||!plausible{return Ok(FormatCheck::Rejected("non_zip_signature"))}
    if size<22{return Ok(FormatCheck::Pending("zip_structure_unconfirmed"))}
    // A matching leading signature without bounded directory proof is not a
    // verified archive; keep the actual file as unclassified evidence.
    zip_bounds(f,size,&head)
}
fn zip_bounds(f:&mut (impl Read+Seek),size:u64,head:&[u8;4])->std::io::Result<FormatCheck>{
    // Read errors are distinct from a bounded structural check that found no proof.
    let n=size.min(4118);
    f.seek(SeekFrom::Start(size-n))?;
    let mut tail=vec![0;n as usize];f.read_exact(&mut tail)?;
    let (count,directory_size,directory_offset,at)=match directory_bounds(&tail,size,n){
        Ok(bounds)=>bounds,
        Err(reason)=>return Ok(FormatCheck::Pending(reason)),
    };
    if count==0{return Ok(if directory_size==0&&directory_offset==0&&size-n+at as u64==0{FormatCheck::Verified(n+4)}else{FormatCheck::Pending("zip_structure_unconfirmed")})}
    if u64::from(directory_size)<46*u64::from(count)||directory_offset<30||head!=b"PK\x03\x04"{return Ok(FormatCheck::Pending("zip_structure_unconfirmed"))}
    let mut central=[0;46];f.seek(SeekFrom::Start(directory_offset.into()))?;f.read_exact(&mut central)?;
    Ok(if validate_central(&central,directory_size,directory_offset){FormatCheck::Verified(n+50)}else{FormatCheck::Pending("zip_structure_unconfirmed")})
}
fn directory_bounds(tail:&[u8],size:u64,n:u64)->Result<(u16,u32,u32,usize),&'static str> {
    let at=(0..=tail.len()-22).rev().find(|&i|
        tail.get(i..i+4)==Some(b"PK\x05\x06")&&
        u16_at(&tail,i+20).map(|v|i+22+v as usize)==Some(tail.len())).ok_or("zip_structure_unconfirmed")?;
    let e=&tail[at..];
    let count=u16_at(e,10).unwrap();
    if u16_at(e,4)!=Some(0)||u16_at(e,6)!=Some(0)||u16_at(e,8)!=Some(count)||count==u16::MAX{return Err("zip_structure_unsupported")}
    let directory_size=u32_at(e,12).unwrap();
    let directory_offset=u32_at(e,16).unwrap();
    if directory_size==u32::MAX||directory_offset==u32::MAX{return Err("zip_structure_unsupported")}
    if u64::from(directory_offset)+u64::from(directory_size)!=size-n+at as u64{return Err("zip_structure_unconfirmed")}
    Ok((count,directory_size,directory_offset,at))
}
fn validate_central(central:&[u8;46],directory_size:u32,directory_offset:u32)->bool{
    if &central[..4]!=b"PK\x01\x02"||u16_at(central,34)!=Some(0)||u32_at(central,42).is_none_or(|n|n>=directory_offset){return false}
    let first_member_len=46+u64::from(u16_at(central,28).unwrap())+u64::from(u16_at(central,30).unwrap())+u64::from(u16_at(central,32).unwrap());
    first_member_len<=u64::from(directory_size)
}

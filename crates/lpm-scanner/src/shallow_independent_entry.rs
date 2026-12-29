//! Pinned ordinary direct executable and bounded executable PE-header witness.
//! App Paths corroboration is separate: no entry is executed or whole file read.
use crate::{clean_absolute,relative,pinned::{Dir,stable_stamp}};
use serde_json::{json,Value};
use std::{io::{Read,Seek,SeekFrom},path::Path};
fn same_volume(d:&Dir,root:&Value,instance:&str)->bool{
    d.identity().is_some_and(|i|i["volume_id"]==root["volume_id"])&&d.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance))
}
fn anchored(chain:&[Dir],root:&[Dir])->bool{chain.len()>=root.len()&&root.iter().zip(chain).all(|(a,b)|a.identity()==b.identity())}
pub const PE_BYTES_CHECKED:u64=158;
pub(crate) fn pe(file:&mut std::fs::File,size:u64)->Option<Value>{
    if size<PE_BYTES_CHECKED{return None}
    let mut dos=[0u8;64];file.read_exact(&mut dos).ok()?;
    if &dos[..2]!=b"MZ"{return None}
    let offset=u32::from_le_bytes(dos[60..64].try_into().ok()?) as u64;
    if !(64..=65536).contains(&offset)||offset.checked_add(94)?>size{return None}
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut header=[0u8;94];file.read_exact(&mut header).ok()?;
    if &header[..4]!=b"PE\0\0"{return None}
    let u16_at=|i|u16::from_le_bytes([header[i],header[i+1]]);
    let machine=u16_at(4);let sections=u16_at(6);let optional=u16_at(20) as u64;
    let characteristics=u16_at(22);let magic=u16_at(24);let subsystem=u16_at(24+68);
    if !matches!(machine,0x14c|0x8664|0xaa64)||sections==0||sections>96||
        characteristics&2==0||characteristics&(0x2000|0x1000)!=0||!matches!(subsystem,2|3)||
        !matches!((machine,magic),(0x14c,0x10b)|(0x8664|0xaa64,0x20b))||
        optional<if magic==0x10b{96}else{112}||
        offset.checked_add(24)?.checked_add(optional)?.checked_add((sections as u64)*40)?>size{return None}
    Some(json!({"machine":machine,"optional_magic":magic,"subsystem":subsystem,"characteristics":characteristics,
        "section_count":sections,"bytes_checked":PE_BYTES_CHECKED}))
}
/// The direct file path and size must originate from the same R4 observed
/// ordinary entry. The directory is the already verified installation root.
pub fn observe(root:&Path,root_id:&Value,instance:&str,base_rel:&str,base_id:&Value,name:&str,size:u64)->Option<Value>{
    if !clean_absolute(root)||base_rel=="."||!relative(base_rel)||!relative(name)||name.contains('/')||!name.to_ascii_lowercase().ends_with(".exe"){return None}
    let anchors=Dir::chain(root).ok()?;let anchor=anchors.last()?;
    if anchor.identity().as_ref()!=Some(root_id)||!same_volume(anchor,root_id,instance){return None}
    let path=root.join(base_rel);let chain=Dir::chain(&path).ok()?;let dir=chain.last()?;
    if !anchored(&chain,&anchors)||!same_volume(dir,root_id,instance){return None}
    let directory=dir.identity()?;
    if directory["volume_id"]!=base_id["volume_id"]||directory["file_id"]!=base_id["file_id"]{return None}
    let dir_stamp=dir.stable_stamp().ok()?;
    let stamp=dir.regular_stamp(name).ok()?;
    if stamp["size"].as_u64()!=Some(size)||stamp["identity"]["volume_id"]!=root_id["volume_id"]{return None}
    let mut file=dir.regular(name).ok()?;
    if stable_stamp(&file,false).ok().as_ref()!=Some(&stamp){return None}
    let header=pe(&mut file,size)?;
    if stable_stamp(&file,false).ok().as_ref()!=Some(&stamp)||dir.regular_stamp(name).ok().as_ref()!=Some(&stamp)||
        dir.stable_stamp().ok().as_ref()!=Some(&dir_stamp)||Dir::chain(root).ok()?.last()?.identity().as_ref()!=Some(root_id)||
        Dir::chain(&path).ok()?.last()?.identity().as_ref()!=Some(&directory){return None}
    Some(json!({"basename":name,"file_identity":stamp["identity"],"metadata_stamp":stamp,
        "directory_identity":directory,"size_bytes":size,"pe":header,"execution_verified":false}))
}
/// Registry evidence is only consulted for the exact already observed
/// candidate; recheck the same ordinary physical EXE after the lookup.
pub fn app_paths(root:&Path,base_rel:&str,entry:&Value)->Option<Value>{
    let name=entry["basename"].as_str()?;
    if !relative(base_rel)||base_rel=="."||!relative(name)||name.contains('/') {return None}
    let dir=root.join(base_rel);let path=dir.join(name);
    let file=pandian_m1_win_providers::ObservedFile{path:path.clone(),parent:dir.clone(),
        volume_id:entry["file_identity"]["volume_id"].as_str()?.to_owned(),file_id:entry["file_identity"]["file_id"].as_str()?.to_owned(),
        size:entry["size_bytes"].as_u64()?};
    let evidence=pandian_m1_win_providers::app_paths::exact_observed(&file,&dir);
    if !evidence.exact_target||!evidence.physical_match||evidence.scope_conflict||
        evidence.user_sources+evidence.machine_sources==0{return None}
    let chain=Dir::chain(&dir).ok()?;let target=chain.last()?;
    if target.identity().as_ref()!=Some(&entry["directory_identity"])||target.regular_stamp(name).ok().as_ref()!=Some(&entry["metadata_stamp"]){return None}
    Some(json!({"policy":"literal_app_paths_four_views_v1","exact_target":true,"physical_match":true,
        "scope_conflict":false,"user_sources":evidence.user_sources,"machine_sources":evidence.machine_sources}))
}

//! Bounded container metadata only. No extracting/writing or executing data.
use crate::{pinned::Dir,pathish};
pub enum Report { Structural(Vec<Member>), Protected }
pub struct Member { pub name:String,pub offset:u64,pub size:u32,pub stored:bool }
fn le16(b:&[u8],i:usize)->Option<u16>{Some(u16::from_le_bytes(b.get(i..i+2)?.try_into().ok()?))}
fn le32(b:&[u8],i:usize)->Option<u32>{Some(u32::from_le_bytes(b.get(i..i+4)?.try_into().ok()?))}
fn le64(b:&[u8],i:usize)->Option<u64>{Some(u64::from_le_bytes(b.get(i..i+8)?.try_into().ok()?))}
fn crc32(b:&[u8])->u32{
    let mut c=!0u32;
    for x in b{c ^= u32::from(*x);for _ in 0..8 {c=(c>>1)^(0xEDB8_8320 & (0u32.wrapping_sub(c&1)));}}
    !c
}
pub fn inspect(d:&Dir,n:&str,bytes:u64)->Option<Report>{
    let lower=n.to_ascii_lowercase();
    if lower.ends_with(".zip"){return zip(d,n,bytes).map(Report::Structural)}
    if lower.ends_with(".7z"){
        let sig=d.read_range(n,0,32).ok()?;
        if !sig.starts_with(b"7z\xBC\xAF\x27\x1C")||crc32(&sig[12..32])!=le32(&sig,8)?{return None}
        let offset=le64(&sig,12)?.checked_add(32)?;
        let size=le64(&sig,20)?;
        if size>128*1024||offset.checked_add(size)?>bytes{return None}
        let header=d.read_range(n,offset,size as usize).ok()?;
        return (crc32(&header)==le32(&sig,28)?).then(||Report::Structural(vec![]));
    }
    if lower.ends_with(".rar")&&lower.rsplit_once(".part").is_some_and(|(_,tail)| {
        tail.strip_suffix(".rar").is_some_and(|s|!s.is_empty()&&s.bytes().all(|b|b.is_ascii_digit()))
    }) {
        let h=d.read_range(n,0,7).ok()?;
        if h.starts_with(b"Rar!\x1A\x07"){return Some(Report::Protected)}
    }
    None
}
fn zip(d:&Dir,n:&str,bytes:u64)->Option<Vec<Member>>{
    let size=(bytes.min(65_557)) as usize;
    let tail=d.read_range(n,bytes-size as u64,size).ok()?;
    let end=(0..tail.len().saturating_sub(21)).rev().find(|&at|{
        tail.get(at..at+4)==Some(b"PK\x05\x06")&&
            le16(&tail,at+20).is_some_and(|note|at+22+usize::from(note)==tail.len())
    })?;
    if le16(&tail,end+4)?!=0||le16(&tail,end+6)?!=0{return None}
    let records=le16(&tail,end+10)?;
    if records>128||le16(&tail,end+8)?!=records{return None}
    let cd_size=le32(&tail,end+12)? as usize;
    let cd_at=u64::from(le32(&tail,end+16)?);
    if cd_size>128*1024||cd_at.checked_add(cd_size as u64)?!=bytes-size as u64+end as u64{return None}
    let cd=d.read_range(n,cd_at,cd_size).ok()?;
    let mut at=0;
    let mut comparable=Vec::new();
    let mut all_flat=true;
    for _ in 0..records {
        if cd.get(at..at+4)?!=b"PK\x01\x02"||le16(&cd,at+34)?!=0{return None}
        let flags=le16(&cd,at+8)?;
        let method=le16(&cd,at+10)?;
        let compressed=le32(&cd,at+20)?;
        let unpacked=le32(&cd,at+24)?;
        let filename=usize::from(le16(&cd,at+28)?);
        let extra=usize::from(le16(&cd,at+30)?);
        let comment=usize::from(le16(&cd,at+32)?);
        let header=u64::from(le32(&cd,at+42)?);
        let name_bytes=cd.get(at+46..at+46+filename)?;
        at+=46+filename+extra+comment;
        let local=d.read_range(n,header,30).ok()?;
        if !local.starts_with(b"PK\x03\x04"){return None}
        let local_name=le16(&local,26)?;
        if usize::from(local_name)!=filename||d.read_range(n,header+30,filename).ok()?!=name_bytes{return None}
        let content=header.checked_add(30+u64::from(local_name)+u64::from(le16(&local,28)?))?;
        if content.checked_add(u64::from(compressed))?>cd_at{return None}
        if let Ok(name)=std::str::from_utf8(name_bytes) {
            if pathish(name)&&filename<=255 {comparable.push(Member{name:name.to_owned(),offset:content,size:unpacked,stored:method==0&&flags&1==0&&compressed==unpacked});}
            else{all_flat=false;}
        }else{all_flat=false;}
    }
    if at!=cd.len(){return None}
    if !all_flat{comparable.clear();}
    Some(comparable)
}

/// Additional bounded full-byte archive proof. Does not extract files. A
/// validated flat ZIP manifest includes per-member bytes/hash/CRC; 7z only
/// asserts its structurally bounded headers, not all compressed payloads.
pub(crate) fn verified_zip_members(bytes:&[u8])->Option<Vec<serde_json::Value>>{
 verified_zip_payload(bytes,None).map(|v|v.0)
}
/// Full bounded container verification. Select one ordinary flat member;
/// raw bytes remain only in local memory for comparison, never extracted.
pub(crate) fn verified_zip_selected(bytes:&[u8],name:&str)->Option<(Vec<serde_json::Value>,Vec<u8>,u32)>{
 let (members,selected)=verified_zip_payload(bytes,Some(name))?;
 let (plain,crc)=selected?;Some((members,plain,crc))
}
fn verified_zip_payload(bytes:&[u8],wanted:Option<&str>)->Option<(Vec<serde_json::Value>,Option<(Vec<u8>,u32)>)>{
 use std::{io::Read,collections::BTreeSet};
 use sha2::{Digest,Sha256};
 use serde_json::json;
 let start=bytes.len().saturating_sub(65557);
 let end=(start..bytes.len().saturating_sub(21)).rev().find(|&i|bytes.get(i..i+4)==Some(b"PK\x05\x06")&&le16(bytes,i+20).is_some_and(|v|i+22+usize::from(v)==bytes.len()))?;
 if le16(bytes,end+4)?!=0||le16(bytes,end+6)?!=0{return None}
 let count=le16(bytes,end+10)? as usize;
 if count>128||le16(bytes,end+8)? as usize!=count{return None}
 let cd_at=le32(bytes,end+16)? as usize;let cd_size=le32(bytes,end+12)? as usize;
 if cd_size>128*1024||cd_at.checked_add(cd_size)?!=end{return None}
 let cd=bytes.get(cd_at..end)?;let mut i=0usize;let mut names=BTreeSet::new();let mut ranges=Vec::new();let mut members=Vec::new();let mut total=0usize;let mut selected=None;
 for _ in 0..count{
  if cd.get(i..i+4)?!=b"PK\x01\x02"||le16(cd,i+34)?!=0{return None}
  let flags=le16(cd,i+8)?;let method=le16(cd,i+10)?;let crc=le32(cd,i+16)?;let packed=le32(cd,i+20)? as usize;let size=le32(cd,i+24)? as usize;
  let name_len=le16(cd,i+28)? as usize;let extra=le16(cd,i+30)? as usize;let comment=le16(cd,i+32)? as usize;let external=le32(cd,i+38)?;let local=le32(cd,i+42)? as usize;
  let name=std::str::from_utf8(cd.get(i+46..i+46+name_len)?).ok()?;
  if !pathish(name)||name_len>255||name.contains(['%','\\'])||!names.insert(name.to_ascii_lowercase())||external&0x10!=0||((le16(cd,i+4)?>>8)==3&&matches!((external>>16)&0xf000,0xa000|0x4000)){return None}
  i=i.checked_add(46+name_len+extra+comment)?;
  if flags&!0x800!=0||!matches!(method,0|8)||size>65536{return None}
  total=total.checked_add(size)?;if total>2*1024*1024{return None}
  let local_head=bytes.get(local..local.checked_add(30)?)?;
  if &local_head[..4]!=b"PK\x03\x04"||le16(local_head,6)?!=flags||le16(local_head,8)?!=method||le32(local_head,14)?!=crc||le32(local_head,18)? as usize!=packed||le32(local_head,22)? as usize!=size||le16(local_head,26)? as usize!=name_len{return None}
  let first=local.checked_add(30)?;let finish=first.checked_add(name_len)?;
  if bytes.get(first..finish)?!=name.as_bytes(){return None}
  let content=finish.checked_add(le16(local_head,28)? as usize)?;let last=content.checked_add(packed)?;
  if last>cd_at||ranges.iter().any(|(a,b)|local<*b&&*a<last){return None}ranges.push((local,last));
  let src=bytes.get(content..last)?;
  let plain=if method==0{if packed!=size{return None}src.to_vec()}else{
    let mut decoder=flate2::read::DeflateDecoder::new(src);
    let mut plain=Vec::with_capacity(size);
    (&mut decoder).take(size as u64+1).read_to_end(&mut plain).ok()?;
    if decoder.total_in()!=packed as u64{return None}plain
  };
  if plain.len()!=size||crc32(&plain)!=crc{return None}
  members.push(json!({"name":name,"size":size,"sha256":format!("{:x}",Sha256::digest(&plain))}));
  if wanted==Some(name){selected=Some((plain,crc));}
 }
 if i!=cd.len(){return None}members.sort_by_key(|r|r["name"].as_str().unwrap_or("").to_owned());Some((members,selected))
}
pub(crate) fn structurally_complete_7z(bytes:&[u8])->bool{
 let Some(sig)=bytes.get(..32)else{return false};
 if !sig.starts_with(b"7z\xBC\xAF\x27\x1C")||Some(crc32(&sig[12..32]))!=le32(sig,8){return false}
 let (Some(offset),Some(size))=(le64(sig,12).and_then(|v|v.checked_add(32)).and_then(|v|usize::try_from(v).ok()),le64(sig,20).and_then(|v|usize::try_from(v).ok()))else{return false};
 if size>128*1024||offset.checked_add(size)!=Some(bytes.len()){return false}
 bytes.get(offset..).is_some_and(|header|Some(crc32(header))==le32(sig,28))
}

//! Bounded one-file user-output copy. No overwrite, removal, metadata
//! inheritance, extraction, executable launch, or cleanup authorization.
use crate::pinned::{Dir,stable_stamp};
use serde_json::{Value,json};
use sha2::{Sha256,Digest};
use std::{io::{self,Read,Write,Seek,SeekFrom},path::Path,fs::File,time::{Instant,Duration}};
pub const MAX_BYTES:usize=8*1024*1024;
const CHUNK:usize=64*1024;
const HEADROOM:u64=65536;
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"backup identity, scope or observation changed")}
fn canceled()->io::Error{io::Error::new(io::ErrorKind::Interrupted,"backup canceled or observation budget exhausted")}
pub fn leaf(s:&str)->bool{
 !s.is_empty()&&s.len()<=255&&s!="."&&s!=".."&&!s.ends_with(['.',' '])&&!s.chars().any(|c|c.is_control()||matches!(c,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'))
 && {let k=s.split('.').next().unwrap_or("").trim_end().to_uppercase();!matches!(k.as_str(),"CON"|"CONIN$"|"CONOUT$"|"CLOCK$"|"PRN"|"AUX"|"NUL"|"COM¹"|"COM²"|"COM³"|"LPT¹"|"LPT²"|"LPT³"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9")}
}
fn dirs(p:&Path,expected:Option<&Value>)->io::Result<(Vec<Dir>,Value)>{
 let a=Dir::chain(p)?;let d=a.last().ok_or_else(invalid)?;
 if a.len()<2||!d.simulation_local(){return Err(invalid())}
 let ids=a.iter().map(Dir::identity).collect::<Option<Vec<_>>>().ok_or_else(invalid)?;
 let instance=d.volume_instance().ok_or_else(invalid)?;
 let v=json!({"chain":ids,"volume_instance":instance});if expected.is_some_and(|e|*e!=v){return Err(invalid())}Ok((a,v))
}
fn links(f:&File)->io::Result<u64>{
 #[cfg(target_os="linux")] {use std::os::unix::fs::MetadataExt;Ok(f.metadata()?.nlink())}
 #[cfg(windows)] {use std::os::windows::io::AsRawHandle;use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};let mut x=BY_HANDLE_FILE_INFORMATION::default();if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut x)}==0{return Err(io::Error::last_os_error())}Ok(u64::from(x.nNumberOfLinks))}
 #[cfg(not(any(target_os="linux",windows)))] {let _=f;Err(invalid())}
}
// Only the unnamed data stream. No alternate-stream payload or attribute
// values are inspected. A single default-stream file still does not imply
// ACL/timestamp preservation. Any unavailable metadata is fail closed.
#[cfg(any(windows,test))]
fn unnamed_stream(buf:&[u8],offset:usize,size:u64)->bool{
 let Some(h)=buf.get(..24)else{return false};
 let next=u32::from_ne_bytes(h[0..4].try_into().unwrap());let names=u32::from_ne_bytes(h[4..8].try_into().unwrap()) as usize;let stream_size=i64::from_ne_bytes(h[8..16].try_into().unwrap());
 if next!=0||names!=14||stream_size<0||stream_size as u64!=size{return false}
 let Some(n)=buf.get(offset..offset.saturating_add(names))else{return false};n.chunks_exact(2).map(|v|u16::from_ne_bytes(v.try_into().unwrap())).eq("::$DATA".encode_utf16())
}
fn ordinary_stream(f:&File,size:u64)->io::Result<()>{
 #[cfg(windows)] {
  use std::os::windows::{io::AsRawHandle,fs::MetadataExt};
  use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandleEx,FileStreamInfo,FILE_STREAM_INFO,FILE_ATTRIBUTE_ENCRYPTED,FILE_ATTRIBUTE_OFFLINE,FILE_ATTRIBUTE_RECALL_ON_OPEN,FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS};
  let blocked=FILE_ATTRIBUTE_ENCRYPTED|FILE_ATTRIBUTE_OFFLINE|FILE_ATTRIBUTE_RECALL_ON_OPEN|FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
  if f.metadata()?.file_attributes()&blocked!=0{return Err(invalid())}
  let mut aligned=[0u64;8192];let ptr=aligned.as_mut_ptr();let len=std::mem::size_of_val(&aligned);
  if unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),FileStreamInfo,ptr.cast(),len as u32)}==0{return Err(io::Error::last_os_error())}
  let b=unsafe{std::slice::from_raw_parts(ptr.cast::<u8>(),len)};
  if !unnamed_stream(b,std::mem::offset_of!(FILE_STREAM_INFO,StreamName),size){return Err(invalid())}Ok(())
 }
 #[cfg(target_os="linux")] {use std::os::fd::AsRawFd;let _=size;let len=unsafe{libc::flistxattr(f.as_raw_fd(),std::ptr::null_mut(),0)};if len==0{Ok(())}else{Err(invalid())}}
 #[cfg(not(any(target_os="linux",windows)))] {let _=(f,size);Err(invalid())}
}
#[cfg(test)]mod stream_shape_tests{use super::*;#[test]fn one_default_stream_only(){
 let mut b=[0u8;64];b[4..8].copy_from_slice(&14u32.to_ne_bytes());b[8..16].copy_from_slice(&20i64.to_ne_bytes());for(i,v)in "::$DATA".encode_utf16().enumerate(){b[24+i*2..26+i*2].copy_from_slice(&v.to_ne_bytes())}
 assert!(unnamed_stream(&b,24,20));assert!(!unnamed_stream(&b,24,21));b[0..4].copy_from_slice(&40u32.to_ne_bytes());assert!(!unnamed_stream(&b,24,20));b[0..4].copy_from_slice(&0u32.to_ne_bytes());b[24]=65;assert!(!unnamed_stream(&b,24,20));
}}
fn read_bound(f:&mut File,size:usize,start:Instant,stop:&mut impl FnMut(usize)->bool,done:usize)->io::Result<Vec<u8>>{
 if size>MAX_BYTES{return Err(invalid())}f.seek(SeekFrom::Start(0))?;let mut v=Vec::with_capacity(size);let mut buffer=[0u8;CHUNK];
 while v.len()<size{if stop(done)||start.elapsed()>Duration::from_secs(10){return Err(canceled())}let wanted=(size-v.len()).min(CHUNK);let n=f.read(&mut buffer[..wanted])?;if n==0{return Err(invalid())}v.extend_from_slice(&buffer[..n]);}
 if f.read(&mut buffer[..1])?!=0{return Err(invalid())}Ok(v)
}
fn proof(bytes:&[u8])->Value {json!({"size_bytes":bytes.len(),"blake3":blake3::hash(bytes).to_hex().to_string(),"sha256":format!("{:x}",Sha256::digest(bytes))})}
fn source(d:&Dir,name:&str,expected:&Value,start:Instant,stop:&mut impl FnMut(usize)->bool,done:usize)->io::Result<(File,Vec<u8>,Value)>{
 if !leaf(name){return Err(invalid())}
 let e=&expected["stamp"];let physical=&expected["physical"];let mut f=d.backup_read(name)?;
 let stamp=stable_stamp(&f,false)?;let count=links(&f)?;
 if &stamp!=e||stamp["identity"]!=physical["identity"]||stamp["size"]!=physical["size_bytes"]||physical["link_count"].as_u64()!=Some(count)||count==0{return Err(invalid())}
 let n=stamp["size"].as_u64().filter(|n|*n<=MAX_BYTES as u64).ok_or_else(invalid)? as usize;
 ordinary_stream(&f,n as u64)?;let v=read_bound(&mut f,n,start,stop,done)?;ordinary_stream(&f,n as u64)?;
 if stable_stamp(&f,false)?!=stamp||links(&f)?!=count||d.regular_stamp(name)?!=stamp||d.resource_stamp(name)?["link_count"].as_u64()!=Some(count){return Err(invalid())}
 Ok((f,v,json!({"stamp":stamp,"links":count})))
}
pub fn observe_source(root:&Path,name:&str,expected:&Value,root_identity:&Value,mut stop:impl FnMut(usize)->bool)->io::Result<Value>{
 if stop(0){return Err(canceled())}
 let (a,chain)=dirs(root,None)?;let d=a.last().ok_or_else(invalid)?;if d.identity().as_ref()!=Some(root_identity){return Err(invalid())}
 let (_,bytes,src)=source(d,name,expected,Instant::now(),&mut stop,0)?;
 dirs(root,Some(&chain))?;Ok(json!({"source_chain":chain,"file":src,"proof":proof(&bytes)}))
}
/// Observe a selected historical backup only after its recorded complete
/// directory chain and physical file witness still match.
pub fn observe_trial_source(parent:&Path,name:&str,expected:&Value,chain:&Value,expected_proof:&Value,mut stop:impl FnMut(usize)->bool)->io::Result<Value>{
 if stop(0){return Err(canceled())}
 let (a,observed)=dirs(parent,Some(chain))?;let d=a.last().ok_or_else(invalid)?;
 let (_,bytes,src)=source(d,name,expected,Instant::now(),&mut stop,0)?;
 if proof(&bytes)!=*expected_proof{return Err(invalid())}
 dirs(parent,Some(chain))?;
 Ok(json!({"source_chain":observed,"file":src,"proof":proof(&bytes)}))
}
pub fn observe_target(parent:&Path,name:&str,size:u64)->io::Result<Value>{
 if !leaf(name)||size>MAX_BYTES as u64{return Err(invalid())}let (a,chain)=dirs(parent,None)?;let d=a.last().ok_or_else(invalid)?;
 d.backup_absent(name)?;let free=d.backup_free()?;
 if free<size.saturating_add(HEADROOM){return Err(io::Error::new(io::ErrorKind::StorageFull,"backup capacity precheck failed"))}
 Ok(json!({"parent_chain":chain,"parent_identity":d.identity().ok_or_else(invalid)?,"available_bytes":free,"required_minimum":size+HEADROOM,"leaf":name}))
}
/// A trial uses an explicitly selected existing empty independent directory.
fn isolated_children(d:&Dir,only:Option<&str>)->io::Result<()>{
 let mut entries=std::fs::read_dir(d.access())?;
 match only{None=>{if entries.next().transpose()?.is_some(){return Err(invalid())}},Some(name)=>{
  let first=entries.next().transpose()?.ok_or_else(invalid)?;
  if first.file_name()!=std::ffi::OsStr::new(name)||entries.next().transpose()?.is_some(){return Err(invalid())}
 }}Ok(())
}
pub fn observe_trial_target(parent:&Path,name:&str,size:u64)->io::Result<Value>{
 let mut t=observe_target(parent,name,size)?;let (a,_)=dirs(parent,Some(&t["parent_chain"]))?;
 isolated_children(a.last().ok_or_else(invalid)?,None)?;t["require_empty"]=json!(true);Ok(t)
}
/// The result itself is an observation, never an execution ticket. In-progress
/// failure retains a new possibly incomplete target; original is never touched.
pub fn copy(root:&Path,source_name:&str,expected_file:&Value,expected_source:&Value,parent:&Path,target_name:&str,expected_target:&Value,mut stop:impl FnMut(usize)->bool)->Value{
 let start=Instant::now();let mut phase="prepare";let mut created=false;let mut written=0usize;let mut tid=Value::Null;
 let r=(||->io::Result<Value>{
  if !leaf(source_name)||!leaf(target_name){return Err(invalid())}
  let (srcs,_)=dirs(root,Some(&expected_source["source_chain"]))?;let sd=srcs.last().ok_or_else(invalid)?;
  let (dsts,dc)=dirs(parent,Some(&expected_target["parent_chain"]))?;let dd=dsts.last().ok_or_else(invalid)?;
  if dd.identity().as_ref()!=Some(&expected_target["parent_identity"]){return Err(invalid())}
  let si=sd.identity().ok_or_else(invalid)?;let di=dd.identity().ok_or_else(invalid)?;
  if expected_target["parent_chain"]["chain"].as_array().is_none_or(|c|c.contains(&si))||expected_source["source_chain"]["chain"].as_array().is_none_or(|c|c.contains(&di)){return Err(invalid())}
  phase="read_source";let (mut sf,bytes,witness)=source(sd,source_name,expected_file,start,&mut stop,0)?;
  if witness!=expected_source["file"]||proof(&bytes)!=expected_source["proof"]{return Err(invalid())}
  phase="before_create";if stop(0){return Err(canceled())}
  dirs(root,Some(&expected_source["source_chain"]))?;dirs(parent,Some(&dc))?;
  if expected_target["require_empty"]==true{isolated_children(dd,None)?;}
  dd.backup_absent(target_name)?;if dd.backup_free()?<(bytes.len() as u64).saturating_add(HEADROOM){return Err(io::Error::new(io::ErrorKind::StorageFull,"capacity precheck failed"))}
  phase="exclusive_create";let mut out=dd.backup_create(target_name)?;created=true;let before=stable_stamp(&out,false)?;tid=before["identity"].clone();
  if tid==witness["stamp"]["identity"]||tid["volume_id"]!=di["volume_id"]||before["size"]!=0||links(&out)?!=1{return Err(invalid())}
  phase="write";for chunk in bytes.chunks(CHUNK){if stop(written)||start.elapsed()>Duration::from_secs(10){return Err(canceled())}
   // Count actual successful writes, including a partial final syscall.
   let mut pos=0;while pos<chunk.len(){let n=out.write(&chunk[pos..])?;if n==0{return Err(io::Error::new(io::ErrorKind::WriteZero,"zero write"))}pos+=n;written+=n;}
  }
  phase="flush";if stop(written){return Err(canceled())}out.sync_all()?;let parent_synced=dd.backup_sync_parent()?;
  phase="readback";ordinary_stream(&out,bytes.len() as u64)?;let stamp=stable_stamp(&out,false)?;if stamp["identity"]!=tid||stamp["size"].as_u64()!=Some(bytes.len() as u64)||links(&out)?!=1{return Err(invalid())}
  // Independent path-open while our writer is retained; its ordinary identity
  // and exact bytes must match the handle used for writing.
  let mut check=dd.regular(target_name)?;if stable_stamp(&check,false)?!=stamp||links(&check)?!=1{return Err(invalid())}
  let target=read_bound(&mut check,bytes.len(),start,&mut stop,written)?;if target!=bytes||stable_stamp(&check,false)?!=stamp||stable_stamp(&out,false)?!=stamp||links(&out)?!=1{return Err(invalid())}
  phase="source_recheck";ordinary_stream(&sf,bytes.len() as u64)?;let again=read_bound(&mut sf,bytes.len(),start,&mut stop,written)?;ordinary_stream(&sf,bytes.len() as u64)?;ordinary_stream(&check,bytes.len() as u64)?;
  if again!=bytes||stable_stamp(&sf,false)?!=witness["stamp"]||links(&sf)?!=witness["links"].as_u64().ok_or_else(invalid)?||sd.regular_stamp(source_name)?!=witness["stamp"]||dd.regular_stamp(target_name)?!=stamp{return Err(invalid())}
  if expected_target["require_empty"]==true{isolated_children(dd,Some(target_name))?;}
  dirs(root,Some(&expected_source["source_chain"]))?;dirs(parent,Some(&dc))?;if stop(written){return Err(canceled())}
  Ok(json!({"source":proof(&again),"target":proof(&target),"target_stamp":stamp,"same_volume":si["volume_id"]==di["volume_id"],"target_distinct_physical":true,"target_single_link":true,"direct_byte_equality":true,"unnamed_data_stream_only":true,"metadata_and_acl_copied":false,"file_sync_all":true,"directory_sync_attested":parent_synced}))
 })();
 match r{Ok(v)=>json!({"state":"verified","phase":"complete","target_created":created,"bytes_written":written,"proof":v}),Err(e)=>json!({"state":"unverified","phase":phase,"target_created":created,"target_identity":tid,"bytes_written":written,"os_error":e.raw_os_error(),"kind":format!("{:?}",e.kind()),"target_may_be_partial":created,"proof":null})}
}

/// Explicitly re-read only a previously created selected backup. A stored
/// receipt is not a restore ticket. Do not follow a new object or read a
/// replacement path, even if its current bytes could match.
pub fn reverify(parent:&Path,name:&str,expected_chain:&Value,expected_stamp:&Value,expected_proof:&Value)->Value{
 let start=Instant::now();let mut observed=false;
 let r=(||->io::Result<Value>{
  if !leaf(name){return Err(invalid())}
  let n=expected_proof["size_bytes"].as_u64().filter(|n|*n<=MAX_BYTES as u64).ok_or_else(invalid)?;
  let (a,_)=dirs(parent,Some(expected_chain))?;let d=a.last().ok_or_else(invalid)?;
  let mut f=d.backup_read(name)?;
  let stamp=stable_stamp(&f,false)?;if &stamp!=expected_stamp||stamp["size"].as_u64()!=Some(n)||links(&f)?!=1{return Err(invalid())}
  ordinary_stream(&f,n)?;observed=true;
  let bytes=read_bound(&mut f,n as usize,start,&mut |_|false,0)?;
  ordinary_stream(&f,n)?;
  if stable_stamp(&f,false)?!=stamp||links(&f)?!=1||d.regular_stamp(name)?!=stamp{return Err(invalid())}
  dirs(parent,Some(expected_chain))?;
  let actual=proof(&bytes);
  Ok(json!({"state":if &actual==expected_proof{"matches"}else{"invalid"},"reason":if &actual==expected_proof{"exact_current_bytes"}else{"content_digest_mismatch"},"observed":actual,"content_read":true,"bytes_checked":n,"physical_identity_verified":true}))
 })();
 match r{Ok(v)=>v,Err(e)=>{
   let kind=e.kind();
   #[cfg(target_os="linux")]let invalid_link=e.raw_os_error()==Some(libc::ELOOP);
   #[cfg(not(target_os="linux"))]let invalid_link=false;
   let invalid=kind==io::ErrorKind::InvalidData||invalid_link;
   json!({"state":if invalid{"invalid"}else{"unknown"},"reason":if kind==io::ErrorKind::NotFound{"not_found_or_offline"}else if invalid{"identity_metadata_or_scope_changed"}else{"unavailable_or_unverified"},"content_read":observed,"bytes_checked":null,"observed":null,"physical_identity_verified":false})
 }}
}

#[cfg(test)]
mod actual_copy_tests {
 use super::*;
 #[test]
 fn trial_empty_target_and_mid_copy_bystander_retained(){
  let base=tempfile::Builder::new().prefix("pandian-v110-owned-trial-").tempdir().unwrap().keep();
  let src=base.join("backup");let dst=base.join("trial");std::fs::create_dir(&src).unwrap();std::fs::create_dir(&dst).unwrap();
  let bytes=vec![0x41u8;CHUNK*2];let source_path=src.join("backup.data");std::fs::write(&source_path,&bytes).unwrap();
  let dirs=Dir::chain(&src).unwrap();let root=dirs.last().unwrap();let id=root.identity().unwrap();let (stamp,physical)=root.space_stamp("backup.data").unwrap();
  let file=json!({"stamp":stamp,"physical":physical});let from=observe_source(&src,"backup.data",&file,&id,|_|false).unwrap();
  let to=observe_trial_target(&dst,"trial.data",bytes.len() as u64).unwrap();let mut inserted=false;
  let result=copy(&src,"backup.data",&file,&from,&dst,"trial.data",&to,|done|{
   if done>=CHUNK&&!inserted{std::fs::write(dst.join("independent.data"),b"keep synthetic").unwrap();inserted=true;}false
  });
  assert!(inserted);assert_eq!(result["state"],"unverified");assert!(result["proof"].is_null());
  assert_eq!(std::fs::read(&source_path).unwrap(),bytes);assert_eq!(std::fs::read(dst.join("trial.data")).unwrap(),bytes);assert_eq!(std::fs::read(dst.join("independent.data")).unwrap(),b"keep synthetic");
  assert!(observe_trial_target(&dst,"another.data",bytes.len() as u64).is_err());
  eprintln!("V110 actual bystander appears during trial write: full trial bytes retained but not verified, original and bystander unchanged");
 }
 #[test]
 fn real_partial_cancel_retains_new_file_and_original() {
  let base=tempfile::Builder::new().prefix("pandian-v108-owned-copy-").tempdir().unwrap().keep();
  let src=base.join("source");let dst=base.join("destination");std::fs::create_dir(&src).unwrap();std::fs::create_dir(&dst).unwrap();
  let data=vec![0x5au8;CHUNK*2];let original=src.join("owned.data");std::fs::write(&original,&data).unwrap();
  let ds=Dir::chain(&src).unwrap();let d=ds.last().unwrap();let root_id=d.identity().unwrap();
  let (stamp,physical)=d.space_stamp("owned.data").unwrap();let file=json!({"stamp":stamp,"physical":physical});
  let from=observe_source(&src,"owned.data",&file,&root_id,|_|false).unwrap();let to=observe_target(&dst,"partial.data",data.len() as u64).unwrap();
  let r=copy(&src,"owned.data",&file,&from,&dst,"partial.data",&to,|written|written>=CHUNK);
  assert_eq!(r["state"],"unverified");assert_eq!(r["target_created"],true);assert_eq!(r["bytes_written"],CHUNK as u64);assert!(r["proof"].is_null());
  assert_eq!(std::fs::read(dst.join("partial.data")).unwrap(),data[..CHUNK]);assert_eq!(std::fs::read(&original).unwrap(),data);
  let correct=observe_target(&dst,"complete.data",data.len() as u64).unwrap();let r=copy(&src,"owned.data",&file,&from,&dst,"complete.data",&correct,|_|false);
  assert_eq!(r["state"],"verified");assert_eq!(std::fs::read(dst.join("complete.data")).unwrap(),data);assert_eq!(std::fs::read(&original).unwrap(),data);assert!(observe_target(&dst,"complete.data",data.len() as u64).is_err());
  let check=reverify(&dst,"complete.data",&correct["parent_chain"],&r["proof"]["target_stamp"],&r["proof"]["target"]);
  assert_eq!(check["state"],"matches");
  let mut wrong=r["proof"]["target"].clone();wrong["blake3"]=json!("0".repeat(64));
  let mismatch=reverify(&dst,"complete.data",&correct["parent_chain"],&r["proof"]["target_stamp"],&wrong);
  assert_eq!(mismatch["state"],"invalid");assert_eq!(mismatch["reason"],"content_digest_mismatch");assert_eq!(mismatch["content_read"],true);assert_eq!(mismatch["bytes_checked"],data.len());assert_eq!(std::fs::read(&original).unwrap(),data);
  eprintln!("V109 actual same-handle reverify exact bytes, intentionally wrong digest fails, no writes");
  eprintln!("retained own synthetic partial={} complete={} origin={} B; no deletion",CHUNK,data.len(),data.len());
 }
}

//! V117: only same-scope ordinary observed EXE version resources, no OS source
//! queries, no loading/execution. Fields are local claims, not authentication.
use super::*;
use std::io::{Read,Seek};
use std::time::{Duration,Instant};
use pandian_m1_win_providers::pe;
const CAP:usize=128;
const TOTAL_BYTES:usize=8*1024*1024;
const EACH_BYTES:usize=256*1024;
struct Budget<'a>{file:&'a mut fs::File,left:&'a mut usize,used:usize,deadline:Instant}
impl Read for Budget<'_>{fn read(&mut self,buf:&mut[u8])->io::Result<usize>{
 if Instant::now()>=self.deadline{return Err(io::Error::other("PE time budget"))}
 let n=buf.len().min(*self.left).min(EACH_BYTES.saturating_sub(self.used));
 if n==0&&!buf.is_empty(){return Err(io::Error::other("PE byte budget"))}
 let got=self.file.read(&mut buf[..n])?;*self.left-=got;self.used+=got;Ok(got)
}}
impl Seek for Budget<'_>{fn seek(&mut self,p:io::SeekFrom)->io::Result<u64>{self.file.seek(p)}}
fn label(s:Option<String>)->Option<String>{s.filter(|v|!v.is_empty()&&v.len()<=256&&v.trim()==v&&!v.chars().any(char::is_control))}
fn ver(s:Option<String>)->Option<String>{label(s).filter(|s|(1..=4).contains(&s.split('.').count())&&s.split('.').all(|p|!p.is_empty()&&p.bytes().all(|b|b.is_ascii_digit())&&p.parse::<u16>().is_ok()))}
// V123 draft: preserve the V117 claim receipt exactly; diagnostics are a
// separate, bounded local receipt and are never evidence for recognition.
pub fn collect(root:&Path,snapshot:&Value,volume:&str,paths:&BTreeSet<&str>)->Value{
 collect_impl(root,snapshot,volume,paths,false).0
}
pub fn collect_with_diagnostics(root:&Path,snapshot:&Value,volume:&str,paths:&BTreeSet<&str>)->(Value,Value){
 collect_impl(root,snapshot,volume,paths,true)
}
fn collect_impl(root:&Path,snapshot:&Value,volume:&str,paths:&BTreeSet<&str>,record:bool)->(Value,Value){
 let blank=|reason:&str|(
 json!({"state":"unavailable","attempted":0,"eligible":0,"bytes_read":0,"items":[]}),
 json!({"schema":"v123_pe_diagnostics","state":"unavailable","unavailable_reason":reason,"attempted":0,"eligible":0,"rows":[]}));
 let mut rows=Vec::<Value>::new();
 // Only fixed result codes and field masks; never raw rejected strings/errors.
 let note=|rows:&mut Vec<Value>,path:&str,code:&str,missing:u8,invalid:u8|{
  if record && rows.len()<CAP{rows.push(json!({"path":path,"code":code,"missing_mask":missing,"invalid_mask":invalid}));}
 };
 if snapshot["run"]["status"]!="completed"{return blank("scan_not_completed")}
 let Some(obs)=snapshot["observations"].as_array()else{return blank("observation_list_unavailable")};
 let index:BTreeMap<_,_>=obs.iter().filter_map(|o|Some((o["path"].as_str()?,o))).collect();
 let Some(anchor)=index.get(".")else{return blank("root_observation_missing")};if anchor["identity"]["volume_id"]!=volume{return blank("root_volume_mismatch")}
 let Ok(root_chain)=Dir::chain(root)else{return blank("root_chain_unavailable")};let Some(root_dir)=root_chain.last()else{return blank("root_chain_unavailable")};
 if !root_dir.simulation_local()||root_dir.identity().as_ref()!=Some(&anchor["identity"]){return blank("root_identity_mismatch")}
 let mut eligible:Vec<_>=paths.iter().copied().filter(|p|p.len()<=2048&&p.to_ascii_lowercase().ends_with(".exe")).collect();
 eligible.sort_by_key(|p|(p.matches('/').count(),*p));
 let deadline=Instant::now()+Duration::from_millis(500);
 let(mut left,mut attempted,mut items)=(TOTAL_BYTES,0,vec![]);
 for path in eligible.iter().take(CAP){
  if left==0||Instant::now()>=deadline{break}
  attempted+=1;
  let Some(o)=index.get(path)else{note(&mut rows,path,"observation_missing",0,0);continue};
  if o["kind"]!="file"||o["identity"]["volume_id"]!=volume{note(&mut rows,path,"observation_not_local_file",0,0);continue}
  let Some(size)=o["size_bytes"].as_u64().filter(|n|*n>=64&&*n<=16*1024*1024*1024)else{note(&mut rows,path,"size_outside_bound",0,0);continue};
  let parts:Vec<_>=path.split('/').collect();if parts.iter().any(|p|p.is_empty()||*p=="."||*p==".."||p.contains(['\\',':','\0'])){note(&mut rows,path,"unsafe_relative_path",0,0);continue}
  let mut chain=vec![];let mut prefix=String::new();let mut ok=true;
  for part in &parts[..parts.len()-1]{
   if Instant::now()>=deadline{ok=false;break}
   if !prefix.is_empty(){prefix.push('/')}prefix.push_str(part);
   let Some(expected)=index.get(prefix.as_str()).filter(|o|o["kind"]=="directory"&&o["identity"]["volume_id"]==volume)else{ok=false;break};
   let Ok(d)=chain.last().unwrap_or(root_dir).child(part)else{ok=false;break};
   if d.identity().as_ref()!=Some(&expected["identity"]){ok=false;break}
   #[cfg(target_os="linux")] if d.mount_id()!=root_dir.mount_id(){ok=false;break}
   chain.push(d)
  }
  if !ok||Instant::now()>=deadline{note(&mut rows,path,"ancestor_or_time_unavailable",0,0);continue}
  let dir=chain.last().unwrap_or(root_dir);let name=parts.last().unwrap();
  let Ok(mut f)=dir.backup_read(name)else{note(&mut rows,path,"pinned_read_unavailable",0,0);continue};
  let Ok(before)=pinned::stable_stamp(&f,false)else{note(&mut rows,path,"pre_read_stamp_unavailable",0,0);continue};
  if before["identity"]!=o["identity"]||before["size"]!=size{note(&mut rows,path,"pre_read_identity_or_size_changed",0,0);continue}
  let result=pe::read(&mut Budget{file:&mut f,left:&mut left,used:0,deadline},size);
  if pinned::stable_stamp(&f,false).ok().as_ref()!=Some(&before)||dir.regular_stamp(name).ok().as_ref()!=Some(&before){note(&mut rows,path,"post_read_stamp_changed",0,0);continue}
  let v=match result{Ok(v)=>v,Err(e)=>{note(&mut rows,path,e.code(),0,0);continue}};
  // bit 0=product, bit 1=publisher/company, bit 2=version. No fallback.
  let missing=(v.product_name.is_none() as u8)|((v.company_name.is_none() as u8)<<1)|((v.product_version.is_none() as u8)<<2);
  let fields=(label(v.product_name),label(v.company_name),ver(v.product_version));
  let invalid=((fields.0.is_none() as u8)|((fields.1.is_none() as u8)<<1)|((fields.2.is_none() as u8)<<2))&!missing;
  let(Some(product),Some(publisher),Some(version))=fields else{note(&mut rows,path,"claim_fields_unusable",missing,invalid);continue};
  note(&mut rows,path,"claim_usable",0,0);
  items.push(json!({"path":path,"identity":o["identity"],"product":product,"publisher":publisher,"version":version}));
 }
 let state=if attempted<eligible.len(){"limited"}else{"attempted"};
 (json!({"state":state,"attempted":attempted,"eligible":eligible.len(),"bytes_read":TOTAL_BYTES-left,"items":items}),
  json!({"schema":"v123_pe_diagnostics","state":state,"attempted":attempted,"eligible":eligible.len(),"rows":rows}))
}

/// A bounded read of an observed direct DLL header only. No code/data load,
/// signature authentication or proof of a relationship to any program.
pub fn direct_dll_header(root:&Path,relative:&str,root_id:&Value,expected:&Value,size:u64)->Option<String>{
 direct_image_header(root,relative,root_id,expected,size,true)
}
/// Structural evidence only: not a declaration, signature, launch test or role proof.
pub fn direct_exe_header(root:&Path,relative:&str,root_id:&Value,expected:&Value,size:u64)->Option<String>{
 direct_image_header(root,relative,root_id,expected,size,false)
}
fn direct_image_header(root:&Path,relative:&str,root_id:&Value,expected:&Value,size:u64,dll:bool)->Option<String>{
 use sha2::{Sha256,Digest};
 let u16at=|b:&[u8],i:usize|Some(u16::from_le_bytes(b.get(i..i+2)?.try_into().ok()?));
 let u32at=|b:&[u8],i:usize|Some(u32::from_le_bytes(b.get(i..i+4)?.try_into().ok()?));
 if relative.is_empty()||relative=="."||relative==".."||relative.contains(['/', '\\',':','\0'])||!relative.to_ascii_lowercase().ends_with(if dll{".dll"}else{".exe"})||size<90{return None}
 let chain=Dir::chain(root).ok()?;let dir=chain.last()?;
 if !dir.simulation_local()||dir.identity().as_ref()!=Some(root_id){return None}
 let mut f=dir.backup_read(relative).ok()?;let before=pinned::stable_stamp(&f,false).ok()?;
 if before["identity"]!=*expected||before["size"]!=size||dir.resource_stamp(relative).ok().is_none_or(|s|s["identity"]!=*expected||s["link_count"]!=1){return None}
 let(mut dos,mut hdr)=([0u8;64],[0u8;24]);
 f.read_exact(&mut dos).ok()?;if &dos[..2]!=b"MZ"{return None}
 let off=u32at(&dos,60)? as u64;if !(64..=65536).contains(&off)||off+24>size{return None}
 f.seek(std::io::SeekFrom::Start(off)).ok()?;f.read_exact(&mut hdr).ok()?;
 if &hdr[..4]!=b"PE\0\0"||u16at(&hdr,22)?&0x2002!=if dll{0x2002}else{0x0002}{return None}
 let machine=u16at(&hdr,4)?;let sections=u16at(&hdr,6)? as usize;let opts=u16at(&hdr,20)? as usize;
 if !(1..=32).contains(&sections)||!(96..=512).contains(&opts){return None}
 let table_end=off+24+opts as u64+sections as u64*40;if table_end>size{return None}
 let mut opt=vec![0;opts];f.read_exact(&mut opt).ok()?;
 let (dir_at,count_at)=match (machine,u16at(&opt,0)?){(0x14c,0x10b)=>(96,92),(0x8664|0xaa64,0x20b)=>(112,108),_=>return None};
 let dirs=u32at(&opt,count_at)? as usize;if dirs>16||opts<dir_at+dirs*8{return None}
 let header_size=u32at(&opt,60)? as u64;let image_size=u32at(&opt,56)? as u64;
 let align=u32at(&opt,32)? as u64;let file_align=u32at(&opt,36)? as u64;
 if header_size<table_end||header_size>size||image_size<header_size||align==0||file_align==0||!align.is_power_of_two()||!file_align.is_power_of_two()||file_align>65536||align<file_align||header_size%file_align!=0||image_size%align!=0{return None}
 let mut table=vec![0;sections*40];f.read_exact(&mut table).ok()?;
 let mut raw_spans=vec![];let mut image_spans=vec![];
 let entry=u32at(&opt,16)? as u64;let mut executable_entry=false;
 if !dll && (!matches!(u16at(&opt,68)?,2|3)||entry==0){return None}
 for sec in table.chunks_exact(40){
   let (vs,va,rs,ro)=(u32at(sec,8)? as u64,u32at(sec,12)? as u64,u32at(sec,16)? as u64,u32at(sec,20)? as u64);
   let extent=vs.max(rs);if extent==0||va<header_size||va%align!=0||va.checked_add(extent)?>image_size{return None}
   image_spans.push((va,va+extent));
   if !dll && u32at(sec,36)?&0x20000000!=0 && entry>=va && entry-va<rs && entry-va<vs.max(rs){executable_entry=true;}
   if rs>0{if ro<header_size||ro%file_align!=0||ro.checked_add(rs)?>size{return None}raw_spans.push((ro,ro+rs));}
 }
 if raw_spans.is_empty()||!dll&&!executable_entry{return None}
 raw_spans.sort_unstable();image_spans.sort_unstable();
 if raw_spans.windows(2).any(|s|s[0].1>s[1].0)||image_spans.windows(2).any(|s|s[0].1>s[1].0){return None}
 if pinned::stable_stamp(&f,false).ok().as_ref()!=Some(&before)||dir.regular_stamp(relative).ok().as_ref()!=Some(&before)||dir.identity().as_ref()!=Some(root_id){return None}
 let mut h=Sha256::new();h.update(dos);h.update(hdr);h.update(opt);h.update(table);
 Some(format!("{:x}",h.finalize()))
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn exact_physical_scope_and_replaced_objects_are_withheld(){
  let tmp=tempfile::tempdir().unwrap();let root=tmp.path().join("root");fs::create_dir(&root).unwrap();
  let sub=root.join("sub");fs::create_dir(&sub).unwrap();let f=sub.join("App.exe");
  let bytes=include!("scoped_pe_fixture.rs");fs::write(&f,bytes).unwrap();
  let id=|p:&Path|super::super::observe_item_identity(p).unwrap();
  let rootid=id(&root);let vol=rootid["volume_id"].as_str().unwrap();
  let snapshot=json!({"run":{"status":"completed"},"observations":[{"kind":"directory","path":".","identity":rootid},{"kind":"directory","path":"sub","identity":id(&sub)},{"kind":"file","path":"sub/App.exe","identity":id(&f),"size_bytes":bytes.len()}]});
  let paths=BTreeSet::from(["sub/App.exe"]);
  let run=||collect(&root,&snapshot,vol,&paths);
  assert_eq!(run()["items"].as_array().unwrap().len(),1);
  fs::rename(&f,sub.join("preserved.bin")).unwrap();fs::write(&f,bytes).unwrap();
  let changed=run();assert_eq!(changed["items"],json!([]));assert_eq!(changed["bytes_read"],0);
  fs::rename(&sub,root.join("preserved-dir")).unwrap();fs::create_dir(&sub).unwrap();fs::rename(root.join("preserved-dir/preserved.bin"),&f).unwrap();
  // Same old physical file, different ancestor identity. Do not read it.
  let changed=run();assert_eq!(changed["items"],json!([]));assert_eq!(changed["bytes_read"],0);
  let outside=tmp.path().join("outside.exe");fs::write(&outside,bytes).unwrap();
  let blocked=collect(&root,&snapshot,vol,&BTreeSet::from(["../outside.exe"]));
  assert_eq!(blocked["bytes_read"],0);assert_eq!(blocked["items"],json!([]));
 }
 #[test]fn v123_separate_diagnostic_receipt_keeps_claim_shape(){
  let tmp=tempfile::tempdir().unwrap();let root=tmp.path().join("root");fs::create_dir(&root).unwrap();
  let good=root.join("App.exe");let bad=root.join("Broken.exe");
  let bytes=include!("scoped_pe_fixture.rs");fs::write(&good,bytes).unwrap();fs::write(&bad,[0u8;64]).unwrap();
  let id=|p:&Path|super::super::observe_item_identity(p).unwrap();
  let rootid=id(&root);let vol=rootid["volume_id"].as_str().unwrap();
  let snapshot=json!({"run":{"status":"completed"},"observations":[{"kind":"directory","path":".","identity":rootid},
   {"kind":"file","path":"App.exe","identity":id(&good),"size_bytes":bytes.len()},
   {"kind":"file","path":"Broken.exe","identity":id(&bad),"size_bytes":64}]});
  let paths=BTreeSet::from(["App.exe","Broken.exe"]);
  let old=collect(&root,&snapshot,vol,&paths);let (claims,diag)=collect_with_diagnostics(&root,&snapshot,vol,&paths);
  assert_eq!(claims,old);assert_eq!(claims["items"].as_array().unwrap().len(),1);
  assert_eq!(diag["rows"].as_array().unwrap().len(),2);
  assert_eq!(diag["rows"][0]["code"],"claim_usable");assert_eq!(diag["rows"][1]["code"],"pe_version_unavailable");
  assert!(claims.get("rows").is_none());
 }
}

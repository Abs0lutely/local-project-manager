//! Bounded, selected-scope subset of PyPA installed projects RECORD.
//! RECORD means membership in a recorded installed distribution, never
//! exclusive runtime use, publisher authentication or authorization to uninstall.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const DOC_CAP:usize=64*1024;
const MEMBER_CAP:usize=4*1024*1024;
struct Record{owner:String,base:String,metadata:Value,record:Value,rows:BTreeMap<String,(Option<String>,Option<u64>)>}
fn csv_row(line:&str)->Option<Vec<String>>{
 let mut it=line.chars().peekable();let mut fields=Vec::new();
 loop{
  if fields.len()>=3{return None}
  let quoted=it.peek()==Some(&'"');if quoted{it.next();}
  let mut s=String::new();
  loop{match it.peek().copied(){
   Some('"') if quoted=>{it.next();if it.peek()==Some(&'"'){it.next();s.push('"');}else{break}},
   Some(',') if !quoted=>break,
   None if quoted=>return None,
   None=>break,
   Some('"')=>return None,
   Some(x)=>{if x.is_control(){return None}it.next();s.push(x);if s.len()>2048{return None}}
  }}
  fields.push(s);match it.next(){Some(',')=>continue,None=>break,_=>return None}
 }
 (fields.len()==3).then_some(fields)
}
fn relative_record(s:&str)->Option<String>{
 let p=s.replace('\\',"/");
 if !relative(&p)||p.len()>2048||p.split('/').any(|q|q=="."||q==".."||q.ends_with(['.',' '])||q.contains('%')||{let n=q.split('.').next().unwrap_or("").to_ascii_uppercase();matches!(n.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CLOCK$"|"CONIN$"|"CONOUT$")||(n.chars().count()==4&&(n.starts_with("COM")||n.starts_with("LPT"))&&n.chars().last().is_some_and(|c|c.is_ascii_digit()||matches!(c,'¹'|'²'|'³')))}){return None}
 Some(p)
}
fn encoded_hex_sha(hex:&str)->Option<String>{
 let bytes=(0..hex.len()).step_by(2).map(|i|u8::from_str_radix(hex.get(i..i+2)?,16).ok()).collect::<Option<Vec<_>>>()?;
 if bytes.len()!=32{return None}
 let alphabet=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";let mut s=String::new();let mut bits=0u32;let mut n=0;
 for byte in bytes{bits=(bits<<8)|byte as u32;n+=8;while n>=6{n-=6;s.push(alphabet[((bits>>n)&63) as usize] as char);}}
 if n>0{s.push(alphabet[((bits<<(6-n))&63) as usize] as char)}
 Some(s)
}
fn metadata_identity(text:&str)->Option<(String,String)>{
 let mut name=None;let mut version=None;let mut mv=None;
 for line in text.lines().take(512){
   if line.is_empty(){break}if line.starts_with([' ','\t']){return None}
   if let Some(x)=line.strip_prefix("Name: "){if name.replace(x).is_some(){return None}}
   if let Some(x)=line.strip_prefix("Version: "){if version.replace(x).is_some(){return None}}
   if let Some(x)=line.strip_prefix("Metadata-Version: "){if mv.replace(x).is_some(){return None}}
 }
 let (n,v,m)=(name?,version?,mv?);
 if !matches!(m,"1.0"|"1.1"|"1.2"|"2.0"|"2.1"|"2.2"|"2.3"|"2.4"|"2.5")||n.is_empty()||v.is_empty()||!n.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||!v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+!".contains(&b)){return None}
 let mut normalized=String::new();let mut sep=false;for c in n.to_ascii_lowercase().chars(){if matches!(c,'.'|'_'|'-'){sep=true}else{if sep&&!normalized.is_empty(){normalized.push('_')}sep=false;normalized.push(c)}}
 if normalized.is_empty(){return None}Some((normalized,v.to_owned()))
}
fn member(path:&str)->bool{let n=leaf(path).to_ascii_lowercase();[".exe",".dll",".pyd",".py",".bat",".cmd",".so"].iter().any(|x|n.ends_with(x))}
fn receipt_and_text(root:&Dir,path:&str,items:&BTreeMap<String,Value>)->Option<(Value,String)>{
 let row=items.get(path).filter(|r|r["kind"]=="file")?;let first=observe_file_receipt(&root.original().join(path),DOC_CAP)?;
 let (bytes,cut)=root.read_relative(path,DOC_CAP).ok()?;if cut{return None}
 use sha2::{Digest,Sha256};if first["sha256"]!=format!("{:x}",Sha256::digest(&bytes))||first["identity"]!=row["identity"]||first["size"]!=row["size_bytes"]{return None}
 Some((first,String::from_utf8(bytes).ok()?))
}
pub(super) fn inspect_records(s:&mut Walk,root:&Dir){
 // Do not manufacture uniqueness if any distribution in this installation
 // base is opaque, excluded or incompletely read. No new filesystem scope.
 let mut groups=BTreeMap::<String,Vec<String>>::new();
 for (p,r) in &s.items{if r["kind"]=="directory"&&leaf(p).to_ascii_lowercase().ends_with(".dist-info"){groups.entry(parent(p).into()).or_default().push(p.clone());}}
 let mut budget=16usize*1024*1024;let mut doc_budget=16usize*1024*1024;let mut attempts=0usize;let mut out=Vec::new();
 for (base,owners) in groups{
  if owners.len()>64||out.len()>=256{continue}
  let Some(base_stamp)=s.items.get(&base).and_then(|r|r["details"].get("record_base_stamp")).filter(|v|v["identity"]==s.items[&base]["identity"])else{continue};
  let base_dir=if base=="."{root.original().to_owned()}else{root.original().join(&base)};
  if observe_directory_receipt(&base_dir).as_ref()!=Some(base_stamp){continue}
  let direct_complete=s.coverage.iter().any(|v|v["path"]==base&&v["status"]=="completed");
  if !direct_complete||s.coverage.iter().any(|v|v["status"]!="completed"&&v["path"].as_str().is_some_and(|p|parent(p)==base&&leaf(p).to_ascii_lowercase().ends_with(".dist-info"))){continue}
  let mut records=Vec::new();let mut opaque=false;
  for owner in owners{
   attempts+=1;if attempts>128{opaque=true;break}
   let mut parse=||->Option<Record>{
    let dir=s.items.get(&owner)?;if dir["identity"]["file_id"].is_null(){return None}
    let mp=join(&owner,"METADATA");let rp=join(&owner,"RECORD");
    let cost=s.items.get(&mp)?["size_bytes"].as_u64()?.checked_add(s.items.get(&rp)?["size_bytes"].as_u64()?)? as usize;
    if cost>doc_budget||cost>2*DOC_CAP{return None}doc_budget-=cost;
    let (metadata,mt)=receipt_and_text(root,&mp,&s.items)?;let(n,v)=metadata_identity(&mt)?;
    if leaf(&owner).to_ascii_lowercase()!=format!("{n}-{v}.dist-info").to_ascii_lowercase(){return None}
    let (record,rt)=receipt_and_text(root,&rp,&s.items)?;
    let mut rows=BTreeMap::new();let mut count=0;
    for l in rt.lines(){count+=1;if count>512{return None}let f=csv_row(l)?;let path=join(&base,&relative_record(&f[0])?);
      // Empty optional size/hash denotes an unproven claim, not a positive.
      let hash=if f[1].is_empty(){None}else{Some(f[1].strip_prefix("sha256=").filter(|x|x.len()==43&&x.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'))?.to_owned())};
      let size=if f[2].is_empty(){None}else{Some(f[2].parse::<u64>().ok()?)};
      if cfg!(windows)&&rows.keys().any(|p:&String|p.eq_ignore_ascii_case(&path)){return None}
      if rows.insert(path,(hash,size)).is_some(){return None}
    }
    let mh=encoded_hex_sha(metadata["sha256"].as_str()?)?;
    if rows.get(&mp)!=Some(&(Some(mh),metadata["size"].as_u64()))||rows.get(&rp)!=Some(&(None,None)){return None}
    Some(Record{owner:owner.clone(),base:base.clone(),metadata,record,rows})
   };
   if let Some(rec)=parse(){records.push(rec)}else{opaque=true;break}
  }
  if opaque{continue}
  let mut by_id=BTreeMap::<(String,String),BTreeSet<String>>::new();
  let mut by_path=BTreeMap::<String,BTreeSet<String>>::new();
  let mut physical_paths=BTreeMap::<(String,String),BTreeSet<String>>::new();
  let canon=|p:&str|if cfg!(windows){p.to_ascii_lowercase()}else{p.to_owned()};
  for rec in &records{for path in rec.rows.keys(){
   by_path.entry(canon(path)).or_default().insert(rec.owner.clone());
   if let Some(row)=s.items.get(path){if let (Some(vol),Some(fid))=(row["identity"]["volume_id"].as_str(),row["identity"]["file_id"].as_str()){
     by_id.entry((vol.into(),fid.into())).or_default().insert(rec.owner.clone());
     physical_paths.entry((vol.into(),fid.into())).or_default().insert(canon(path));
   }}
  }}
  let peers:Vec<_>=records.iter().map(|r|json!({"owner":r.owner,"metadata_path":join(&r.owner,"METADATA"),"metadata":r.metadata,"record_path":join(&r.owner,"RECORD"),"record":r.record})).collect();
  let before=out.len();
  for rec in records{
   let Some(owner_id)=s.items[&rec.owner]["identity"]["volume_id"].as_str()else{continue};
   for (path,(hash,size)) in &rec.rows{
    if out.len()>=256{break}
    let (Some(hash),Some(size))=(hash,size)else{continue};
    let Some(row)=s.items.get(path).filter(|r|r["kind"]=="file")else{continue};
    let (Some(vol),Some(fid))=(row["identity"]["volume_id"].as_str(),row["identity"]["file_id"].as_str())else{continue};
    if vol!=owner_id||!member(path)||path.starts_with(&format!("{}/",rec.owner))||*size>MEMBER_CAP as u64||*size as usize>budget||
      by_path.get(&canon(path)).map_or(0,BTreeSet::len)!=1||by_id.get(&(vol.into(),fid.into())).map_or(0,BTreeSet::len)!=1||physical_paths.get(&(vol.into(),fid.into())).map_or(0,BTreeSet::len)!=1{continue}
    budget-=*size as usize;
    let Some(actual)=observe_file_receipt(&root.original().join(path),MEMBER_CAP)else{continue};
    if actual["identity"]!=row["identity"]||actual["size"]!=*size||encoded_hex_sha(actual["sha256"].as_str().unwrap_or("")).as_ref()!=Some(hash){continue}
    let evidence=json!({"owner":rec.owner,"record_path":join(&rec.owner,"RECORD"),"record":rec.record,"metadata_path":join(&rec.owner,"METADATA"),"metadata":rec.metadata,"member":actual,"base":rec.base,"base_stamp":base_stamp,"peers":peers});
    out.push((path.clone(),rec.owner.clone(),evidence));
   }
  }
  if observe_directory_receipt(&base_dir).as_ref()!=Some(base_stamp){out.truncate(before)}
 }
 for (path,owner,proof) in out{
  if let Some(o)=s.items.get_mut(&owner){add_signal(o,"python_distribution_record");}
  if let Some(row)=s.items.get_mut(&path){row["details"]["distribution_record_witness"]=proof;add_edge(row,&owner,"distribution_member");}
 }
}

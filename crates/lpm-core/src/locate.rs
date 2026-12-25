//! Read-only, lexical lookup. Never open, expand, canonicalize or execute the caller's target.
use crate::{err,R}; use rusqlite::Connection; use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

pub(crate) fn key(path:&str)->Option<String>{
 if path.is_empty()||path.encode_utf16().count()>32767||path.chars().any(char::is_control){return None}
 // The normal extended local drive spelling is allowed, but not UNC, volume or device namespaces.
 if let Some(local)=path.strip_prefix(r"\\?\"){let b=local.as_bytes();if b.len()<3||!b[0].is_ascii_alphabetic()||b[1]!=b':'||b[2]!=b'\\'{return None}}
 let path=path.strip_prefix(r"\\?\").unwrap_or(path);
 let b=path.as_bytes();
 // Portable tests accept Windows-style drive roots on a Linux builder. No UNC/device, no drive-relative paths.
 let win=b.len()>=3&&b[0].is_ascii_alphabetic()&&b[1]==b':'&&(b[2]==b'\\'||b[2]==b'/');
 if win{
  let mut parts=Vec::new();
  for part in path[3..].split(['\\','/']).filter(|s|!s.is_empty()){
   if part=="."{continue}if part==".."||part.ends_with([' ','.'])||part.chars().any(|c|matches!(c,'<'|'>'|'|'|'?'|'*'|'"'|':')){return None}
   let stem=part.split('.').next()?.to_ascii_uppercase();
   if ["CON","NUL","PRN","AUX","CONIN$","CONOUT$"].contains(&stem.as_str())||(["COM","LPT"].iter().any(|s|stem.strip_prefix(s).is_some_and(|n|matches!(n,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))){return None}
   parts.push(part.to_owned());
  }
  return Some(format!("{}:/{}",(b[0] as char).to_ascii_lowercase(),parts.join("/")))
 }
 #[cfg(unix)] {
  if path.starts_with('/')&&!path.starts_with("//"){let mut parts=Vec::new();for p in path.split('/').filter(|s|!s.is_empty()&&*s!="."){if p==".."{return None}parts.push(p)}
    return Some(format!("/{}",parts.join("/")))}
 }
 None
}

/// Advisory only; never joins records or selects a possibly different Unicode filename.
pub(crate) fn spelling_hint(a:&str,b:&str)->bool{
 if a==b||a.as_bytes().get(1)!=Some(&b':')||b.as_bytes().get(1)!=Some(&b':'){return false}
 #[cfg(windows)]{
  #[link(name="kernel32")] unsafe extern "system"{fn CompareStringOrdinal(a:*const u16,n:i32,b:*const u16,m:i32,ignore_case:i32)->i32;}
  let first:Vec<_>=a.encode_utf16().collect();let second:Vec<_>=b.encode_utf16().collect();
  // CSTR_EQUAL=2. An API failure is never evidence of either a match or a hint.
  unsafe{CompareStringOrdinal(first.as_ptr(),first.len() as i32,second.as_ptr(),second.len() as i32,1)==2}
 }
 #[cfg(not(windows))]{a.to_lowercase()==b.to_lowercase()} // portable hint only, not an identity key
}
pub(crate) fn locate(c:&Connection,p:&Value)->R<Value>{
 let target=p.as_object().filter(|x|x.len()==1).and_then(|x|x.get("path")).and_then(Value::as_str).and_then(key).ok_or_else(||err("ERR_VALIDATION","请选择绝对本机路径；不接受网络路径、命令、设备路径或上级目录跳转。"))?;
 // Only current deployments of active assets. Commands, URIs, arguments and execution roles
 // are not consulted: an installer path match is a link to its record, NOT permission to run it.
 let mut st=c.prepare("SELECT a.id,a.display_name,d.root_path,d.canonical_path,NULL FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE a.archive_status='active' AND d.is_archived=0 UNION ALL SELECT a.id,a.display_name,NULL,NULL,e.program_path FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id JOIN assets a ON a.id=d.asset_id WHERE a.archive_status='active' AND d.is_archived=0 AND e.kind IN ('executable','script')")?;
 let mut rows=st.query([])?;let mut close=false;let mut matched:BTreeMap<(String,String),BTreeSet<&'static str>>=BTreeMap::new();
 while let Some(row)=rows.next()?{
  let mut provenance=None;
  for (i,cat) in [(2,"deployment"),(3,"deployment"),(4,"entrypoint")]{if let Some(k)=row.get::<_,Option<String>>(i)?.as_deref().and_then(key){if k==target{provenance=Some(cat);break} else if !close && spelling_hint(&k,&target){close=true}}}
  if let Some(kind)=provenance{matched.entry((row.get(1)?,row.get(0)?)).or_default().insert(kind);}
 }
 let total=matched.len();let matches:Vec<_>=matched.into_iter().take(100).map(|((name,id),k)|json!({"id":id,"name":name,"matched_on":k})).collect();
 Ok(json!({"status":match total{0=>"not_registered",1=>"matched",_=>"ambiguous"},"hint":if total==0 && close{Some("spelling_unverified")}else{None},"total_matches":total,"has_more":total>matches.len(),"matches":matches}))
}
#[cfg(test)] mod tests{
 use super::*;use crate::{initialize,invoke};use rusqlite::params;
 #[test]fn normalized_local_only(){assert_eq!(key(r"C:\A\.\B\"),Some("c:/A/B".into()));assert_eq!(key(r"C:/A//B"),key(r"c:\A\B"));assert_eq!(key(r"\\?\C:\test"),key(r"C:\test"));for p in [r"c:relative",r"\\host\a",r"C:\A\..\B",r"C:\A\NUL.txt",r"\\?\UNC\remote\test",r"C:\a:stream","https://net/example"]{assert_eq!(key(p),None,"{p}")}}
 #[test]fn exact_and_ambiguous(){let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();let c=crate::connection(d.path(),true).unwrap();
 for (id,root,arch) in [("A",r"C:\one",0),("B",r"C:\two",0),("C",r"C:\three",1)]{
 c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?1,?1,?1,'portable','t','t')",[id]).unwrap();
 c.execute("INSERT INTO deployments(id,asset_id,label,root_path,delivery_form,is_archived,created_at,updated_at) VALUES(?1,?1,'d',?2,'portable',?3,'t','t')",params![id,root,arch]).unwrap();
 for suffix in ["1","2"]{c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,created_at,updated_at) VALUES(?1,?2,'p','primary','executable',?3,'t','t')",params![format!("{id}{suffix}"),id,r"C:\shared\main.exe"]).unwrap();}
 }
 let at=|path:&str|invoke(d.path(),"assets.locate",json!({"path":path})).unwrap();
 assert_eq!(at("c:/one")["matches"][0],json!({"id":"A","name":"A","matched_on":["deployment"]}));
 let e=at("c:/shared/main.exe");assert_eq!((e["status"].as_str(),e["total_matches"].as_i64()),(Some("ambiguous"),Some(2)));
 assert_eq!(e["matches"][0]["matched_on"],json!(["entrypoint"]));for unknown in ["C:/three","C:/one/unregistered.txt","C:/onetwo"]{assert_eq!(at(unknown)["status"],"not_registered")}
 assert_eq!(invoke(d.path(),"system.health",json!({})).unwrap()["global_revision"],1);
 }
 #[test]fn case_is_never_an_identity_assertion(){
 let d=tempfile::tempdir().unwrap();initialize(d.path()).unwrap();let c=crate::connection(d.path(),true).unwrap();
 c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('Q','Q','Private test','project','t','t')",[]).unwrap();
 c.execute("INSERT INTO deployments(id,asset_id,label,root_path,delivery_form,created_at,updated_at) VALUES('d','Q','sample',?1,'dev_repo','t','t')",[r"C:\QA\Ärger"]).unwrap();
 let at=|p:&str|invoke(d.path(),"assets.locate",json!({"path":p})).unwrap();
 let hinted=at("c:/qa/ärger");assert_eq!(hinted["status"],"not_registered");assert_eq!(hinted["hint"],"spelling_unverified");assert_eq!(hinted["matches"],json!([]));assert!(!hinted.to_string().contains("Private test"));
 let ascii_mismatch=at("c:/qa/Ärger");assert_eq!(ascii_mismatch["status"],"not_registered");assert_eq!(ascii_mismatch["hint"],"spelling_unverified");
 // Two actual ledger spellings differing only in case must remain separately addressable.
 c.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES('S','S','another','project','t','t')",[]).unwrap();
 c.execute("INSERT INTO deployments(id,asset_id,label,root_path,delivery_form,created_at,updated_at) VALUES('s','S','sample','c:/qa/ärger','dev_repo','t','t')",[]).unwrap();
 assert_eq!(at("c:/qa/ärger")["matches"][0]["id"],"S");
 let exact=at("C:/QA/Ärger");assert_eq!(exact["matches"][0]["id"],"Q");assert!(exact["hint"].is_null());assert!(at("C:/QA/unknown")["hint"].is_null());
 } 
 #[test]fn offline_lookup_does_not_create(){let d=tempfile::tempdir().unwrap();assert_eq!(invoke(&d.path().join("offline"),"assets.locate",json!({"path":"C:/absent"})).unwrap_err().code,"ERR_IO_PERMISSION");assert_eq!(std::fs::read_dir(d.path()).unwrap().count(),0);}
}

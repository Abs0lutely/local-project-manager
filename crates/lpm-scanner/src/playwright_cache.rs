//! V91 versioned, read-only Playwright registry format adapter (FFmpeg only).
//! An index and descriptor are *installation/retention declarations*, not
//! runtime consumers, cryptographic provenance, ownership or cleanup evidence.
//! Upstream 2f0ecd695e14ee0ea228030fe382326150d27805, registry/index.ts and
//! oopDownloadBrowserMain.ts. Never opens a path learned from an index.
use super::*;
use sha2::{Digest,Sha256};
use sha1::Sha1;
use std::{collections::BTreeMap,time::{Instant,Duration}};
const MAX_READ:usize=1024*1024;
const MAX_ROWS:usize=128;
const DOC_CAP:usize=64*1024;
const LINK_CAP:usize=4096;
const UPSTREAM:&str="microsoft/playwright@2f0ecd695e14ee0ea228030fe382326150d27805";
pub fn supported_payload()->Option<&'static str>{
 #[cfg(all(windows,target_arch="x86_64"))]{Some("ffmpeg-win64.exe")}
 #[cfg(all(target_os="linux",any(target_arch="x86_64",target_arch="aarch64")))]{Some("ffmpeg-linux")}
 #[cfg(not(any(all(windows,target_arch="x86_64"),all(target_os="linux",any(target_arch="x86_64",target_arch="aarch64")))))]{None}
}
pub fn path_key(raw:&str)->Option<String>{
 if raw.is_empty()||raw.len()>LINK_CAP||raw.trim()!=raw||raw.chars().any(char::is_control)||raw.contains(['%','$','`','|','<','>','*','?'])||raw.starts_with("//")||raw.starts_with("\\\\"){return None}
 let p=Path::new(raw);if !p.is_absolute(){return None}
 #[cfg(windows)]{
  if !matches!(p.components().next(),Some(std::path::Component::Prefix(x)) if matches!(x.kind(),std::path::Prefix::Disk(_)))||raw.get(2..)?.contains(':'){return None}
 }
 #[cfg(not(windows))]if raw.contains(['\\',':']){return None}
 let slash=raw.replace('\\',"/");
 let components=if cfg!(windows){slash.get(3..)?}else{slash.get(1..)?};
 if components.is_empty()||components.split('/').any(|x|x.is_empty()||x=="."||x==".."||x.ends_with(['.',' '])){return None}
 // Exact component spelling is intentionally conservative: Windows
 // supports per-directory case-sensitive names, so folding could bind
 // a declaration for another unobserved object. Slash syntax only.
 Some(format!("{:x}",Sha256::digest(slash.as_bytes())))
}
fn rel(p:&str)->bool{p=="."||relative(p)}
fn at(root:&Path,p:&str)->PathBuf{if p=="."{root.to_owned()}else{root.join(p)}}
fn leaf(p:&str)->&str{p.rsplit('/').next().unwrap_or(p)}
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|v|v.0)}
fn join(a:&str,b:&str)->String{if a=="."{b.into()}else{format!("{a}/{b}")}}
fn rev(s:&str)->bool{!s.is_empty()&&s.len()<=12&&s.bytes().all(|x|x.is_ascii_digit())&&s!="0"&&!s.starts_with('0')}
fn hex(s:&str,n:usize)->bool{s.len()==n&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
fn word(s:&str,max:usize)->bool{!s.is_empty()&&s.len()<=max&&s.bytes().all(|x|x.is_ascii_alphanumeric()||b".-_+".contains(&x))}
fn depth_ok(b:&[u8])->bool{let(mut depth,mut strng,mut escape)=(0u8,false,false);for &x in b{if strng{if escape{escape=false}else if x==b'\\'{escape=true}else if x==b'"'{strng=false}}else{match x{b'"'=>strng=true,b'{'|b'['=>{if depth==12{return false}depth+=1},b'}'|b']'=>{if depth==0{return false}depth-=1},_=>{}}}}!strng&&depth==0}
fn json_doc(b:&[u8])->Option<Value>{if !depth_ok(b){return None}strict_config::parse(std::str::from_utf8(b).ok()?)}
fn semver(s:&str)->bool{if !word(s,80){return false}let main=s.split(['-','+']).next().unwrap_or("");let xs=main.split('.').collect::<Vec<_>>();xs.len()==3&&xs.iter().all(|x|!x.is_empty()&&x.len()<=10&&x.bytes().all(|b|b.is_ascii_digit()))}
fn package(b:&[u8])->Option<String>{let p=json_doc(b)?;if p["name"]!="playwright-core"{return None}let version=p["version"].as_str().filter(|s|semver(s))?;Some(version.into())}
fn descriptor(b:&[u8])->Option<Value>{
 let doc=json_doc(b)?;if doc.as_object()?.keys().any(|k|!matches!(k.as_str(),"comment"|"browsers")){return None}
 if doc.get("comment").is_some_and(|v|!v.as_str().is_some_and(|s|s.len()<=512&&!s.chars().any(char::is_control))){return None}
 let a=doc["browsers"].as_array().filter(|v|!v.is_empty()&&v.len()<=64)?;let mut seen=std::collections::BTreeSet::new();let mut out=Value::Null;
 for d in a{
  let m=d.as_object()?;if m.len()>16||m.keys().any(|k|!matches!(k.as_str(),"name"|"revision"|"installByDefault"|"browserVersion"|"title"|"revisionOverrides"|"baseHash")){return None}
  let n=d["name"].as_str().filter(|s|word(s,48)&&s.bytes().all(|x|x.is_ascii_lowercase()||x.is_ascii_digit()||b"-_".contains(&x)))?;
  if !seen.insert(n){return None}let r=d["revision"].as_str().filter(|r|rev(r))?;let default=d["installByDefault"].as_bool()?;
  if d.get("browserVersion").is_some_and(|v|!v.as_str().is_some_and(|s|word(s,64)))||d.get("title").is_some_and(|v|!v.as_str().is_some_and(|s|s.len()<=128&&!s.chars().any(char::is_control)))||d.get("baseHash").is_some_and(|v|!v.as_str().is_some_and(|s|hex(s,64))){return None}
  let overrides=if let Some(v)=d.get("revisionOverrides"){let m=v.as_object()?;if m.len()>32||m.iter().any(|(k,v)|!word(k,64)||!v.as_str().is_some_and(rev)){return None}m.len()}else{0};
  if n=="ffmpeg"{
   // Exact current upstream FFmpeg has no platform overrides. An override
   // is an unsupported format variant, not a fallback to the default revision.
   if overrides!=0{return None}
   out=json!({"name":"ffmpeg","revision":r,"install_by_default":default})
  }
 }
 (!out.is_null()).then_some(out)
}
struct Budget{used:usize,start:Instant,hit:bool}
impl Budget{fn new()->Self{Self{used:0,start:Instant::now(),hit:false}}fn charge(&mut self,n:usize)->bool{if self.start.elapsed()>Duration::from_secs(1)||self.used.saturating_add(n)>MAX_READ{self.hit=true;return false}self.used+=n;true}}
fn identity(v:&Value,vol:&str)->bool{v["volume_id"]==vol&&v["file_id"].as_str().is_some_and(|v|!v.is_empty()&&v.len()<=256)}
fn read(root:&Path,row:&Value,vol:&str,cap:usize,b:&mut Budget)->Option<(Vec<u8>,Value)>{
 let r=row["path"].as_str().filter(|p|rel(p)&&*p!=".")?;if row["kind"]!="file"||!identity(&row["identity"],vol){return None}
 let size=row["size_bytes"].as_u64().filter(|v|*v<=cap as u64)? as usize;// Reserve the sentinel byte plus the zero-length marker probe; do not
 // read the larger class cap if a file grows between stat and open.
 if !b.charge(size.max(1).saturating_add(1)){return None}
 let path=at(root,r);let dirs=Dir::chain(path.parent()?).ok()?;let d=dirs.last()?;let name=path.file_name()?.to_str()?;
 let s=d.regular_stamp(name).ok()?;if s["identity"]!=row["identity"]||s["size"].as_u64()!=Some(size as u64){return None}
 let(bytes,cut)=d.read(name,size.max(1)).ok()?;if cut||bytes.len()!=size||d.regular_stamp(name).ok().as_ref()!=Some(&s){return None}
 if b.start.elapsed()>Duration::from_secs(1){b.hit=true;return None}
 Some((bytes.clone(),json!({"path":r,"identity":s["identity"],"size":size,"sha256":format!("{:x}",Sha256::digest(&bytes))})))
}
fn directory(root:&Path,index:&BTreeMap<&str,&Value>,p:&str,vol:&str)->Option<Value>{
 let row=index.get(p)?;if row["kind"]!="directory"||!identity(&row["identity"],vol)||observe_item_identity(&at(root,p)).as_ref()!=Some(&row["identity"]){return None}Some(row["identity"].clone())
}
fn unknown(state:&str,count:usize)->Value{json!({"adapter":"playwright_ffmpeg_registry_v91","upstream":UPSTREAM,"state":state,"packages":[],"links":[],"caches":[],"unknown":count,"runtime_verified":false})}
/// Only invoked with the actual fully observed scope, not caller-supplied paths.
/// The small, schema-specific receipt contains no package scripts, dependency
/// URLs, original descriptor/comment, link contents or executable bytes.
pub fn project(root:&Path,snapshot:&Value,vol:&str,depth:u8)->Value{
 let Some(payload)=supported_payload()else{return unknown("unsupported_platform",0)};
 if snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false||!snapshot["coverage"].as_array().is_some_and(|a|!a.is_empty()&&a.iter().all(|x|x["status"]=="completed")){return unknown("unknown_scope",0)}
 let mut b=Budget::new();let mut index=BTreeMap::new();for row in snapshot["observations"].as_array().into_iter().flatten(){
  if let Some(p)=row["path"].as_str().filter(|p|rel(p)){if index.insert(p,row).is_some(){return unknown("unknown_scope",0)}}
 }
 let Some(root_id)=directory(root,&index,".",vol)else{return unknown("unknown_scope",0)};
 // Only these observed names. Never search PATH or follow a .links payload.
 let manifests:Vec<_>=index.iter().filter(|(p,r)|leaf(p)=="browsers.json"&&r["kind"]=="file"&&index.contains_key(join(parent(p),"package.json").as_str())).take(MAX_ROWS+1).collect();
 
 let dirs:Vec<_>=index.iter().filter(|(p,r)|r["kind"]=="directory"&&leaf(p).strip_prefix("ffmpeg-").is_some_and(rev)&&index.contains_key(join(parent(p),".links").as_str())).take(MAX_ROWS+1).collect();
 if [manifests.len(),dirs.len()].iter().any(|n|*n>MAX_ROWS){return unknown("unknown_budget",MAX_ROWS+1)}
 let(mut packages,mut link_rows,mut caches)=(vec![],vec![],vec![]);let mut withheld=0usize;
 for(p,row)in manifests{
  let base=parent(p);
  let result=(||{
   let id=directory(root,&index,base,vol)?;
   let pkg=index.get(join(base,"package.json").as_str())?;let(raw,pr)=read(root,pkg,vol,DOC_CAP,&mut b)?;let version=package(&raw)?;
   let(raw,dr)=read(root,row,vol,DOC_CAP,&mut b)?;let descriptor=descriptor(&raw)?;
   let path=at(root,base);let key=path_key(path.to_str()?)?;
   Some(json!({"base":base,"identity":id,"package_key":key,"package_version":version,"package_receipt":pr,"descriptor_receipt":dr,"descriptor":descriptor}))
  })();if let Some(r)=result{packages.push(r)}else{withheld+=1}if b.hit{return unknown("unknown_budget",withheld)}
 }
 for(p,_)in dirs{
  let base=parent(p);let revision=leaf(p).strip_prefix("ffmpeg-").unwrap_or("");
  let result=(||{
   let id=directory(root,&index,p,vol)?;let base_id=directory(root,&index,base,vol)?;
   let marker=index.get(join(p,"INSTALLATION_COMPLETE").as_str())?;if marker["size_bytes"]!=0{return None}
   let binary=join(p,payload);let o=index.get(binary.as_str())?;if o["kind"]!="file"||!identity(&o["identity"],vol)||o["size_bytes"].as_u64().is_none_or(|v|v==0){return None}
   let stamp=observe_resource_stamp(&at(root,&binary))?;if stamp["identity"]!=o["identity"]||stamp["size_bytes"]!=o["size_bytes"]{return None}
   let(raw,mr)=read(root,marker,vol,1,&mut b)?;if !raw.is_empty(){return None}
   Some(json!({"cache_base":base,"cache_identity":base_id,"deployment":p,"deployment_identity":id,"revision":revision,"marker_receipt":mr,"payload":binary,"payload_identity":o["identity"],"payload_size":o["size_bytes"]}))
  })();if let Some(r)=result{caches.push(r)}else{withheld+=1}if b.hit{return unknown("unknown_budget",withheld)}
 }
 // No content read merely because an unrelated folder is named .links.
 // Reuse only cache bases whose own marker, payload and identities passed.
 let mut eligible=0usize;
 for(p,row)in index.iter().filter(|(p,r)|leaf(parent(p))==".links"&&r["kind"]=="file"){

  let dir=parent(p);let base=parent(dir);
  if !caches.iter().any(|v:&Value|v["cache_base"]==base){withheld=withheld.saturating_add(1);continue}
  eligible+=1;if eligible>MAX_ROWS{return unknown("unknown_budget",MAX_ROWS+1)}
  let result=(||{if !hex(leaf(p),40){return None}let id=directory(root,&index,base,vol)?;let links_id=directory(root,&index,dir,vol)?;
   let(raw,receipt)=read(root,row,vol,LINK_CAP,&mut b)?;let text=std::str::from_utf8(&raw).ok()?;
   if format!("{:x}",Sha1::digest(&raw))!=leaf(p){return None}let key=path_key(text)?;
   Some(json!({"cache_base":base,"cache_identity":id,"links_dir":dir,"links_identity":links_id,"target_key":key,"index_sha1":leaf(p),"index_receipt":receipt}))
  })();if let Some(r)=result{link_rows.push(r)}else{withheld+=1}if b.hit{return unknown("unknown_budget",withheld)}
 }
 if b.start.elapsed()>Duration::from_secs(1){return unknown("unknown_budget",withheld)}
 if observe_item_identity(root).as_ref()!=Some(&root_id){return unknown("unknown_scope",withheld)}
 json!({"adapter":"playwright_ffmpeg_registry_v91","upstream":UPSTREAM,"state":"observed","root_identity":root_id,"scan_depth":depth,"platform_payload":payload,"packages":packages,"links":link_rows,"caches":caches,"unknown":withheld,"read_budget_reserved_bytes":b.used,"runtime_verified":false})
}

#[cfg(test)]
mod case_safety_tests{
 use super::*;
 #[test]fn exact_case_and_namespace_key(){
  #[cfg(windows)]{
   assert_ne!(path_key(r"G:\Exact\Package"),path_key(r"G:\Exact\package"));
   assert!(path_key(r"G:\Exact\Package").is_some());
   assert_eq!(path_key(r"G:\Exact\Package"),path_key("G:/Exact/Package"));
   assert!(path_key(r"\\server\share\Package").is_none());
  }
  #[cfg(not(windows))]{
   assert_ne!(path_key("/Exact/Package"),path_key("/Exact/package"));
   assert!(path_key("/Exact/Package").is_some());
  }
 }
}

//! Explicit confirmed-deployment metadata only. No file content, execution,
//! hashing, cleanup or unrelated-directory scan. Two bounded complete passes.
use super::pinned::{Dir,is_link};
use super::simulation_scope;
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},fs,path::Path,time::{Duration,Instant}};
const SAFE_BYTES:u64=9_007_199_254_740_991;
const MAX_MAP_BYTES:usize=32*1024*1024;
struct Budget<'a>{start:Instant,ms:u64,cap:usize,done:usize,bytes:usize,space:bool,progress:&'a mut dyn FnMut(usize)->bool}
impl Budget<'_>{
 fn time(&self)->Result<(),&'static str>{if self.start.elapsed()>=Duration::from_millis(self.ms){Err("time_budget")}else{Ok(())}}
 fn poll(&mut self)->Result<(),&'static str>{if (self.progress)(self.done){Err("canceled")}else{self.time()}}
 fn before_entry(&mut self)->Result<(),&'static str>{self.time()?;if self.done%16==0{self.poll()?}if self.space&&self.done>=self.cap{return Err("entry_budget")}Ok(())}
 fn entry(&mut self){self.done+=1;}
 fn store(&mut self,p:&str,v:&Value)->Result<(),&'static str>{self.bytes=self.bytes.saturating_add(p.len()+v.to_string().len()+1);if p.len()>8192||self.bytes>MAX_MAP_BYTES{Err("receipt_budget")}else{Ok(())}}
}
type Map=BTreeMap<String,Value>;
fn stamp_file(dir:&Dir,name:&str,volume:&str,space:bool)->Result<Value,&'static str>{
 let (a,b)=if space{dir.space_stamp(name).map_err(|_|"unreadable_file")?}else{(dir.regular_stamp(name).map_err(|_|"unreadable_file")?,dir.resource_stamp(name).map_err(|_|"unreadable_file")?)};
 if a["identity"]!=b["identity"]||a["size"]!=b["size_bytes"]||a["identity"]["volume_id"]!=volume||b["size_bytes"].as_u64().is_none_or(|n|n>SAFE_BYTES)||b["link_count"].as_u64().is_none_or(|n|n<1){return Err("file_identity_or_size_unverified")}
 Ok(json!({"kind":"file","stamp":a,"physical":b}))
}
fn walk(dir:&Dir,rel:&str,depth:u8,volume:&str,instance:&str,visited:&mut BTreeSet<String>,map:&mut Map,b:&mut Budget<'_>)->Result<(),&'static str>{
 b.time()?;let a=dir.stable_stamp().map_err(|_|"unreadable_directory")?;
 let fid=a["identity"]["file_id"].as_str().ok_or("directory_identity_unverified")?;
 if a["identity"]["volume_id"]!=volume||dir.volume_instance().as_deref()!=Some(instance)||!visited.insert(fid.into()){return Err("cross_volume_or_alias")}
 let ds=json!({"kind":"directory","stamp":a});b.store(rel,&ds)?;map.insert(rel.into(),ds);
 let mut entries=fs::read_dir(dir.access()).map_err(|_|"unreadable_directory")?;
 loop{
  b.before_entry()?;let Some(entry)=entries.next()else{break};if b.done>=b.cap{return Err("entry_budget")}b.entry();let e=entry.map_err(|_|"unreadable_entry")?;
  let name=e.file_name().into_string().map_err(|_|"unrepresentable_path")?;
  if name.is_empty()||name.contains(['/', '\\','\0'])||name=="."||name==".."{return Err("unsafe_path")}
  let pr=if rel=="."{name.clone()}else{format!("{rel}/{name}")};
  let md=e.metadata().map_err(|_|"unreadable_entry")?;
  if is_link(&md){return Err("link_or_reparse_unknown")}
  if md.is_dir(){
    if depth>=32{return Err("depth_boundary")}
    let child=dir.child(&name).map_err(|_|"unreadable_directory")?;
    walk(&child,&pr,depth+1,volume,instance,visited,map,b)?;
  }else if md.is_file(){let item=stamp_file(dir,&name,volume,b.space)?;b.store(&pr,&item)?;if map.insert(pr,item).is_some(){return Err("duplicate_path")}}
  else{return Err("non_regular_object")}
 }
 if dir.stable_stamp().map_err(|_|"unreadable_directory")?!=a{return Err("directory_changed")}Ok(())
}
fn pass(path:&Path,data:&Path,program:&Path,volume:&str,id:&str,single:bool,b:&mut Budget<'_>)->Result<(Vec<Value>,String,Map),&'static str>{
 b.poll()?;let base=if single{path.parent().ok_or("unsafe_path")?}else{path};
 let chain=simulation_scope(base,data,volume).map_err(|_|"scope_or_catalog_unverified")?;
 if simulation_scope(base,program,volume).map_err(|_|"scope_or_program_unverified")?!=chain{return Err("scope_changed")}
 let opened=Dir::chain(base).map_err(|_|"scope_unavailable")?;
 if opened.iter().map(Dir::identity).collect::<Option<Vec<_>>>().as_deref()!=Some(&chain){return Err("scope_changed")}
 let root=opened.last().ok_or("root_missing")?;let instance=root.volume_instance().ok_or("volume_instance_unverified")?;
 let mut map=BTreeMap::new();
 if single{
   let name=path.file_name().and_then(|s|s.to_str()).ok_or("unsafe_path")?;b.before_entry()?;if b.done>=b.cap{return Err("entry_budget")}b.entry();
   let f=stamp_file(root,name,volume,b.space)?;
   if f["physical"]["identity"]["file_id"]!=id{return Err("registered_identity_changed")}
   b.store(".",&f)?;map.insert(".".into(),f);
 }else{
   if root.identity().as_ref().and_then(|x|x["file_id"].as_str())!=Some(id){return Err("registered_identity_changed")}
   walk(root,".",0,volume,&instance,&mut BTreeSet::new(),&mut map,b)?;
 }
 if simulation_scope(base,data,volume).map_err(|_|"scope_changed")?!=chain{return Err("scope_changed")}
 b.poll()?;Ok((chain,instance,map))
}
pub fn measure(path:&Path,data:&Path,program:&Path,volume:&str,id:&str,single:bool,cap:usize,ms:u64)->Value{
 measure_inner(path,data,program,volume,id,single,cap,ms,false,false,&mut |_|false)
}
pub fn measure_space(path:&Path,data:&Path,program:&Path,volume:&str,id:&str,single:bool,cap:usize,ms:u64,progress:&mut dyn FnMut(usize)->bool)->Value{
 measure_inner(path,data,program,volume,id,single,cap,ms,true,false,progress)
}
/// Complete inventory only inside an explicitly registered and pinned
/// scope. Relative file metadata stays in the local core; no payload read.
pub fn measure_inventory(path:&Path,data:&Path,program:&Path,volume:&str,id:&str,single:bool,cap:usize,ms:u64,progress:&mut dyn FnMut(usize)->bool)->Value{
 measure_inner(path,data,program,volume,id,single,cap,ms,true,true,progress)
}
fn measure_inner(path:&Path,data:&Path,program:&Path,volume:&str,id:&str,single:bool,cap:usize,ms:u64,space:bool,inventory:bool,progress:&mut dyn FnMut(usize)->bool)->Value{
 let mut b=Budget{start:Instant::now(),ms:ms.min(20_000),cap:cap.min(100_000),done:0,bytes:0,space,progress};
 let measured=(||->Result<(Vec<Value>,u64,u64,Option<(String,Vec<Value>)>),&'static str>{
  if id.is_empty()||volume.is_empty()||cap==0||ms==0{return Err("missing_identity_or_budget")}
  let first=pass(path,data,program,volume,id,single,&mut b)?;
  let second=pass(path,data,program,volume,id,single,&mut b)?;
  if first!=second{return Err("metadata_changed_between_passes")}
  let mut identities:BTreeMap<(String,String),(u64,u64,u64,Option<u64>)>=BTreeMap::new();let mut aliases=0u64;
  for entry in second.2.values().filter(|e|e["kind"]=="file"){
    let f=&entry["physical"];let v=f["identity"]["volume_id"].as_str().ok_or("identity_unverified")?;
    let i=f["identity"]["file_id"].as_str().filter(|s|!s.is_empty()).ok_or("identity_unverified")?;
    let size=f["size_bytes"].as_u64().ok_or("size_unverified")?;let link=f["link_count"].as_u64().ok_or("link_count_unverified")?;
    let allocation=f["allocated_bytes"].as_u64().filter(|n|*n<=SAFE_BYTES);let state=identities.entry((v.into(),i.into())).or_insert((size,link,0,allocation));
    if (state.0,state.1,state.3)!=(size,link,allocation){return Err("inconsistent_physical_receipt")}
    state.2+=1;aliases+=1;if state.2>link{return Err("inconsistent_link_count")}
  }
  let mut total=0u64;let mut members=vec![];
  for ((v,i),(size,links,count,allocated)) in identities{total=total.checked_add(size).filter(|n|*n<=SAFE_BYTES).ok_or("size_overflow")?;
    let mut row=json!({"volume_id":v,"file_index":i,"size_bytes":size,"link_count":links,"alias_count":count});if space{row["allocated_bytes"]=json!(allocated);}members.push(row);}
  let inventory=if inventory{
    let mut h=Sha256::new();h.update(b"Pandian complete observed metadata inventory v1\0");
    let mut files=Vec::new();
    for (i,(relative,entry)) in second.2.iter().enumerate(){
      if i%64==0{b.poll()?}
      let raw=entry.to_string();h.update((relative.len() as u64).to_le_bytes());h.update(relative.as_bytes());h.update((raw.len() as u64).to_le_bytes());h.update(raw.as_bytes());
      if entry["kind"]=="file"{files.push(json!({"relative_path":relative,"physical":entry["physical"],"stamp":entry["stamp"]}));}
    }
    Some((format!("{:x}",h.finalize()),files))
  }else{None};
  b.poll()?;Ok((members,total,aliases,inventory))
 })();
 match measured{
  Ok((members,bytes,aliases,inventory))=>{let mut out=json!({"state":"complete","reason":null,"logical_bytes":bytes,"file_alias_count":aliases,"members":members,"entries_checked":b.done,"passes":2,"coverage_partial":false});if let Some((digest,files))=inventory{out["inventory_digest"]=json!(digest);out["files"]=json!(files);}out},
  Err(why)=>json!({"state":"unknown","reason":why,"logical_bytes":null,"file_alias_count":null,"members":[],"entries_checked":b.done,"coverage_partial":true})
 }
}

#[cfg(target_os="linux")]
#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn actual_metadata_budget_and_single_file_and_unsafe_root(){
  let b=tempfile::tempdir().unwrap();let data=b.path().join("data");let program=b.path().join("program");let root=b.path().join("root");
  for d in [&data,&program,&root]{fs::create_dir(d).unwrap();}
  let file=root.join("inert.data");let f=fs::File::create(&file).unwrap();f.set_len(25_000_000_000).unwrap();drop(f);
  fs::hard_link(&file,root.join("alias")).unwrap();
  let chain=Dir::chain(&root).unwrap();let dir=chain.last().unwrap();let identity=dir.identity().unwrap();
  let vol=identity["volume_id"].as_str().unwrap();let id=identity["file_id"].as_str().unwrap();drop(chain);
  let good=measure(&root,&data,&program,vol,id,false,100,2000);assert_eq!(good["logical_bytes"],25_000_000_000u64);assert_eq!(good["members"].as_array().unwrap().len(),1);assert_eq!(good["file_alias_count"],2);
  let limited=measure(&root,&data,&program,vol,id,false,1,2000);assert_eq!(limited["state"],"unknown");assert!(limited["logical_bytes"].is_null());assert_eq!(limited["members"],json!([]));
  let wrong=measure(&root,&data,&program,vol,"wrong-id",false,100,2000);assert_eq!(wrong["state"],"unknown");
  let chain=Dir::chain(&root).unwrap();let rs=chain.last().unwrap().resource_stamp("inert.data").unwrap();
  let one=measure(&file,&data,&program,vol,rs["identity"]["file_id"].as_str().unwrap(),true,100,2000);assert_eq!(one["logical_bytes"],25_000_000_000u64);assert_eq!(one["file_alias_count"],1);
  assert_eq!(measure(&data,&data,&program,vol,id,false,100,2000)["state"],"unknown");
 }
}

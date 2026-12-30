//! Bounded second-stage evidence from an already observed ordinary directory.
//! The caller supplies the same source policy as formal discovery, not a new grammar.
use crate::{relative,pinned::{Dir,stable_stamp},shallow_independent_entry::{pe,PE_BYTES_CHECKED}};
use serde_json::{Value,json};
use sha2::{Sha256,Digest};
use std::{collections::BTreeMap,path::Path};
pub const DOC_BYTES:usize=8192;
pub const MAX_DOCS:usize=16;
pub enum Outcome { NotConfirmed, Positive(Value) }

pub fn observe(
 root:&Path,root_id:&Value,instance:&str,base:&str,dir_id:&Value,
 documents:&[(String,u64)],entries:&BTreeMap<String,u64>,
 doc_name:impl Fn(&str)->bool,
 mut choose:impl FnMut(&[String],&[&str])->Option<(usize,String)>,
 mut budget:impl FnMut(usize)->bool,
)->Option<Outcome>{
 if (base!="."&&!relative(base))||documents.is_empty()||documents.len()>MAX_DOCS||entries.is_empty(){return None}
 let anchors=Dir::chain(root).ok()?;
 let check_root=|d:&Dir|d.identity().as_ref()==Some(root_id)&&d.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance));
 if !check_root(anchors.last()?){return None}
 let target=if base=="."{root.to_owned()}else{root.join(base)};
 let chain=Dir::chain(&target).ok()?;let dir=chain.last()?;
 if !chain.iter().zip(&anchors).all(|(a,b)|a.identity()==b.identity())||dir.identity().as_ref()!=Some(dir_id)||
    dir_id["volume_id"]!=root_id["volume_id"]||!dir.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance)){return None}
 let before=dir.stable_stamp().ok()?;
 let mut found=Vec::new();
 for item in std::fs::read_dir(dir.access()).ok()?{
   if !budget(0){return None}
   let name=item.ok()?.file_name().into_string().ok()?;
   if doc_name(&name){found.push(name); if found.len()>MAX_DOCS{return None}}
 }
 found.sort();
 if found!=documents.iter().map(|(n,_)|n.clone()).collect::<Vec<_>>(){return None}
 let mut texts=Vec::new();let mut receipts=Vec::new();let mut stamps=Vec::new();
 for (name,size) in documents{
   if *size>DOC_BYTES as u64||!budget(*size as usize){return None}
   let stamp=dir.regular_stamp(name).ok()?;
   if stamp["identity"]["volume_id"]!=root_id["volume_id"]||stamp["size"].as_u64()!=Some(*size){return None}
   let (bytes,_,_)=dir.read_witnessed(name,&stamp,DOC_BYTES).ok()?;
   receipts.push(json!({"name":name,"stamp":stamp,"sha256":format!("{:x}",Sha256::digest(&bytes))}));
   stamps.push(stamp);texts.push(String::from_utf8(bytes).ok()?);
 }
 let names=entries.keys().map(String::as_str).collect::<Vec<_>>();
 let same_docs=||documents.iter().zip(&stamps).all(|((n,_),s)|dir.regular_stamp(n).ok().as_ref()==Some(s))
    &&dir.stable_stamp().ok().as_ref()==Some(&before);
 let selected=choose(&texts,&names);
 if !same_docs()||!check_root(Dir::chain(root).ok()?.last()?)||Dir::chain(&target).ok()?.last()?.identity().as_ref()!=Some(dir_id)||!budget(0){return None}
 let Some((document,entry))=selected else{return Some(Outcome::NotConfirmed)};
 if document>=documents.len()||!entries.contains_key(&entry)||!budget(PE_BYTES_CHECKED as usize){return None}
 let entry_stamp=dir.regular_stamp(&entry).ok()?;
 let size=*entries.get(&entry)?;
 if entry_stamp["size"].as_u64()!=Some(size)||entry_stamp["identity"]["volume_id"]!=root_id["volume_id"]{return None}
 let mut file=dir.regular(&entry).ok()?;
 if stable_stamp(&file,false).ok().as_ref()!=Some(&entry_stamp){return None}
 let header=pe(&mut file,size);
 if stable_stamp(&file,false).ok().as_ref()!=Some(&entry_stamp)||dir.regular_stamp(&entry).ok().as_ref()!=Some(&entry_stamp)||
    !same_docs()||!check_root(Dir::chain(root).ok()?.last()?)||
    Dir::chain(&target).ok()?.last()?.identity().as_ref()!=Some(dir_id)||!budget(0){return None}
 let Some(header)=header else{return Some(Outcome::NotConfirmed)};
 Some(Outcome::Positive(json!({"fact":"portable_official","publisher_authenticated":false,"execution_verified":false,
     "directory_identity":dir_id,"directory_stamp":before,"volume_instance":instance,"document":documents[document].0,
     "documents":receipts,"entry":{"basename":entry,"stamp":entry_stamp,"pe":header}})))
}

//! Internal comparison key only; native paths never sent over a transport.
use std::path::{Path,Component};
pub(crate) fn canonical(p:&Path)->Option<String>{
   if !p.is_absolute(){return None}
   let mut result=String::new();
   for c in p.components(){
     match c{
       Component::Prefix(r)=>{
          let std::path::Prefix::Disk(d)=r.kind()else{return None};
          result.push((d as char).to_ascii_uppercase());result.push(':');
       },
       Component::RootDir=>{if !result.ends_with('/'){result.push('/');}},
       Component::Normal(n)=>{
          let n=n.to_str()?;
          if !super::safe_component(n){return None}
          if !result.ends_with('/'){result.push('/');}
          result.push_str(n);
       },
       _=>return None,
     }
   }
   if result.is_empty(){None}else{Some(result)}
}

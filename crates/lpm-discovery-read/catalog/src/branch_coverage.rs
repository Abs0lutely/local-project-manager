//! Path-local partial discovery: issued scan rows use normalized '/' relative paths.
//! These indexes never turn an unread subtree, or a missing record, into negative knowledge.
use serde_json::Value;
use std::collections::BTreeSet;
#[derive(Default)]
pub(super) struct Index<'a>{
    done:BTreeSet<&'a str>, unresolved:BTreeSet<&'a str>,
    excluded:BTreeSet<&'a str>, cancel:bool,
}
impl<'a> Index<'a>{
 pub fn new(rows:&'a[Value])->Self{
    let mut i=Self::default();
    for row in rows {
        let Some(p)=row["path"].as_str()else{continue};
        match row["status"].as_str(){
            Some("completed")=>{i.done.insert(p);},
            Some("failed"|"offline"|"partial"|"depth_limited"|"skipped")=>{i.unresolved.insert(p);},
            Some("excluded")=>{i.excluded.insert(p);},
            Some("canceled")=>{i.cancel=true;},
            _=>{},
        }
    }i
 }
 pub fn can_inspect_root(&self)->bool{
     self.done.contains(".")&&!self.unresolved.contains(".")&&!self.excluded.contains(".")&&!self.cancel
 }
 pub fn safe_branch(&self,p:&str)->bool{
     if !self.can_inspect_root()||p=="."{return false}
     let prefix=format!("{p}/");
     if self.unresolved.range(prefix.as_str()..).next().is_some_and(|v|v.starts_with(&prefix)){return false}
     let mut cursor=p;
     loop{
        if self.unresolved.contains(cursor)||self.excluded.contains(cursor){return false}
        let Some((parent,_))=cursor.rsplit_once('/') else{break};
        cursor=parent;
     }
     self.done.contains(p)||p.rsplit_once('/').is_some_and(|(parent,_)|self.done.contains(parent))
 }
 /// Both point endpoints need a completed parent/own traversal. The root
 /// itself can be a valid endpoint on a resolved snapshot, not when one of
 /// its descendant branches is inaccessible.
 pub fn safe_relation_endpoint(&self,p:&str)->bool{
     if !self.can_inspect_root(){return false}
     if p=="."{return self.unresolved.is_empty()}
     let prefix=format!("{p}/");
     if self.unresolved.range(prefix.as_str()..).next().is_some_and(|v|v.starts_with(&prefix)){return false}
     let mut cursor=p;
     loop{
        if self.unresolved.contains(cursor)||self.excluded.contains(cursor){return false}
        let Some((parent,_))=cursor.rsplit_once('/') else{break};
        cursor=parent;
     }
     self.done.contains(p)||self.done.contains(p.rsplit_once('/').map_or(".",|(p,_)|p))
 }

}

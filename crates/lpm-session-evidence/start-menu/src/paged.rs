//! One read-only menu crawl per collection session. Native cursors are kept in
//! memory, never serialized. A page is work, not a renewed enumeration of old
//! pages. Completion depends on draining both queues and no integrity failures.
use super::*;
#[cfg(any(windows,test))]
use std::{collections::VecDeque,path::Path};

#[derive(Clone,Copy,Debug)]
pub struct Limits{
    pub page_items:usize,pub max_items:usize,pub max_dirs:usize,pub max_depth:usize,pub max_pages:usize,pub max_ms:u64,
}
impl Default for Limits{
    fn default()->Self{Self{page_items:256,max_items:40_960,max_dirs:1_024,max_depth:8,max_pages:256,max_ms:15_000}}
}
impl Limits{
    pub(crate) fn bounded(self)->Option<Self>{
        ((1..=1024).contains(&self.page_items)&&(1..=100_000).contains(&self.max_items)&&(1..=4096).contains(&self.max_dirs)
           && self.max_depth<=12&&(1..=1024).contains(&self.max_pages)&&(1..=30_000).contains(&self.max_ms)).then_some(self)
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Stats{
    pub pages:usize,pub open_attempts:usize,pub items:usize,pub repeated_dirs:usize,pub pending_dirs:usize,pub done:bool,pub canceled:bool,
}
impl Stats{fn new()->Self{Self{pages:0,open_attempts:0,items:0,repeated_dirs:0,pending_dirs:0,done:false,canceled:false}}}
pub struct ResultData{pub output:Output,pub stats:Stats}
pub(crate) fn empty(reason:&'static str,complete:bool)->ResultData{
    let mut output=Output::default();output.count(reason);output.coverage_complete=complete;
    let mut stats=Stats::new();stats.done=complete;ResultData{output,stats}
}

#[cfg(any(windows,test))]
pub(super) trait MenuStream{
    type Cursor;
    fn open(&mut self,dir:&Path)->Result<Self::Cursor,Issue>;
    /// A nonempty result for a node is charged exactly once. Native
    /// implementation rechecks the directory identity before consuming it.
    fn next(&mut self,current:&mut Self::Cursor)->Result<Option<Node>,Issue>;
    fn shortcut(&mut self,current:&mut Self::Cursor,p:&Path,allowed:&BTreeMap<String,KnownFile>)->Result<(String,String),Issue>;
}
#[cfg(any(windows,test))]
struct Cursor<C>{source:Source,depth:usize,native:C}
#[cfg(any(windows,test))]
pub(super) struct Crawl<C>{
    pending:VecDeque<(Source,PathBuf,usize)>, visited:BTreeSet<String>, current:Option<Cursor<C>>,
    allowed:BTreeMap<String,KnownFile>, pub(super) result:ResultData,limits:Limits,
}
#[cfg(any(windows,test))]
impl<C> Crawl<C>{
    pub(super) fn new(roots:Vec<(Source,PathBuf)>,files:&[KnownFile],limits:Limits)->Self{
        let mut allowed=BTreeMap::new();let mut collisions=BTreeSet::new();
        for f in files {
            if let Some(k)=key(&f.path).filter(|k|k.ends_with(".exe")&&!maintenance(&f.path)){
                if let Some(prev)=allowed.insert(k.clone(),f.clone()) {
                    if prev.file_id!=f.file_id||prev.volume_id!=f.volume_id{collisions.insert(k);}
                }
            }
        }
        for p in collisions{allowed.remove(&p);}
        let pending=if allowed.is_empty(){VecDeque::new()}else{roots.into_iter().map(|(s,p)|(s,p,0usize)).collect()};
        let mut output=Output::default();output.coverage_complete=true;
        if allowed.is_empty(){output.count("menu_no_selected_executables");}
        Self{pending,visited:BTreeSet::new(),current:None,allowed,result:ResultData{output,stats:Stats::new()},limits}
    }
    pub(super) fn page(&mut self,backend:&mut impl MenuStream<Cursor=C>,stop:&mut impl FnMut()->bool){
        if self.result.stats.done{return;}
        if self.result.stats.pages>=self.limits.max_pages {
            self.end("menu_page_limit",false);return;
        }
        self.result.stats.pages+=1;
        let mut steps=0;
        while steps<self.limits.page_items {
            if stop(){self.end("menu_cancel_or_time_limit",true);break;}
            if self.current.is_none(){
                let Some((source,p,depth))=self.pending.pop_front()else{self.result.stats.done=true;break;};
                steps+=1;
                let Some(pkey)=key(&p)else{self.result.output.incomplete("menu_path_refused");continue};
                if !self.visited.insert(pkey){self.result.stats.repeated_dirs+=1;continue;}
                if self.result.stats.open_attempts>=self.limits.max_dirs{self.pending.push_front((source,p,depth));self.end("menu_directory_limit",false);break;}
                self.result.stats.open_attempts+=1;
                match backend.open(&p){
                    Ok(native)=>self.current=Some(Cursor{source,depth,native}),
                    Err(_)=>self.result.output.incomplete("menu_directory_unverified"),
                }
                continue;
            }
            let current=self.current.as_mut().expect("checked");steps+=1;
            if self.result.stats.items>=self.limits.max_items{self.end("menu_item_limit",false);break;}
            let n=match backend.next(&mut current.native){
                Ok(Some(n))=>n,Ok(None)=>{self.current=None;continue},
                Err(_)=>{self.result.output.incomplete("menu_directory_changed_or_unreadable");self.current=None;continue},
            };
            self.result.stats.items+=1;
            match n.kind{
                Kind::Directory=>{
                    if current.depth<self.limits.max_depth&&self.pending.len()<self.limits.max_dirs{
                        self.pending.push_back((current.source,n.path,current.depth+1));
                    }else{self.result.output.incomplete("menu_depth_or_queue_limit");}
                },
                Kind::Link=>{
                    self.result.output.count("menu_shortcut_observed");
                    if maintenance(&n.path){self.result.output.count("menu_maintenance_name");continue;}
                    match backend.shortcut(&mut current.native,&n.path,&self.allowed){
                        Ok(id)=>{self.result.output.by_file.entry(id).or_default().insert(current.source);self.result.output.count("menu_same_identity_shortcut");},
                        Err(Issue::NotInScope)=>self.result.output.count("menu_target_not_in_selected_files"),
                        Err(Issue::ArgumentsOrWorkingDirectory)=>self.result.output.count("menu_custom_launch_context_withheld"),
                        Err(Issue::TargetChanged)=>self.result.output.incomplete("menu_target_identity_changed"),
                        Err(_)=>self.result.output.count("menu_shortcut_not_static_safe"),
                    }
                },Kind::Other=>{}
            }
        }
        self.result.stats.pending_dirs=self.pending.len()+usize::from(self.current.is_some());
    }
    fn end(&mut self,reason:&'static str,canceled:bool){
        self.result.output.incomplete(reason);
        self.result.stats.pending_dirs=self.pending.len()+usize::from(self.current.is_some());
        self.result.stats.canceled=canceled;self.result.stats.done=true;
    }
}
#[cfg(test)]
#[path="paged_tests.rs"]
mod tests;

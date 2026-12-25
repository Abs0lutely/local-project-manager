//! Production checkpointable scanner. Checkpoints contain only a bounded
//! directory manifest, safe observation metadata, and input signatures (never
//! document or executable bodies). No candidate generation or baseline here.
use super::*;
use serde_json::Value as V;
use sha2::{Digest,Sha256};
use std::{collections::VecDeque,time::{Duration,Instant}};

const FORMAT:&str="pandian.chunked.v54";
const MAX_ROOT_OBJECTS:usize=50_000;
const MAX_ROOT_DIRECTORIES:usize=20_000;
const MAX_SHARD_BYTES:usize=4*1024*1024;
const MAX_RECEIVED_BYTES:usize=96*1024*1024;
const MAX_CURSOR_BYTES:usize=12*1024*1024;
const ASSEMBLY_TIME:Duration=Duration::from_secs(120);
const ASSEMBLY_DEPENDENCY_BYTES:usize=64*1024*1024;

pub struct Spec<'a>{
    pub generation:&'a str,pub root:&'a Path,pub volume:&'a str,pub expected_root:&'a V,pub depth:u8,
    pub excludes:&'a BTreeSet<String>,pub protected:&'a[(PathBuf,Option<String>,V)],pub rule_hash:&'a str,
}
#[derive(Clone,Copy,Debug)]
pub struct Limits{
    pub segment_entries:usize,pub directory_entries:usize,pub max_operations:usize,pub soft_time:Duration,
}
impl Default for Limits{
    fn default()->Self{Self{segment_entries:4000,directory_entries:4000,max_operations:64,soft_time:Duration::from_secs(5)}}
}
pub struct Progress{pub cursor:V,pub completed:Vec<V>,pub attempted_entries:usize,pub status:&'static str}
fn invalid(reason:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,reason)}
fn token(s:&str)->bool{!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn hex(s:&str,n:usize)->bool{s.len()==n&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
fn rel(p:&str)->bool{p=="."||p.len()<=4096&&p.split('/').count()<=33&&relative(p)}
fn direct(base:&str,p:&str)->bool{rel(p)&&p!=base&&p!="."&&parent(p)==base}
fn rel_under(p:&Path,root:&Path)->Option<String>{
    let sub=p.strip_prefix(root).ok()?;
    let parts=sub.components().map(|c|match c{Component::Normal(n)=>n.to_str().filter(|x|pathish(x)),_=>None}).collect::<Option<Vec<_>>>()?;
    let r=parts.join("/");
    (!r.is_empty()&&rel(&r)).then_some(r)
}
fn digest(v:&V)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn identity(v:&V,volume:&str)->bool{
    v.as_object().is_some_and(|o|o.len()==2)&&v["volume_id"]==volume&&
      v["file_id"].as_str().is_some_and(|s|token(s)&&!s.bytes().all(|b|b==b'0'))
}
struct Anchors{
    dirs:Vec<Dir>,_protected:Vec<Vec<Dir>>,ids:Vec<V>,skip:BTreeSet<String>,protected_paths:BTreeSet<String>,plan:String,instance:String,
}
impl Anchors{
    fn make(s:&Spec<'_>)->io::Result<Self>{
        if !token(s.generation)||!token(s.volume)||!hex(s.rule_hash,64)||s.depth>32||!clean_absolute(s.root)
           || !identity(s.expected_root,s.volume)||s.excludes.len()>4096||s.protected.len()>256||
           s.excludes.iter().any(|p|!rel(p)||p=="."){return Err(invalid("invalid_chunk_plan"))}
        let dirs=Dir::chain(s.root)?;
        let root=dirs.last().ok_or_else(||invalid("root_unavailable"))?;
        if !root.simulation_local(){return Err(invalid("native_volume_instance_unavailable"))}
        let actual=root.identity().ok_or_else(||invalid("native_root_identity_unavailable"))?;
        if actual["volume_id"]!=s.expected_root["volume_id"]{return Err(invalid("volume_or_root_identity_changed"))}
        if &actual!=s.expected_root{return Err(invalid("root_identity_changed"))}
        let instance=root.volume_instance().ok_or_else(||invalid("native_volume_instance_unavailable"))?;
        let mut held=Vec::new();let mut ids=Vec::new();let mut skip=s.excludes.clone();let mut protected_paths=BTreeSet::new();
        for (p,r,expected) in s.protected{
            let chain=Dir::chain(p)?;
            let id=chain.last().and_then(Dir::identity).ok_or_else(||invalid("protected_scope_unavailable"))?;
            if &id!=expected||dirs.iter().any(|d|d.identity().as_ref()==Some(&id)){return Err(invalid("protected_scope_changed"))}
            let observed_relative=rel_under(p,s.root);
            if observed_relative.as_ref()!=r.as_ref()||path_inside(p,s.root)&&r.is_none(){return Err(invalid("protected_scope_relative_mismatch"))}
            if let Some(r)=r{skip.insert(r.to_owned());protected_paths.insert(r.to_owned());}
            ids.push(id);held.push(chain);
        }
        let plan=digest(&json!({"format":FORMAT,"generation":s.generation,"root":s.root,"root_identity":s.expected_root,
            "native_volume":instance,"depth":s.depth,"excludes":s.excludes,"protected":s.protected,"rule_hash":s.rule_hash}));
        Ok(Self{dirs,_protected:held,ids,skip,protected_paths,plan,instance})
    }
    fn leaf(&self)->&Dir{self.dirs.last().expect("verified pinned root")}
    fn still_local_volume(&self)->bool{self.leaf().volume_instance().as_ref()==Some(&self.instance)}
    fn open(&self,path:&str,volume:&str)->io::Result<Vec<Dir>>{
        if !rel(path)||!self.still_local_volume(){return Err(invalid("invalid_relative_checkpoint_or_volume"))}
        let mut held=Vec::new();
        if path!="."{
            let mut prefix=".".to_owned();
            for name in path.split('/'){
                prefix=join(&prefix,name);
                if path_in_filter(&self.skip,&prefix){return Err(invalid("checkpoint_enters_excluded_scope"))}
                let child=held.last().unwrap_or_else(||self.leaf()).child(name)?;
                let id=child.identity().ok_or_else(||invalid("unverifiable_child_identity"))?;
                if !identity(&id,volume)||self.ids.contains(&id){return Err(invalid("child_crosses_physical_scope"))}
                #[cfg(target_os="linux")]
                if child.mount_id()!=self.leaf().mount_id(){return Err(invalid("child_crosses_physical_scope"))}
                held.push(child);
            }
        }
        Ok(held)
    }
    fn config(&self,s:&Spec<'_>)->Config{
        Config{root:s.root.into(),stage:s.root.into(),depth:s.depth,exclude:self.skip.clone(),cancel_file:None}
    }
}
struct Cursor{
    pending:VecDeque<(String,V)>,done:BTreeMap<String,String>,gaps:BTreeMap<String,String>,
    enumerated:usize,recorded:usize,shard_bytes:usize,
}
fn initial(s:&Spec<'_>)->Cursor{
    Cursor{pending:VecDeque::from([(".".into(),s.expected_root.clone())]),done:BTreeMap::new(),gaps:BTreeMap::new(),enumerated:0,recorded:0,shard_bytes:0}
}
fn encode(a:&Anchors,c:&Cursor)->V{
    json!({"format":FORMAT,"plan":a.plan,"pending":c.pending,"done":c.done,"gaps":c.gaps,
        "entries_enumerated":c.enumerated,"recorded_objects":c.recorded,"shard_bytes":c.shard_bytes})
}
fn decode(a:&Anchors,v:&V,volume:&str)->io::Result<Cursor>{
    if v["format"]!=FORMAT||v["plan"]!=a.plan||v.to_string().len()>MAX_CURSOR_BYTES{return Err(invalid("checkpoint_plan_or_generation_changed"))}
    let pending:VecDeque<(String,V)>=serde_json::from_value(v["pending"].clone()).map_err(|_|invalid("checkpoint_invalid"))?;
    let done:BTreeMap<String,String>=serde_json::from_value(v["done"].clone()).map_err(|_|invalid("checkpoint_invalid"))?;
    let gaps:BTreeMap<String,String>=serde_json::from_value(v["gaps"].clone()).map_err(|_|invalid("checkpoint_invalid"))?;
    let enumerated=v["entries_enumerated"].as_u64().filter(|n|*n<=500_000).ok_or_else(||invalid("checkpoint_budget"))? as usize;
    let recorded=v["recorded_objects"].as_u64().filter(|n|*n<=MAX_ROOT_OBJECTS as u64).ok_or_else(||invalid("checkpoint_budget"))? as usize;
    let shard_bytes=v["shard_bytes"].as_u64().filter(|n|*n<=MAX_RECEIVED_BYTES as u64)
       .ok_or_else(||invalid("checkpoint_shard_byte_limit"))? as usize;
    let mut unique=BTreeSet::new();
    if pending.len()+done.len()+gaps.len()>MAX_ROOT_DIRECTORIES
       ||pending.iter().any(|(p,id)|!rel(p)||!identity(id,volume)||!unique.insert(p))
       ||done.iter().any(|(p,h)|!rel(p)||!hex(h,64)||!unique.insert(p))
       ||gaps.iter().any(|(p,r)|!rel(p)||!token(r)||!unique.insert(p))
       ||!unique.iter().any(|p|p.as_str()=="."){
       return Err(invalid("checkpoint_invalid"));
    }
    Ok(Cursor{pending,done,gaps,enumerated,recorded,shard_bytes})
}
/// Reuse sealed ancestors and re-enumerate only parents of clipped children.
/// The caller must have just revalidated old checkpoints. All reused shards
/// are revalidated again before publishing. Policy admission is NOT bypassed.
pub fn open_deeper_frontier(s:&Spec<'_>, cursor:&V, shards:&[V], depth:u8)->io::Result<(V, Vec<V>,usize)>{
 if depth<=s.depth||depth>32{return Err(invalid("invalid_depth_extension"))}
 let old=Anchors::make(s)?; let mut c=decode(&old,cursor,s.volume)?;
 if !c.pending.is_empty()||!c.gaps.is_empty()||c.done.len()!=shards.len(){return Err(invalid("incomplete_frontier"))}
 let next_spec=Spec{depth,..*s};let new=Anchors::make(&next_spec)?;
 if new.instance!=old.instance{return Err(invalid("changed_volume"))}
 let mut keep=Vec::new();let mut remained=0usize;let mut paths=BTreeSet::new();
 c.shard_bytes=0;c.recorded=0;
 for part in shards{
    let path=part["directory"].as_str().filter(|p|rel(p)).ok_or_else(||invalid("bad_shard"))?;
    if !paths.insert(path)||part["plan"]!=old.plan||c.done.get(path)!=Some(&digest(part)){return Err(invalid("bad_shard_receipt"))}
    let cov=part["coverage"].as_array().ok_or_else(||invalid("invalid_coverage"))?;
    if cov.iter().any(|v|v["status"]=="depth_limited"&&v["reason"]=="configured_depth"){
       let id=part["stamp"]["identity"].clone();
       if !identity(&id,s.volume)||part["children"].as_array().is_none_or(|a|!a.is_empty()){return Err(invalid("unexpected_frontier"))}
       c.done.remove(path);c.pending.push_back((path.into(),id));remained+=1;
    }else{
       let mut q=part.clone();q["plan"]=json!(new.plan);
       c.done.insert(path.into(),digest(&q));c.shard_bytes+=q.to_string().len();c.recorded+=q["rows"].as_array().ok_or_else(||invalid("bad_rows"))?.len();
       keep.push(q);
    }
 }
 if remained==0{return Err(invalid("no_depth_frontier"))}
 Ok((encode(&new,&c),keep,remained))
}
/// Revoke a provably localized changed subtree, preserving only sealed shards
/// outside it. Full revalidation still gates publication.
pub fn reopen_changed_subtree(s:&Spec<'_>,cursor:&V,shards:&[V],failure:&V,cap:Duration,mut stop:impl FnMut()->bool)->io::Result<(V,Vec<V>,usize)>{
 let clock=Instant::now();
 let mut guard=||if stop()||clock.elapsed()>=cap.min(ASSEMBLY_TIME){Err(invalid("repair_interrupted_or_budget"))}else{Ok(())};
 guard()?;
 if failure["run"]["status"]!="limited"||failure["run"]["chunk_state"]!="gap"{return Err(invalid("repair_requires_observed_change"))}
 let d=&failure["run"]["chunk_revalidation"];
 let code=failure["run"]["chunk_reason"].as_str().ok_or_else(||invalid("repair_unattributed"))?;
 let cov=failure["coverage"].as_array().filter(|x|x.len()==1).ok_or_else(||invalid("repair_unattributed"))?;
 if cov[0]["status"]!="partial"||cov[0]["reason"]!=code{return Err(invalid("repair_unattributed"))}
 let location=cov[0]["path"].as_str().filter(|x|rel(x)).ok_or_else(||invalid("repair_invalid_path"))?;
 let why=d["reason"].as_str().ok_or_else(||invalid("repair_unattributed"))?;
 let target=match (d["subject"].as_str(),code,why){
  (Some("directory"),"directory_identity_or_timestamp_changed"|"directory_changed_after_assembly","write_time_changed"|"change_stamp_changed"|"multiple_stamp_fields_changed")=>location,
  (Some("file"),"file_identity_size_or_timestamp_changed"|"file_changed_during_assembly"|"file_changed_after_assembly","write_time_changed"|"change_stamp_changed"|"size_changed"|"attributes_changed"|"multiple_stamp_fields_changed")=>parent(location),
  (Some("file"),"file_dependency_bytes_changed","content_changed")=>parent(location),
  _=>return Err(invalid("repair_change_not_safely_localized"))};
 if target=="."||!rel(target){return Err(invalid("repair_root_or_scope_change"))}
 let a=Anchors::make(s)?;let mut c=decode(&a,cursor,s.volume)?;
 if !c.pending.is_empty()||!c.gaps.is_empty()||c.done.len()!=shards.len(){return Err(invalid("repair_incomplete_checkpoint"))}
 let mut indexed=BTreeMap::new();let mut bytes=0usize;let mut recorded=0usize;
 for v in shards{
  guard()?;
  let p=v["directory"].as_str().filter(|x|rel(x)).ok_or_else(||invalid("repair_bad_directory"))?;
  let len=v.to_string().len();bytes=bytes.saturating_add(len);recorded=recorded.saturating_add(v["rows"].as_array().ok_or_else(||invalid("repair_bad_rows"))?.len());
  if v["format"]!=FORMAT||v["plan"]!=a.plan||len>MAX_SHARD_BYTES||c.done.get(p)!=Some(&digest(v))||indexed.insert(p,v).is_some(){return Err(invalid("repair_bad_receipt"))}
 }
 if bytes!=c.shard_bytes||recorded!=c.recorded{return Err(invalid("repair_count_mismatch"))}
 let mut walk=VecDeque::from([(".".to_string(),s.expected_root.clone())]);let mut seen=BTreeSet::new();
 while let Some((p,id))=walk.pop_front(){
   guard()?;if !seen.insert(p.clone()){return Err(invalid("repair_duplicate_path"))}
   let v=indexed.get(p.as_str()).filter(|v|v["stamp"]["identity"]==id).ok_or_else(||invalid("repair_shard_disconnected"))?;
   let children:Vec<(String,V)>=serde_json::from_value(v["children"].clone()).map_err(|_|invalid("repair_bad_children"))?;
   if children.iter().any(|(k,id)|!direct(&p,k)||!identity(id,s.volume)||path_in_filter(&a.skip,k)){return Err(invalid("repair_scope_mismatch"))}
   walk.extend(children);
 }
 if seen.len()!=indexed.len(){return Err(invalid("repair_shard_disconnected"))}
 let old=indexed.get(target).ok_or_else(||invalid("repair_target_unrecorded"))?;
 let pp=parent(target);let old_parent=indexed.get(pp).ok_or_else(||invalid("repair_parent_unrecorded"))?;
 let parent_handle=a.open(pp,s.volume)?;let live_parent=parent_handle.last().unwrap_or_else(||a.leaf());
 if live_parent.stable_stamp().ok().as_ref()!=Some(&old_parent["stamp"]){return Err(invalid("repair_parent_changed"))}
 let handles=a.open(target,s.volume)?;let live=handles.last().ok_or_else(||invalid("repair_target_unverified"))?;
 let stamp=live.stable_stamp()?;let old_id=&old["stamp"]["identity"];
 if stamp["identity"]!=*old_id||stamp["mode"]!=old["stamp"]["mode"]{return Err(invalid("repair_target_identity_or_access_changed"))}
 let cfg=a.config(s);let mut probe=Walk{protected_dir_ids:a.ids.clone(),protected_paths:a.protected_paths.clone(),..Default::default()};
 #[cfg(target_os="linux")] {probe.simulation_mount=a.leaf().mount_id();}
 if admit_child(&mut probe,&cfg,live_parent,leaf(target),target).and_then(|d|d.identity()).as_ref()!=Some(old_id){return Err(invalid("repair_admission_changed"))}
 guard()?;
 if !a.still_local_volume()||live_parent.stable_stamp().ok().as_ref()!=Some(&old_parent["stamp"]){return Err(invalid("repair_scope_changed"))}
 let mut kept=Vec::new();let mut discarded=0;let prefix=format!("{target}/");
 c.recorded=0;c.shard_bytes=0;
 for v in shards{
   guard()?;
   let path=v["directory"].as_str().ok_or_else(||invalid("repair_bad_directory"))?;
   if path==target||path.starts_with(&prefix){c.done.remove(path);discarded+=1;}
   else{c.recorded+=v["rows"].as_array().ok_or_else(||invalid("repair_bad_rows"))?.len(); c.shard_bytes+=v.to_string().len();kept.push(v.clone());}
 }
 if discarded==0{return Err(invalid("repair_no_discarded_shards"))}
 c.pending.push_back((target.into(),old_id.clone()));guard()?;
 Ok((encode(&a,&c),kept,discarded))
}
/// Extend only directly observed denied directory boundaries after native
/// admission succeeds. Caller must revalidate the entire old manifest first.
/// Previously unread children have no old identity; no old decisions inherit.
pub fn retry_permission_children(s:&Spec<'_>,cursor:&V,shards:&[V],cap:Duration,mut stop:impl FnMut()->bool)->io::Result<(V,Vec<V>,usize)>{
 let clock=Instant::now(); let mut guard=||if stop()||clock.elapsed()>=cap.min(ASSEMBLY_TIME){Err(invalid("retry_stopped"))}else{Ok(())};
 guard()?;let a=Anchors::make(s)?;let mut c=decode(&a,cursor,s.volume)?;
 if !c.pending.is_empty()||!c.gaps.is_empty()||c.done.len()!=shards.len(){return Err(invalid("retry_checkpoint_incomplete"))}
 let mut out=Vec::new();let mut reopened=0usize;
 let mut seen=BTreeSet::new();let mut old_bytes=0usize;let mut new_bytes=0usize;
 for shard in shards{
   guard()?;
   let p=shard["directory"].as_str().filter(|p|rel(p)).ok_or_else(||invalid("retry_bad_path"))?;
   if shard["plan"]!=a.plan||c.done.get(p)!=Some(&digest(shard))||!seen.insert(p){return Err(invalid("retry_bad_receipt"))}
   old_bytes+=shard.to_string().len();let mut next=shard.clone();
   let retry=shard["retryable_permission_children"].as_array().ok_or_else(||invalid("retry_receipt_missing"))?;
   if !retry.is_empty(){
     let held=a.open(p,s.volume)?;let parent=held.last().unwrap_or_else(||a.leaf());
     if parent.stable_stamp().ok().as_ref()!=Some(&shard["stamp"]){return Err(invalid("retry_parent_changed"))}
     let mut remaining=Vec::new();let cfg=a.config(s);
     for path in retry{
       guard()?;let child=path.as_str().filter(|x|direct(p,x)&&!excluded(&cfg,x)).ok_or_else(||invalid("retry_boundary_bad_path"))?;
       if !shard["coverage"].as_array().is_some_and(|v|v.iter().filter(|x|x["path"]==child&&x["status"]=="failed"&&x["reason"]=="permission_denied").count()==1){return Err(invalid("retry_boundary_unverified"))}
       let mut walk=Walk{protected_dir_ids:a.ids.clone(),protected_paths:a.protected_paths.clone(),..Default::default()};
       #[cfg(target_os="linux")] {walk.simulation_mount=a.leaf().mount_id();}
       let Some(dir)=admit_child(&mut walk,&cfg,parent,leaf(child),child)else{remaining.push(path.clone());continue};
       // Re-open through Anchors to independently verify physical scope and no reparse traversal.
       let reopened_chain=a.open(child,s.volume)?;
       let id=dir.identity().filter(|x|identity(x,s.volume)).ok_or_else(||invalid("retry_identity_unavailable"))?;
       if reopened_chain.last().and_then(Dir::identity).as_ref()!=Some(&id)||c.done.contains_key(child)||c.pending.iter().any(|(p,_)|p==child){return Err(invalid("retry_identity_or_duplicate"))}
       if c.done.len()+c.pending.len()+1>MAX_ROOT_DIRECTORIES{return Err(invalid("retry_directory_limit"))}
       c.pending.push_back((child.into(),id.clone()));
       next["children"].as_array_mut().ok_or_else(||invalid("retry_children_bad"))?.push(json!([child,id]));
       next["coverage"].as_array_mut().ok_or_else(||invalid("retry_coverage_bad"))?.retain(|x|x["path"]!=child);
       reopened+=1;
     }
     next["retryable_permission_children"]=json!(remaining);
     if parent.stable_stamp().ok().as_ref()!=Some(&shard["stamp"]){return Err(invalid("retry_parent_changed"))}
   }
   let len=next.to_string().len();if len>MAX_SHARD_BYTES{return Err(invalid("retry_shard_limit"))}
   new_bytes+=len;c.done.insert(p.into(),digest(&next));out.push(next);
 }
 if old_bytes!=c.shard_bytes||new_bytes>MAX_RECEIVED_BYTES||!a.still_local_volume(){return Err(invalid("retry_scope_or_budget"))}
 c.shard_bytes=new_bytes;guard()?;Ok((encode(&a,&c),out,reopened))
}
pub fn begin(s:&Spec<'_>)->io::Result<V>{
    let a=Anchors::make(s)?;Ok(encode(&a,&initial(s)))
}
fn limits(l:Limits)->bool{
    (1..=20_000).contains(&l.segment_entries)&&(1..=20_000).contains(&l.directory_entries)
       &&(1..=4096).contains(&l.max_operations)&&l.soft_time>Duration::ZERO&&l.soft_time<=Duration::from_secs(30)
}
fn clean_coverage(path:&str,c:&V)->bool{
    c["path"].as_str().is_some_and(|x|x==path||direct(path,x))
        &&(matches!(c["status"].as_str(),Some("completed"|"excluded"|"depth_limited"|"skipped")) || c["status"]=="failed"&&c["reason"]=="permission_denied"&&c["path"].as_str().is_some_and(|x|direct(path,x)))
        &&c["reason"].as_str().is_some_and(token)
}
fn relevant_file(name:&str)->bool{
    docs(name)||flavor(name).is_some()||matches!(name,"RECORD"|"METADATA")||detect_role(name)==Some("startup_name_hint")&&[".bat",".cmd"].iter().any(|e|name.to_ascii_lowercase().ends_with(e))||matches!(name,"settings.json"|"go.work"|"training.toml"|"pyvenv.cfg"|"HEAD"|"config")
      ||[".bat",".cmd",".sh",".sln"].iter().any(|x|name.to_ascii_lowercase().ends_with(x))
}
fn is_archive(name:&str)->bool{
    let a=name.to_ascii_lowercase();[".zip",".rar",".7z"].iter().any(|p|a.ends_with(p))
}
/// Fingerprint bytes whose meaning can affect the observed classification.
/// Extra archival structure is parsed again during assembly as well.
fn relevant_digest(d:&Dir,name:&str,budget:&mut usize)->io::Result<Option<String>>{
    if !relevant_file(name)&&!is_archive(name){return Ok(None)}
    let bound=if is_archive(name){131_072}else{8192};
    let (start,cut)=d.read(name,bound)?;
    *budget=budget.checked_add(start.len()).ok_or_else(||invalid("checkpoint_dependency_budget"))?;
    if *budget>ASSEMBLY_DEPENDENCY_BYTES{return Err(invalid("checkpoint_dependency_budget"))}
    let mut hash=Sha256::new();hash.update((start.len() as u64).to_be_bytes());hash.update([cut as u8]);hash.update(start);
    if is_archive(name){
        // ZIP central directory is usually at the tail, not the beginning.
        let stamp=d.regular_stamp(name)?;let len=stamp["size"].as_u64().ok_or_else(||invalid("archive_size_unavailable"))?;
        let n=len.min(bound as u64) as usize;let tail=d.read_range(name,len-n as u64,n)?;
        *budget=budget.checked_add(tail.len()).ok_or_else(||invalid("checkpoint_dependency_budget"))?;
        if *budget>ASSEMBLY_DEPENDENCY_BYTES{return Err(invalid("checkpoint_dependency_budget"))}
        hash.update((tail.len() as u64).to_be_bytes());hash.update(tail);
    }
    Ok(Some(format!("{:x}",hash.finalize())))
}
enum Attempt{Done(V,Vec<(String,V)>,usize),Retry(usize),Gap(&'static str,usize),Canceled(usize)}
fn one(s:&Spec<'_>,a:&Anchors,p:&str,id:&V,l:Limits,remain:usize,clock:Instant,stop:&mut impl FnMut()->bool)->Attempt{
    let Ok(held)=a.open(p,s.volume)else{return Attempt::Gap("directory_no_longer_reopens",0)};
    let d=held.last().unwrap_or_else(||a.leaf());
    let Ok(stamp)=d.stable_stamp()else{return Attempt::Gap("directory_stamp_unavailable",0)};
    if &stamp["identity"]!=id{return Attempt::Gap("directory_identity_changed",0)}
    let mut w=Walk{checkpoint_metadata_only:true,protected_dir_ids:a.ids.clone(),protected_paths:a.protected_paths.clone(),..Default::default()};
    #[cfg(target_os="linux")] {w.simulation_mount=a.leaf().mount_id();}
    let c=a.config(s);
    let depth=if p=="."{0}else{p.split('/').count() as u8};
    let mut canceled=false;
    // Creating a directory checkpoint requires exhausting the iterator,
    // not merely having filled a page of names.
    let children=inspect_directory(&mut w,&c,d,p,depth,&mut |n|{
        canceled|=stop();canceled||n>=remain||n>=l.directory_entries||clock.elapsed()>=l.soft_time
    },&mut |_|{});
    let n=w.seen;
    if canceled{return Attempt::Canceled(n)}
    if w.canceled{
        if n>=l.directory_entries||n>=l.segment_entries{return Attempt::Gap("single_directory_exceeds_slice",n)}
        return Attempt::Retry(n)
    }
    if w.limited||!w.coverage.iter().any(|v|v["path"]==p&&v["status"]=="completed"){return Attempt::Gap("directory_enumeration_unverified",n)}
    let mut next=Vec::new();let mut retryable=Vec::new();
    // Only a permission failure opening a known child directory is retryable.
    for (name,path) in children{
        if stop(){return Attempt::Canceled(n)}
        if clock.elapsed()>=l.soft_time{return Attempt::Retry(n)}
        if let Some(child)=admit_child(&mut w,&c,d,&name,&path){
            let Some(id)=child.identity().filter(|i|identity(i,s.volume))else{return Attempt::Gap("child_identity_unverified",n)};
            next.push((path,id));
        }else if w.coverage.iter().any(|c|c["path"]==path&&c["status"]=="failed"&&c["reason"]=="permission_denied"){retryable.push(path);}
    }
    if w.coverage.iter().any(|c|!clean_coverage(p,c)||c["status"]=="failed"&&!c["path"].as_str().is_some_and(|x|retryable.iter().any(|y|y==x))){return Attempt::Gap("directory_contains_unreadable_entry",n)}
    let mut rows=Vec::new();let mut dependency_bytes=0;
    for (location,row) in &w.items{
        if stop(){return Attempt::Canceled(n)}
        if clock.elapsed()>=l.soft_time{return Attempt::Retry(n)}
        if row["kind"]=="file"&&direct(p,location){
            let Ok(file)=d.regular_stamp(leaf(location))else{return Attempt::Gap("file_stamp_unavailable",n)};
            if file["identity"]!=row["identity"]||!identity(&file["identity"],s.volume)||file["size"]!=row["size_bytes"]{
                return Attempt::Gap("file_changed_while_checkpointing",n)
            }
            let Ok(dep)=relevant_digest(d,leaf(location),&mut dependency_bytes)else{return Attempt::Gap("file_dependency_unverifiable",n)};
            if d.regular_stamp(leaf(location)).ok().as_ref()!=Some(&file){return Attempt::Gap("file_changed_while_checkpointing",n)}
            rows.push(json!({"path":location,"kind":"file","stamp":file,"dependency":dep}));
        }else if row["kind"]=="directory"&&(location==p||direct(p,location)){
            rows.push(json!({"path":location,"kind":"directory","identity":row["identity"],"signals":row["signals"]}));
        }else{return Attempt::Gap("invalid_observed_member",n)}
    }
    if d.stable_stamp().ok().as_ref()!=Some(&stamp){return Attempt::Gap("directory_changed_while_checkpointing",n)}
    let shard=json!({"format":FORMAT,"plan":a.plan,"directory":p,"stamp":stamp,"rows":rows,"children":next,"coverage":w.coverage,"retryable_permission_children":retryable,"enumerated":n});
    if shard.to_string().len()>MAX_SHARD_BYTES{return Attempt::Gap("single_directory_checkpoint_byte_limit",n)}
    Attempt::Done(shard,next,n)
}
pub fn step(s:&Spec<'_>,cursor:&V,l:Limits,mut stop:impl FnMut()->bool)->io::Result<Progress>{
    if !limits(l){return Err(invalid("invalid_chunk_limits"))}
    let a=Anchors::make(s)?;let mut c=decode(&a,cursor,s.volume)?;
    let mut completed=Vec::new();let mut used=0usize;let mut status="paused";let clock=Instant::now();
    for _ in 0..l.max_operations{
        if stop(){status="canceled";break}
        if used>=l.segment_entries||clock.elapsed()>=l.soft_time{break}
        let Some((p,id))=c.pending.pop_front()else{break};
        let attempt=one(s,&a,&p,&id,l,l.segment_entries-used,clock,&mut stop);
        let n=match attempt {
            Attempt::Done(shard,frontier,n)=>{
                let count=shard["rows"].as_array().map_or(0,Vec::len);
                let shard_size=shard.to_string().len();
                if c.shard_bytes.saturating_add(shard_size)>MAX_RECEIVED_BYTES{
                    c.gaps.insert(p,"chunk_scope_checkpoint_byte_limit".into());used+=n;break
                }
                if c.done.len()+c.gaps.len()+c.pending.len()+frontier.len()+1>MAX_ROOT_DIRECTORIES
                  || c.recorded.saturating_add(count)>MAX_ROOT_OBJECTS{
                    c.gaps.insert(p,"chunk_scope_object_or_directory_limit".into());used+=n;break
                }
                let existing=c.pending.iter().map(|(p,_)|p.as_str()).collect::<BTreeSet<_>>();
                if frontier.iter().any(|(p,_)|existing.contains(p.as_str())||c.done.contains_key(p)||c.gaps.contains_key(p)){
                    return Err(invalid("duplicate_checkpoint_frontier"))
                }
                c.pending.extend(frontier);c.shard_bytes+=shard_size;c.recorded+=count;c.done.insert(p,digest(&shard));completed.push(shard);n
            },
            Attempt::Gap(reason,n)=>{c.gaps.insert(p,reason.into());n},
            Attempt::Retry(n)=>{
                if used==0 {c.gaps.insert(p,"single_directory_exceeds_slice".into());}
                else{c.pending.push_front((p,id));}
                used+=n;break
            },
            Attempt::Canceled(n)=>{c.pending.push_front((p,id));used+=n;status="canceled";break},
        };
        used=used.saturating_add(n);
    }
    c.enumerated=c.enumerated.saturating_add(used);
    if status!="canceled"&&c.pending.is_empty(){status=if c.gaps.is_empty(){"ready_to_assemble"}else{"gap"};}
    if !a.still_local_volume(){return Err(invalid("volume_instance_changed_during_step"))}
    let cursor=encode(&a,&c);
    if cursor.to_string().len()>MAX_CURSOR_BYTES{return Err(invalid("checkpoint_cursor_byte_limit"))}
    Ok(Progress{cursor,completed,attempted_entries:used,status})
}

fn gap(c:&Cursor,p:&str,reason:&str,verified:usize,checked:usize)->V{
    json!({"schema_version":"1.0","run":{"status":"limited","incomplete":true,
        "provider":"filesystem_only","baseline_written":false,"entries_enumerated":c.enumerated,
        "chunk_revalidated_directories":verified,"chunk_assembly_file_checks":checked,
        "chunk_state":"gap","chunk_reason":reason,"chunk_recorded_objects":c.recorded,
        "chunk_revalidation":{"reason":"unknown","subject":"checkpoint","phase":"checkpoint","complete":false}},
        "observations":[],"coverage":[{"path":p,"status":"partial","reason":reason}]})
}
fn scan_dependency_guard(w:&Walk,name:&str)->bool{
    (!(docs(name)||name=="CMakeLists.txt"||name=="package.json")||w.text_bytes<MAX_TEXT_TOTAL.saturating_sub(DOC))
         &&(!is_archive(name)||w.archive_reads<128)
         &&(name!="settings.json"||w.connections.len()<8192)
}
// This whitelist accepts static errors produced here and well-defined OS
// error categories only. Never copy the message, code number or an object.
fn io_reason(e:&io::Error)->&'static str{
    if e.raw_os_error().is_none(){
        return match e.get_ref().map(|v|v.to_string()).as_deref(){
            Some("pinned_link_or_reparse")=>"link_or_reparse",
            Some("pinned_wrong_object_type")=>"wrong_object_type",
            Some("checkpoint_dependency_budget")=>"validation_budget_exhausted",
            Some("root_identity_changed")=>"identity_changed",
            Some("volume_or_root_identity_changed"|"protected_scope_changed"|"protected_scope_relative_mismatch"|
                 "invalid_relative_checkpoint_or_volume"|"checkpoint_enters_excluded_scope"|"child_crosses_physical_scope")=>"volume_or_scope_changed",
            _=>match e.kind(){io::ErrorKind::NotConnected=>"device_unavailable",_=>"unknown"}
        }
    }
    #[cfg(windows)]
    match e.raw_os_error(){Some(21|55|1112|1167)=>return "device_unavailable",Some(267)=>return "wrong_object_type",_=>{}}
    #[cfg(target_os="linux")]
    match e.raw_os_error(){Some(libc::ELOOP)=>return "link_or_reparse",
        Some(libc::ENODEV|libc::ENXIO)=>return "device_unavailable",_=>{}}
    match e.kind(){
        io::ErrorKind::NotFound=>"missing",
        io::ErrorKind::PermissionDenied=>"permission_denied",
        io::ErrorKind::NotConnected=>"device_unavailable",
        _=>"read_or_metadata_unavailable",
    }
}
fn compare_stamp(expected:&V,observed:io::Result<V>)->Option<&'static str>{
    let observed=match observed{Ok(v)=>v,Err(e)=>return Some(io_reason(&e))};
    if &observed==expected{return None}
    for key in ["identity","modified","changed","size","mode"]{
        if expected[key].is_null()||observed[key].is_null(){return Some("unknown")}
    }
    if expected["identity"]!=observed["identity"]{return Some("identity_changed")}
    let differences=[("modified","write_time_changed"),("changed","change_stamp_changed"),
        ("size","size_changed"),("mode","attributes_changed")];
    let mut values=differences.iter().filter(|(key,_)|expected[*key]!=observed[*key]).map(|(_,code)|*code);
    let first=values.next().unwrap_or("unknown");
    Some(if values.next().is_some(){"multiple_stamp_fields_changed"}else{first})
}
fn detail(mut v:V,subject:&str,phase:&str,reason:&str)->V{
    v["run"]["chunk_revalidation"]=json!({"reason":reason,"subject":subject,"phase":phase,"complete":false});
    v
}
/// Revalidate same-generation manifests without recursive enumeration or
/// new children. Stop is cooperative; the current OS metadata call may block.
pub fn assemble(s:&Spec<'_>,cursor:&V,completed:&[V],stop:impl FnMut()->bool)->io::Result<V>{
    assemble_with_budget(s,cursor,completed,ASSEMBLY_TIME,stop)
}
/// The time budget applies to this call independently, including checkpoint verification.
pub fn assemble_with_budget(s:&Spec<'_>,cursor:&V,completed:&[V],max_time:Duration,mut stop:impl FnMut()->bool)->io::Result<V>{
    let clock=Instant::now();
    let cap=max_time.min(ASSEMBLY_TIME);
    let mut halt=|| if stop(){Some("interrupted")} else if clock.elapsed()>=cap{Some("validation_budget_exhausted")} else {None};
    macro_rules! stop_gap {($c:expr,$p:expr,$verified:expr,$checked:expr,$phase:expr)=>{
        if let Some(reason)=halt(){return Ok(detail(gap($c,$p,"assembly_stop_or_budget",$verified,$checked),"scan",$phase,reason))}
    }}
    let empty=initial(s);
    stop_gap!(&empty,".",0,0,"anchor");
    let a=match Anchors::make(s){Ok(a)=>a,Err(e)=>return Ok(detail(gap(&empty,".","directory_no_longer_reopens",0,0),"root","anchor",io_reason(&e)))};
    let c=match decode(&a,cursor,s.volume){Ok(c)=>c,Err(_)=>return Ok(detail(gap(&empty,".","checkpoint_shard_set_incomplete",0,0),"checkpoint","checkpoint","checkpoint_incomplete"))};
    if let Some((p,reason))=c.gaps.iter().next(){return Ok(detail(gap(&c,p,reason,0,0),"checkpoint","checkpoint","checkpoint_incomplete"))}
    if !c.pending.is_empty(){return Ok(detail(gap(&c,".","checkpoint_frontier_incomplete",0,0),"checkpoint","checkpoint","checkpoint_incomplete"))}
    if completed.len()!=c.done.len()||completed.len()>MAX_ROOT_DIRECTORIES{return Ok(detail(gap(&c,".","checkpoint_shard_set_incomplete",0,0),"checkpoint","checkpoint","checkpoint_incomplete"))}
    let mut indexed=BTreeMap::new();let mut bytes=0usize;
    for shard in completed{
        stop_gap!(&c,".",0,0,"checkpoint");
        let Some(p)=shard["directory"].as_str().filter(|p|rel(p))else{return Err(invalid("invalid_shard_directory"))};
        let size=shard.to_string().len();
        bytes=bytes.saturating_add(size);
        if size>MAX_SHARD_BYTES||bytes>MAX_RECEIVED_BYTES{return Ok(detail(gap(&c,p,"checkpoint_shard_byte_limit",0,0),"checkpoint","checkpoint","validation_budget_exhausted"))}
        if shard["format"]!=FORMAT||shard["plan"]!=a.plan||c.done.get(p)!=Some(&digest(shard))||indexed.insert(p,shard).is_some(){
            return Ok(detail(gap(&c,p,"checkpoint_shard_receipt_mismatch",0,0),"checkpoint","checkpoint","checkpoint_incomplete"))
        }
    }
    if bytes!=c.shard_bytes{return Ok(detail(gap(&c,".","checkpoint_shard_byte_count_mismatch",0,0),"checkpoint","checkpoint","checkpoint_incomplete"))}
    let mut verified=0;let mut checked=0;let mut dependency_bytes=0usize;
    let mut live=VecDeque::from([(".".to_owned(),s.expected_root.clone())]);
    let mut touched=BTreeSet::<String>::new();
    let mut w=Walk{protected_dir_ids:a.ids.clone(),protected_paths:a.protected_paths.clone(),..Default::default()};
    #[cfg(target_os="linux")] {w.simulation_mount=a.leaf().mount_id();}
    let mut cfg=a.config(s);
    while let Some((p,expected))=live.pop_front(){
        stop_gap!(&c,&p,verified,checked,"metadata");
        if !touched.insert(p.clone()){return Ok(gap(&c,&p,"duplicate_shard_path",verified,checked))}
        let Some(shard)=indexed.get(p.as_str())else{return Ok(gap(&c,&p,"unobserved_child_shard",verified,checked))};
        let held=match a.open(&p,s.volume){Ok(v)=>v,Err(e)=>return Ok(detail(gap(&c,&p,"directory_no_longer_reopens",verified,checked),"directory","reopen",io_reason(&e)))};
        let d=held.last().unwrap_or_else(||a.leaf());
        let expected_stamp=&shard["stamp"];
        if let Some(reason)=if expected_stamp["identity"]!=expected{Some("unknown")}else{compare_stamp(expected_stamp,d.stable_stamp())}{
            return Ok(detail(gap(&c,&p,"directory_identity_or_timestamp_changed",verified,checked),"directory","reopen",reason))
        }
        let Some(rows)=shard["rows"].as_array()else{return Ok(gap(&c,&p,"invalid_shard_observations",verified,checked))};
        if rows.len()>20_001||w.items.len().saturating_add(rows.len())>MAX_ROOT_OBJECTS{
            return Ok(detail(gap(&c,&p,"assembly_observation_limit",verified,checked),"scan","metadata","validation_budget_exhausted"))
        }
        let Some(cov)=shard["coverage"].as_array()else{return Ok(gap(&c,&p,"invalid_shard_coverage",verified,checked))};
        let children:Vec<(String,V)>=serde_json::from_value(shard["children"].clone()).map_err(|_|invalid("invalid_shard_frontier"))?;
        if children.len()>20_000||children.iter().any(|(child,id)|!direct(&p,child)||!identity(id,s.volume)||excluded(&cfg,child)){
            return Ok(gap(&c,&p,"invalid_shard_frontier",verified,checked))
        }
        // A previously excluded generated subtree might become independently
        // maintained without changing this parent's mtime. Recheck the exact
        // recorded policy target, without listing that subtree.
        for member in cov.iter().filter(|v|v["reason"]=="dependency_or_build_boundary"){
            stop_gap!(&c,&p,verified,checked,"metadata");
            let loc=member["path"].as_str().filter(|x|direct(&p,x)).ok_or_else(||invalid("invalid_checkpoint_policy_path"))?;
            let mut probe=Walk{protected_dir_ids:a.ids.clone(),..Default::default()};
            #[cfg(target_os="linux")] {probe.simulation_mount=a.leaf().mount_id();}
            if admit_child(&mut probe,&cfg,d,leaf(loc),loc).is_some()
               ||!probe.coverage.iter().any(|x|x["path"]==loc&&x["reason"]=="dependency_or_build_boundary"){
                 return Ok(gap(&c,loc,"observed_child_policy_changed",verified,checked));
            }
            let old=rows.iter().find(|r|r["path"]==loc).map(|r|&r["signals"]);
            if old!=probe.items.get(loc).map(|r|&r["signals"]){return Ok(gap(&c,loc,"observed_child_policy_changed",verified,checked));}
        }
        for (loc,id) in &children{
            if !matches!(leaf(loc),"node_modules"|".pnpm"|".venv"|"__pycache__"|"target"|"build"|"dist"){continue}
            stop_gap!(&c,&p,verified,checked,"metadata");
            let mut probe=Walk{protected_dir_ids:a.ids.clone(),..Default::default()};
            #[cfg(target_os="linux")] {probe.simulation_mount=a.leaf().mount_id();}
            if admit_child(&mut probe,&cfg,d,leaf(loc),loc).and_then(|child|child.identity()).as_ref()!=Some(id){
                return Ok(gap(&c,loc,"observed_child_policy_changed",verified,checked));
            }
        }
        if cov.len()>20_001||!cov.iter().all(|v|clean_coverage(&p,v))||!cov.iter().any(|v|v["path"]==p&&v["status"]=="completed"){
            return Ok(gap(&c,&p,"invalid_shard_coverage",verified,checked))
        }
        for v in cov{
            if v["reason"]=="protected_application_directory"||v["reason"]=="cross_mount_scope"||v["reason"]=="symlink_or_reparse"||v["status"]=="failed"&&v["reason"]=="permission_denied"{
                if let Some(path)=v["path"].as_str().filter(|x|*x!="."){cfg.exclude.insert(path.into());}
            }
            w.coverage.push(json!({"path":v["path"],"status":v["status"],"reason":v["reason"]}));
        }
        for r in rows{
            stop_gap!(&c,&p,verified,checked,"metadata");
            let Some(location)=r["path"].as_str().filter(|x|*x==p.as_str()||direct(&p,x))else{
                return Ok(gap(&c,&p,"checkpoint_member_escapes_directory",verified,checked))
            };
            if w.items.contains_key(location){return Ok(gap(&c,location,"duplicate_checkpoint_member",verified,checked))}
            let observation=if r["kind"]=="directory"{
                if location==p{
                    if r["identity"]!=expected{return Ok(gap(&c,&p,"directory_observation_identity_changed",verified,checked))}
                    {let mut row=json!({"path":p,"kind":"directory","identity":expected});
                    if children.iter().any(|(c,_)|leaf(c).to_ascii_lowercase().ends_with(".dist-info")){row["details"]["record_base_stamp"]=shard["stamp"].clone();}row}
                }else{
                    let matching=cov.iter().filter(|v|v["path"]==location).any(|v|matches!(v["status"].as_str(),Some("depth_limited"|"excluded")));
                    if !matching{return Ok(gap(&c,location,"uncovered_directory_stub",verified,checked))}
                    let mut row=json!({"path":location,"kind":"directory"});
                    if r["signals"].as_array().is_some_and(|v|v.len()==1&&v[0]=="environment"){row["signals"]=json!(["environment"]);}
                    row
                }
            }else if r["kind"]=="file"&&direct(&p,location)&&!excluded(&cfg,location){
                let name=leaf(location);let expected_file=&r["stamp"];
                if let Some(reason)=if !identity(&expected_file["identity"],s.volume){Some("unknown")}else{compare_stamp(expected_file,d.regular_stamp(name))}{
                    return Ok(detail(gap(&c,location,"file_identity_size_or_timestamp_changed",verified,checked),"file","reopen",reason))
                }
                let dependency=match relevant_digest(d,name,&mut dependency_bytes){Ok(v)=>v,Err(e)=>return Ok(detail(gap(&c,location,"file_dependency_unverifiable",verified,checked),"file","dependency",io_reason(&e)))};
                if json!(dependency)!=r["dependency"]{return Ok(detail(gap(&c,location,"file_dependency_bytes_changed",verified,checked),"file","dependency","content_changed"))}
                if !scan_dependency_guard(&w,name){return Ok(detail(gap(&c,location,"assembly_metadata_limit",verified,checked),"file","metadata","validation_budget_exhausted"))}
                let Some(len)=expected_file["size"].as_u64()else{return Ok(gap(&c,location,"file_size_unavailable",verified,checked))};
                let before=w.coverage.len();
                let mut row=metadata(&mut w,d,name,location,len);
                if w.coverage.len()!=before{return Ok(detail(gap(&c,location,"file_metadata_unavailable",verified,checked),"file","metadata","read_or_metadata_unavailable"))}
                row["identity"]=expected_file["identity"].clone();
                #[cfg(target_os="linux")]
                if expected_file["mode"].as_u64().is_some_and(|m|m&0o100!=0){row["unix_user_executable"]=json!(true);}
                if let Some(reason)=compare_stamp(expected_file,d.regular_stamp(name)){return Ok(detail(gap(&c,location,"file_changed_during_assembly",verified,checked),"file","metadata",reason))}
                checked+=1;row
            }else{return Ok(gap(&c,location,"invalid_checkpoint_member",verified,checked))};
            w.items.insert(location.into(),observation);
        }
        if !w.items.contains_key(&p){return Ok(gap(&c,&p,"checkpoint_directory_observation_missing",verified,checked))}
        live.extend(children);verified+=1;
    }
    if verified!=indexed.len()||w.items.len()!=c.recorded{return Ok(gap(&c,".","unreachable_shard_or_count_mismatch",verified,checked))}
    let root=a.leaf();
    stop_gap!(&c,".",verified,checked,"metadata");
    add_git(&mut w,root,&cfg);
    confirm_runtime(&mut w,root);
    confirm_resources(&mut w);
    installed_record::inspect_records(&mut w,root);structural(&mut w,root);
    archive_relationships(&mut w,root);
    stop_gap!(&c,".",verified,checked,"metadata");
    // Recheck after the global passes. This does not enumerate the folders.
    for (&p,shard) in &indexed{
        stop_gap!(&c,p,verified,checked,"final_check");
        let held=match a.open(p,s.volume){Ok(v)=>v,Err(e)=>return Ok(detail(gap(&c,p,"directory_no_longer_reopens",verified,checked),"directory","final_check",io_reason(&e)))};
        let d=held.last().unwrap_or_else(||a.leaf());
        if let Some(reason)=compare_stamp(&shard["stamp"],d.stable_stamp()){return Ok(detail(gap(&c,p,"directory_changed_after_assembly",verified,checked),"directory","final_check",reason))}
        for r in shard["rows"].as_array().into_iter().flatten().filter(|r|r["kind"]=="file"){
            stop_gap!(&c,p,verified,checked,"final_check");
            let member=r["path"].as_str().ok_or_else(||invalid("invalid_shard_member"))?;
            if let Some(reason)=compare_stamp(&r["stamp"],d.regular_stamp(leaf(member))){
                return Ok(detail(gap(&c,member,"file_changed_after_assembly",verified,checked),"file","final_check",reason))
            }
        }
    }
    stop_gap!(&c,".",verified,checked,"final_check");
    if !a.still_local_volume(){return Ok(detail(gap(&c,".","volume_instance_changed_during_assembly",verified,checked),"root","final_check","volume_or_scope_changed"))}
    w.coverage.sort_by(|a,b|a["path"].as_str().cmp(&b["path"].as_str()).then(a["status"].as_str().cmp(&b["status"].as_str())));
    let incomplete=w.coverage.iter().any(|v|v["status"]!="completed");
    Ok(json!({"schema_version":"1.0","run":{"status":"completed","incomplete":incomplete,
        "entries_enumerated":c.enumerated,"provider":"filesystem_only","baseline_written":false,
        "chunk_revalidated_directories":verified,"chunk_assembly_file_checks":checked,
        "chunk_assembly_directory_reenumerations":0,"chunk_state":"assembled","chunk_recorded_objects":c.recorded},
        "observations":w.items.into_values().collect::<Vec<_>>(),"coverage":w.coverage}))
}

#[cfg(all(test,target_os="linux"))]
mod tests{
    use super::*;
    const RULE:&str="0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    fn spec<'a>(root:&'a Path,id:&'a V,ex:&'a BTreeSet<String>)->Spec<'a>{
        Spec{generation:"current-task",root,volume:id["volume_id"].as_str().unwrap(),expected_root:id,depth:6,
            excludes:ex,protected:&[],rule_hash:RULE}
    }
    fn cap()->Limits{Limits{segment_entries:256,directory_entries:256,max_operations:1,soft_time:Duration::from_secs(30)}}
    fn until(s:&Spec<'_>,first:V,limit:Limits,shards:&mut Vec<V>)->(V,&'static str){
        let mut c=first;
        for _ in 0..128{
            let q=step(s,&c,limit,||false).unwrap();
            c=serde_json::from_str(&q.cursor.to_string()).unwrap();
            shards.extend(q.completed.into_iter().map(|r|serde_json::from_str(&r.to_string()).unwrap()));
            if q.status!="paused"{return (c,q.status)}
        }
        panic!("cursor failed to converge")
    }
    #[test]
    fn pause_resume_reattach_and_full_scope_rebuild_cross_directory_relationships(){
        let t=tempfile::tempdir().unwrap();let root=t.path().join("fixture");
        for p in ["Project/core","Project/models"]{fs::create_dir_all(root.join(p)).unwrap();}
        fs::write(root.join("Project/CMakeLists.txt"),"add_executable(demo main.cc)\nadd_subdirectory(core)\ntarget_link_libraries(demo PRIVATE core)\n").unwrap();
        fs::write(root.join("Project/core/CMakeLists.txt"),"add_library(core STATIC core.cc)").unwrap();
        // Explicit source paths now must be physically observed; the earlier
        // positive fixture accidentally declared two nonexistent source files.
        fs::write(root.join("Project/main.cc"),b"int main() {return 0;}").unwrap();
        fs::write(root.join("Project/core/core.cc"),b"// inert source fixture").unwrap();
        fs::write(root.join("Project/settings.json"),r#"{"model":"models/example.gguf"}"#).unwrap();
        fs::write(root.join("Project/models/example.gguf"),b"inert").unwrap();
        fs::write(root.join("Project/README.md"),b"PLANTED_CONTENT_NEVER_IN_CHECKPOINT").unwrap();
        let id=observe_item_identity(&root).unwrap();let empty=BTreeSet::new();let s=spec(&root,&id,&empty);
        let q=step(&s,&begin(&s).unwrap(),cap(),||false).unwrap();assert_eq!(q.status,"paused");
        assert_eq!(q.completed.len(),1);assert_eq!(q.completed[0]["directory"],".");
        let mut shards=q.completed;
        let (c,state)=until(&s,q.cursor,cap(),&mut shards);assert_eq!(state,"ready_to_assemble");
        assert_eq!(shards.iter().filter(|v|v["directory"]==".").count(),1);
        assert!(shards.iter().all(|r|!r.to_string().contains("PLANTED_CONTENT_NEVER_IN_CHECKPOINT")));
        let snap=assemble(&s,&c,&shards,||false).unwrap();
        assert_eq!(snap["run"]["status"],"completed");assert_eq!(snap["run"]["incomplete"],false);
        assert_eq!(snap["run"]["chunk_assembly_directory_reenumerations"],0);
        let rows=snap["observations"].as_array().unwrap();
        assert!(rows.iter().any(|r|r["path"]=="Project/core"&&r["references"].as_array().is_some_and(|edges|edges.iter().any(|e|e["relation"]=="bundled_component"))));
        assert!(rows.iter().any(|r|r["path"]=="Project"&&r["references"].as_array().is_some_and(|edges|edges.iter().any(|e|e["relation"]=="uses_resource"))));
    }
    #[test]
    fn in_place_content_mutation_with_restored_file_mtime_is_not_reused(){
        let t=tempfile::tempdir().unwrap();let root=t.path().join("scope");fs::create_dir(&root).unwrap();
        let readme=root.join("README.md");fs::write(&readme,b"first bodies").unwrap();
        let id=observe_item_identity(&root).unwrap();let empty=BTreeSet::new();let s=spec(&root,&id,&empty);
        let mut shards=Vec::new();let (c,state)=until(&s,begin(&s).unwrap(),cap(),&mut shards);
        assert_eq!(state,"ready_to_assemble");
        let dir_time=fs::metadata(&root).unwrap().modified().unwrap();
        let written=fs::metadata(&readme).unwrap().modified().unwrap();
        let mut f=fs::OpenOptions::new().write(true).open(&readme).unwrap();
        f.write_all(b"other bodies").unwrap();
        f.set_times(fs::FileTimes::new().set_modified(written)).unwrap();
        assert_eq!(fs::metadata(&root).unwrap().modified().unwrap(),dir_time);
        let v=assemble(&s,&c,&shards,||false).unwrap();
        assert_eq!(v["run"]["chunk_state"],"gap");assert_eq!(v["observations"],json!([]));
    }
    #[test]
    fn oversize_single_directory_never_persists_a_partial_slice_or_loops(){
        let t=tempfile::tempdir().unwrap();let root=t.path().join("wide");fs::create_dir(&root).unwrap();
        for i in 0..90{fs::write(root.join(format!("item-{i}")),b"").unwrap();}
        let id=observe_item_identity(&root).unwrap();let empty=BTreeSet::new();let s=spec(&root,&id,&empty);
        let q=step(&s,&begin(&s).unwrap(),Limits{segment_entries:64,directory_entries:64,..cap()},||false).unwrap();
        assert_eq!(q.status,"gap");assert!(q.completed.is_empty());
        assert_eq!(q.cursor["gaps"]["."],"single_directory_exceeds_slice");
        assert_eq!(assemble(&s,&q.cursor,&[],||false).unwrap()["observations"],json!([]));
    }
    #[test]
    fn rule_task_and_root_swap_and_missing_slice_fail_closed(){
        let t=tempfile::tempdir().unwrap();let root=t.path().join("scope");fs::create_dir(&root).unwrap();
        let id=observe_item_identity(&root).unwrap();let empty=BTreeSet::new();let s=spec(&root,&id,&empty);
        let q=step(&s,&begin(&s).unwrap(),cap(),||false).unwrap();
        assert_eq!(q.status,"ready_to_assemble");
        assert_eq!(assemble(&s,&q.cursor,&[],||false).unwrap()["run"]["chunk_reason"],"checkpoint_shard_set_incomplete");
        let next=Spec{generation:"different-task",..spec(&root,&id,&empty)};
        assert!(step(&next,&q.cursor,cap(),||false).is_err());
        let rules=Spec{rule_hash:"ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",..spec(&root,&id,&empty)};
        let rejected=assemble(&rules,&q.cursor,&q.completed,||false).unwrap();
        assert_eq!(rejected["run"]["chunk_revalidation"]["reason"],"checkpoint_incomplete");
        assert_eq!(rejected["observations"],json!([]));
        fs::rename(&root,t.path().join("prior")).unwrap();fs::create_dir(&root).unwrap();
        let replaced=assemble(&s,&q.cursor,&q.completed,||false).unwrap();
        assert_eq!(replaced["run"]["chunk_revalidation"],json!({"reason":"identity_changed","subject":"root","phase":"anchor","complete":false}));
        assert_eq!(replaced["observations"],json!([]));
        fs::remove_dir(&root).unwrap();
        let missing=assemble(&s,&q.cursor,&q.completed,||false).unwrap();
        assert_eq!(missing["run"]["chunk_revalidation"]["reason"],"missing");
        assert!(!missing["run"]["chunk_revalidation"].to_string().contains("scope"));
    }
    #[test]
    fn bounded_early_interruption_and_budget_never_publish_observations(){
        let t=tempfile::tempdir().unwrap();let root=t.path().join("anonymous-case");fs::create_dir(&root).unwrap();
        let id=observe_item_identity(&root).unwrap();let empty=BTreeSet::new();let s=spec(&root,&id,&empty);
        let q=step(&s,&begin(&s).unwrap(),cap(),||false).unwrap();
        for (budget,cancel,reason) in [(Duration::ZERO,false,"validation_budget_exhausted"),(Duration::from_secs(3),true,"interrupted")]{
            let v=assemble_with_budget(&s,&q.cursor,&q.completed,budget,||cancel).unwrap();
            assert_eq!(v["run"]["status"],"limited");assert_eq!(v["observations"],json!([]));
            assert_eq!(v["run"]["chunk_revalidation"],json!({"reason":reason,"subject":"scan","phase":"anchor","complete":false}));
        }
    }
    #[test]
    fn stamps_report_only_comparable_fields_without_values(){
        let a=json!({"identity":{"file_id":"secret","volume_id":"x"},"modified":9,"changed":10,"size":12,"mode":7});
        for (key,new,reason) in [("identity",json!({"file_id":"other","volume_id":"x"}),"identity_changed"),
            ("modified",json!(4),"write_time_changed"),("changed",json!(5),"change_stamp_changed"),
            ("size",json!(13),"size_changed"),("mode",json!(8),"attributes_changed")]{
            let mut b=a.clone();b[key]=new;assert_eq!(compare_stamp(&a,Ok(b)),Some(reason));
        }
        let mut b=a.clone();b["modified"]=json!(4);b["size"]=json!(13);
        assert_eq!(compare_stamp(&a,Ok(b)),Some("multiple_stamp_fields_changed"));
        for (kind,reason) in [(io::ErrorKind::NotFound,"unknown"),(io::ErrorKind::PermissionDenied,"unknown")]{
            assert_eq!(compare_stamp(&a,Err(io::Error::new(kind,"private dynamic text"))),Some(reason));
        }
    }

}

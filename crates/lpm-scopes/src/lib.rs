use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Serialize,Deserialize};
use std::collections::{BTreeSet,BTreeMap};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error { InvalidPath, Unsupported, Unavailable, NoMedia, NotReady, AccessDenied, NotDirectory, ReparsePoint, VolumeChanged, Protected, DuplicatePath, InvalidDepth, TooManyRoots, StaleRevision, Persistence, AliasedScope, InvalidId }
pub type R<T>=Result<T,Error>;
impl From<rusqlite::Error> for Error {fn from(_:rusqlite::Error)->Self{Self::Persistence}}
impl std::fmt::Display for Error {fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{self:?}")}}
impl std::error::Error for Error{}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub enum DriveKind { Fixed,Removable,Optical,RamDisk,Network,Unknown,NoRoot }
impl DriveKind{
    fn local(self)->bool{matches!(self,Self::Fixed|Self::Removable|Self::Optical|Self::RamDisk)}
    fn default_selected(self)->bool{matches!(self,Self::Fixed|Self::Removable)}
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq,Debug)]
pub struct Identity{pub volume_id:String,pub file_id:String,#[serde(default,skip_serializing_if="Option::is_none")]pub volume_instance:Option<String>}
impl Identity{ fn volume_key(&self)->&str{self.volume_instance.as_deref().unwrap_or(&self.volume_id)} }
#[derive(Clone,Serialize,Deserialize,Debug,PartialEq,Eq)]
pub struct Directory{pub path:String,pub identity:Identity}
#[derive(Clone,Debug)]
pub struct Capacity{pub label:Option<String>,pub free:Option<u64>,pub total:Option<u64>}
#[derive(Clone,Debug,Serialize)]
pub struct Volume{
    pub letter:char,pub path:String,pub kind:DriveKind,pub available:bool,pub default_selected:bool,
    pub volume_id:Option<String>,pub label:Option<String>,pub free_bytes:Option<u64>,pub total_bytes:Option<u64>,pub unavailable_reason:Option<String>
}
pub trait Platform{
    fn drive_letters(&self)->R<Vec<char>>;
    fn drive_kind(&self,letter:char)->DriveKind;
    /// Ordinary directories only, with normalized names and anchor identities for all ancestors.
    /// Does not walk children. This is not a pinned handle for a later scanning operation.
    fn chain(&self,canonical_path:&str)->R<Vec<Directory>>;
    fn capacity(&self,drive_root:&str)->Capacity;
}
#[derive(Clone,Default)] pub struct Windows;
#[cfg(not(windows))] impl Platform for Windows{
    fn drive_letters(&self)->R<Vec<char>>{Err(Error::Unsupported)}
    fn drive_kind(&self,_:char)->DriveKind{DriveKind::Unknown}
    fn chain(&self,_:&str)->R<Vec<Directory>>{Err(Error::Unsupported)}
    fn capacity(&self,_:&str)->Capacity{Capacity{label:None,free:None,total:None}}
}
#[cfg(windows)] mod win;
#[cfg(windows)] pub use win::{lease,lease_for_browse,RootLease};
fn drive(p:&str)->char {p.as_bytes()[0] as char}
pub fn normalize(s:&str)->R<String>{
    if s.encode_utf16().count()>32760 {return Err(Error::InvalidPath);}
    let s=s.replace('/',"\\");
    let b=s.as_bytes();
    if b.len()<3||!b[0].is_ascii_alphabetic()||b[1]!=b':'||b[2]!=b'\\'{return Err(Error::InvalidPath)}
    let tail=s[3..].strip_suffix('\\').unwrap_or(&s[3..]);
    if s.len()>3&&tail.is_empty(){return Err(Error::InvalidPath)}
    if !tail.is_empty()&&tail.split('\\').any(|c|c.is_empty()||c.ends_with(['.',' '])||c.encode_utf16().count()>255||c.chars().any(|c|c.is_control()||matches!(c,'<'|'>'|'*'|'?'|':'|'|'|'"'))||reserved(c)){return Err(Error::InvalidPath)}
    Ok(format!("{}:\\{}",(b[0] as char).to_ascii_uppercase(),tail))
}
fn reserved(name:&str)->bool{
 let raw=name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
 matches!(raw.as_str(),"CON"|"CONIN$"|"CONOUT$"|"PRN"|"AUX"|"NUL")||
 raw.strip_prefix("COM").or_else(||raw.strip_prefix("LPT")).is_some_and(|c|matches!(c,"0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"))
}
fn same(a:&str,b:&str)->bool{a.to_lowercase()==b.to_lowercase()}
fn contains(parent:&str,child:&str)->bool{
 let p=parent.trim_end_matches('\\').to_lowercase();let c=child.trim_end_matches('\\').to_lowercase();
 c==p||c.strip_prefix(&p).is_some_and(|v|v.starts_with('\\'))
}
fn id_ok(s:&str)->bool{!s.is_empty()&&s.len()<=160&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn ordinary(p:&impl Platform,path:&str)->R<Vec<Directory>>{
 let path=normalize(path)?;if !p.drive_kind(drive(&path)).local(){return Err(Error::Unavailable)}
 let chain=p.chain(&path)?;
 let (Some(a),Some(b))=(chain.first(),chain.last()) else{return Err(Error::NotReady)};
 if !same(&a.path,&format!("{}:\\",drive(&path)))||!contains(&a.path,&b.path)||
    chain.iter().any(|x|x.identity.volume_id!=a.identity.volume_id||x.identity.volume_instance!=a.identity.volume_instance||x.identity.volume_instance.as_deref().is_some_and(|s|!id_ok(s))||!id_ok(&x.identity.volume_id)||!id_ok(&x.identity.file_id)||normalize(&x.path).as_deref()!=Ok(x.path.as_str()))||
    chain.windows(2).any(|w|same(&w[0].path,&w[1].path)||!contains(&w[0].path,&w[1].path)) {
    return Err(Error::VolumeChanged)
 }
 Ok(chain)
}
pub fn enumerate_volumes(p:&impl Platform)->R<Vec<Volume>>{
 let mut drives=p.drive_letters()?;
 drives.retain(char::is_ascii_alphabetic);drives.iter_mut().for_each(|x|*x=x.to_ascii_uppercase());drives.sort();drives.dedup();
 Ok(drives.into_iter().map(|letter|{
  let path=format!("{letter}:\\");
  let kind=p.drive_kind(letter);
  let mut row=Volume{letter,path:path.clone(),kind,available:false,default_selected:false,volume_id:None,label:None,free_bytes:None,total_bytes:None,unavailable_reason:None};
  match ordinary(p,&path){
   Ok(c)=>{
    let m=p.capacity(&path);
    // Re-read identity after optional volume queries, so surprise media changes
    // cannot pair data from the old volume with a new selectable volume.
    match ordinary(p,&path) {
     Ok(after) if after==c=>{row.available=true;row.default_selected=kind.default_selected();row.volume_id=Some(c[0].identity.volume_id.clone());row.label=m.label;row.free_bytes=m.free;row.total_bytes=m.total},
     _=>row.unavailable_reason=Some("volume_changed".into()),
    }
   },
   Err(e)=>row.unavailable_reason=Some(match (kind,e){(DriveKind::Network,_)=>"network",(_,Error::NoMedia)=>"no_media",(_,Error::AccessDenied)=>"access_denied",(_,Error::NotReady)=>"not_ready",(_,Error::ReparsePoint)=>"reparse",_=>"unavailable"}.into())
  }
  row
 }).collect())
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Request{/// Keep a previously issued ID to edit an existing root; omit for a newly authorized root.
    pub id:Option<String>,pub path:String,pub depth:u8}
/// A logical root already explicitly registered by the CLI/native core.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct RegisteredRoot{pub id:String,pub path:String,pub depth:u8,pub volume_id:String,pub baseline_file_id:Option<String>}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub struct SavedRoot{pub id:String,pub path:String,pub depth:u8,pub identity:Identity}
#[derive(Serialize)]
pub struct View{pub revision:i64,pub configured:bool,pub volumes:Vec<Volume>,pub selected:Vec<Request>,pub saved:Vec<SavedRoot>}
fn tables(c:&Connection)->R<()>{
 c.execute_batch("CREATE TABLE IF NOT EXISTS scope_picker_meta(id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL, next_id INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS scope_picker_root(position INTEGER PRIMARY KEY,id TEXT NOT NULL UNIQUE,path TEXT NOT NULL,depth INTEGER NOT NULL CHECK(depth BETWEEN 0 AND 32),volume_id TEXT NOT NULL,file_id TEXT NOT NULL,volume_instance TEXT);")?;Ok(())
}
/// Install only when explicitly setting up/migrating the app-owned authenticated catalog.
pub fn install_schema(c:&mut Connection)->R<()>{
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;current(&t)?;tables(&t)?;t.commit()?;Ok(())
}
fn current(c:&Connection)->R<(i64,i64,Vec<SavedRoot>)>{
 let count:u8=c.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('scope_picker_meta','scope_picker_root')",[],|r|r.get(0))?;
 match count {0=>return Ok((0,1,Vec::new())),2=>{},_=>return Err(Error::Persistence)}

 let (rev,next)=c.query_row("SELECT revision,next_id FROM scope_picker_meta WHERE id=1",[],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.unwrap_or((0,1));
 let mut q=c.prepare("SELECT id,path,depth,volume_id,file_id,volume_instance FROM scope_picker_root ORDER BY position")?;
 let rows=q.query_map([],|r|Ok(SavedRoot{id:r.get(0)?,path:r.get(1)?,depth:r.get(2)?,identity:Identity{volume_id:r.get(3)?,file_id:r.get(4)?,volume_instance:r.get(5)?}}))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rev<0||next<1||rev==0&&!rows.is_empty()||rows.len()>128||rows.iter().any(|r|r.depth>32||
   normalize(&r.path).as_deref()!=Ok(&r.path)||!id_ok(&r.id)||!id_ok(&r.identity.volume_id)||!id_ok(&r.identity.file_id)||
   r.identity.volume_instance.as_deref().is_some_and(|s|!id_ok(s))){return Err(Error::Persistence);}
 Ok((rev,next,rows))
}
pub fn view(c:&Connection,p:&impl Platform)->R<View>{
 let t=c.unchecked_transaction()?;
 let (revision,_,saved)=current(&t)?;
 t.commit()?;
 let volumes=enumerate_volumes(p)?;
 let selected=if revision==0{volumes.iter().filter(|v|v.default_selected).map(|v|Request{id:None,path:v.path.clone(),depth:8}).collect()}else{saved.iter().map(|r|Request{id:Some(r.id.clone()),path:r.path.clone(),depth:r.depth}).collect()};
 Ok(View{revision,configured:revision!=0,volumes,selected,saved})
}
#[derive(Clone,Debug)]
pub struct Protected{paths:Vec<String>}
impl Protected{
 /// Trusted app-owned locations only: the exact program tree, catalog, cache and diagnostics.
 /// Values must NOT come from an untrusted renderer. Do not use the app's entire parent directory.
 pub fn new(data:&str,diagnostics:&str,cache:&str,program:&str)->R<Self>{
  let mut set=BTreeSet::new();
  for p in [data,diagnostics,cache,program] {
   let canonical=normalize(p)?;
   if canonical.len()==3{return Err(Error::InvalidPath);}
   set.insert(canonical);
  }
  Ok(Self{paths:set.into_iter().collect()})
 }
}
fn protections(p:&impl Platform,protect:&Protected)->Vec<(String,R<Vec<Directory>>)>{
 protect.paths.iter().map(|x|(x.clone(),ordinary(p,x))).collect()
}
#[derive(Clone,Debug,Serialize)]
pub struct Exclusion{pub absolute:String,pub relative:String,pub identity:Identity}
fn limit(chain:&[Directory],blocked:&[(String,R<Vec<Directory>>)]) -> R<Vec<Exclusion>> {
 let leaf=chain.last().ok_or(Error::NotReady)?;let mut ex=BTreeMap::new();
 for (path,check) in blocked{
  if chain.iter().any(|r|contains(path,&r.path)) {return Err(Error::Protected);}
  if let Ok(pc)=check {
   let b=pc.last().ok_or(Error::NotReady)?;
   if chain.iter().any(|r|r.identity==b.identity) || contains(&b.path,&leaf.path){return Err(Error::Protected);}
   if contains(&leaf.path,&b.path){
    let n=leaf.path.trim_end_matches('\\').split('\\').count();
    let relative=b.path.split('\\').skip(n).collect::<Vec<_>>().join("/");
    if relative.is_empty(){return Err(Error::Protected)}
    ex.insert(b.path.clone(),Exclusion{absolute:b.path.clone(),relative,identity:b.identity.clone()});
   }
   // Same protected location reachable by two drive spellings cannot be
   // translated blind into a lexical exclusion used by the enumerator.
   if drive(&b.path)!=drive(&leaf.path)&&pc.iter().any(|r|r.identity==leaf.identity){return Err(Error::AliasedScope);}
  } else if drive(path)==drive(&leaf.path) {
   // Missing or uncheckable app-owned path: no aliases can be ruled out.
   // Conservative whole-root refusal until integration creates/probes it.
   return Err(Error::Protected);
  }
 }
 Ok(ex.into_values().collect())
}
fn write(c:&Connection,rev:i64,next:i64,rows:&[SavedRoot])->R<i64>{
 let n=rev.checked_add(1).ok_or(Error::Persistence)?;
 c.execute("INSERT INTO scope_picker_meta VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,next_id=excluded.next_id",params![n,next])?;
 c.execute("DELETE FROM scope_picker_root",[])?;
 for (i,o) in rows.iter().enumerate(){c.execute("INSERT INTO scope_picker_root VALUES(?,?,?,?,?,?,?)",
   params![i,o.id,o.path,o.depth,o.identity.volume_id,o.identity.file_id,o.identity.volume_instance])?;}
 Ok(n)
}
/// Saving a selection changes configuration only. Roots already saved can be
/// kept or removed while offline; changing their depth/identity requires a live probe.
pub fn save(c:&mut Connection,revision:i64,requests:&[Request],p:&impl Platform,protect:&Protected)->R<i64>{
 save_with(c,revision,requests,p,protect,|_,_|Ok(()))
}
/// Integrators may mirror into scan_roots in the same atomic selection transaction.
/// Existing-baseline ownership remains the caller's responsibility. Callback must
/// not scan, open candidate files, create physical state, or perform a nested write.
pub fn save_with(c:&mut Connection,revision:i64,requests:&[Request],p:&impl Platform,protect:&Protected,
 commit:impl FnOnce(&rusqlite::Transaction<'_>,&[SavedRoot])->R<()>)->R<i64>{
 save_with_registered(c,revision,requests,p,protect,&[],commit)
}
/// Adopt only core-authorized existing registrations, preserving their IDs.
/// The renderer supplies no trusted identity: live ordinary-chain/protection checks
/// confirm the existing volume and any known baseline root identity.
pub fn save_with_registered(c:&mut Connection,revision:i64,requests:&[Request],p:&impl Platform,protect:&Protected,registered:&[RegisteredRoot],
 commit:impl FnOnce(&rusqlite::Transaction<'_>,&[SavedRoot])->R<()>)->R<i64>{
 if requests.len()>128{return Err(Error::TooManyRoots);}
 let t=c.unchecked_transaction()?;let (old,mut next,prior)=current(&t)?;t.commit()?;if old!=revision{return Err(Error::StaleRevision);}
 let mut rows=Vec::new();let done=if requests.is_empty(){Vec::new()}else{protections(p,protect)};
 for x in requests {
  if x.depth>32{return Err(Error::InvalidDepth);}
  let path=normalize(&x.path)?;
  let binding=x.id.as_ref().and_then(|id|prior.iter().find(|r|r.id==*id));
  let row=if let Some(r)=binding{
   if !same(&r.path,&path){return Err(Error::InvalidId);}
   if r.depth!=x.depth{
    let ch=ordinary(p,&r.path)?;limit(&ch,&done)?;if ch.last().unwrap().identity!=r.identity{return Err(Error::VolumeChanged);}
   }
   SavedRoot{depth:x.depth,..r.clone()}
  }else if let Some(id)=x.id.as_ref(){
   let r=registered.iter().find(|r|r.id==*id).ok_or(Error::InvalidId)?;
   if !id_ok(id)||!id_ok(&r.volume_id)||!same(&normalize(&r.path)?,&path)||r.depth!=x.depth||r.baseline_file_id.as_ref().is_some_and(|v|!id_ok(v)){return Err(Error::InvalidId)}
   let ch=ordinary(p,&path)?;limit(&ch,&done)?;let live=ch.last().ok_or(Error::NotReady)?;
   if !same(&live.path,&path)||live.identity.volume_id!=r.volume_id||r.baseline_file_id.as_ref().is_some_and(|v|v!=&live.identity.file_id){return Err(Error::VolumeChanged)}
   SavedRoot{id:id.clone(),path:live.path.clone(),depth:r.depth,identity:live.identity.clone()}
  }else{
   let ch=ordinary(p,&path)?;limit(&ch,&done)?;let live=ch.last().unwrap();
   if registered.iter().any(|r|same(&r.path,&live.path)){return Err(Error::InvalidId)}
   if let Some(r)=prior.iter().find(|o|same(&o.path,&live.path)) {return Err(if r.identity!=live.identity{Error::VolumeChanged}else{Error::InvalidId});}
   let id=loop{let id=format!("scope-{next}");next=next.checked_add(1).ok_or(Error::Persistence)?;
    if !prior.iter().chain(&rows).any(|r:&SavedRoot|r.id==id)&&!registered.iter().any(|r|r.id==id){break id}}
   ;SavedRoot{id,path:live.path.clone(),depth:x.depth,identity:live.identity.clone()}
  };
  if rows.iter().any(|a:&SavedRoot|same(&a.path,&row.path)||a.id==row.id||a.identity==row.identity){return Err(Error::DuplicatePath);}
  rows.push(row);
 }
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if current(&t)?.0!=revision{return Err(Error::StaleRevision);}
 tables(&t)?;
 let n=write(&t,revision,next,&rows)?;commit(&t,&rows)?;t.commit()?;Ok(n)
}
/// First-time explicit migration. Scope rows do not own or rewrite scan_roots or prior baselines.
/// The caller must provide trusted, existing root IDs and previously verified identities.
pub fn import_legacy(c:&mut Connection,roots:&[SavedRoot])->R<i64>{
 if roots.len()>128{return Err(Error::TooManyRoots);}
 let mut ids=BTreeSet::new();let mut paths=BTreeSet::new();let mut anchors=BTreeSet::new();
 for o in roots{
  if o.depth>32||normalize(&o.path).as_deref()!=Ok(o.path.as_str())||!id_ok(&o.id)||!id_ok(&o.identity.volume_id)||!id_ok(&o.identity.file_id)||o.identity.volume_instance.as_deref().is_some_and(|s|!id_ok(s))||
     !ids.insert(o.id.clone())||!paths.insert(o.path.to_lowercase())||!anchors.insert((o.identity.volume_key().to_owned(),o.identity.file_id.clone())){return Err(Error::InvalidId);}
 }
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if current(&t)?.0!=0{return Err(Error::StaleRevision);}
 tables(&t)?;
 let n=write(&t,0,1,roots)?;t.commit()?;Ok(n)
}
#[derive(Debug,Serialize)]
pub struct Scope{pub root:SavedRoot,pub excludes:Vec<String>,pub exclusion_anchors:Vec<Exclusion>}
#[derive(Debug,Serialize)]
pub struct Blocked{pub id:String,pub reason:String}
#[derive(Debug,Serialize)]
pub struct Plan{
 pub revision:i64,pub configured:bool,pub ready:Vec<Scope>,pub blocked:Vec<Blocked>,
 /// Groups alias-free same-drive paths for dispatch. Roots retain their own coverage depth.
 pub by_volume:BTreeMap<String,Vec<String>>
}
pub fn plan(c:&Connection,p:&impl Platform,protect:&Protected)->R<Plan>{
 let t=c.unchecked_transaction()?;let (revision,_,rows)=current(&t)?;t.commit()?;
 let mut plan=Plan{revision,configured:revision!=0,ready:Vec::new(),blocked:Vec::new(),by_volume:BTreeMap::new()};
 if rows.is_empty(){return Ok(plan)}
 let done=protections(p,protect);
 // A second drive letter for the same volume can spell an equivalent subtree
 // differently. Block the ambiguous volume rather than silently widening scope.
 let mut known:BTreeMap<String,BTreeSet<char>>=BTreeMap::new();
 for r in &rows{known.entry(r.identity.volume_key().to_owned()).or_default().insert(drive(&r.path));}
 for root in rows{
  let result=(||{
   let ch=ordinary(p,&root.path)?;let current=ch.last().unwrap();
   if current.identity!=root.identity{return Err(Error::VolumeChanged)}
   if known[root.identity.volume_key()].len()!=1{return Err(Error::AliasedScope)}
   if !same(&current.path,&root.path){return Err(Error::VolumeChanged)}
   limit(&ch,&done)
  })();
  match result{Ok(excludes)=>{
    plan.by_volume.entry(root.identity.volume_key().to_owned()).or_default().push(root.id.clone());
    plan.ready.push(Scope{root,excludes:excludes.iter().map(|e|e.absolute.clone()).collect(),exclusion_anchors:excludes});},
    Err(e)=>plan.blocked.push(Blocked{id:root.id,reason:e.to_string()}),
  }
 }
 Ok(plan)
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Visit { Outside, Excluded, ObserveOnly, Walk }
impl Plan{
 /// Compute union without making ancestor Roots responsible for deeper scope
 /// covered only by a more specific Root. Needs a pinned no-reparse scanner.
 pub fn coverage(&self,path:&str)->R<Vec<(&str,Visit)>>{
  let p=normalize(path)?;
  Ok(self.ready.iter().map(|s|{
   let v=if !contains(&s.root.path,&p){Visit::Outside}
   else if s.excludes.iter().any(|e|contains(e,&p)){Visit::Excluded}
   else {
    let r=s.root.path.trim_end_matches('\\').split('\\').count();
    let depth=p.trim_end_matches('\\').split('\\').count()-r;
    if depth>usize::from(s.root.depth){Visit::Outside}
    else if depth==usize::from(s.root.depth){Visit::ObserveOnly}
    else{Visit::Walk}
   };
   (s.root.id.as_str(),v)
  }).collect())
 }
}
/// Input must be a dispatcher's genuinely completed, fully observed pinned scope.
/// Caller MUST also recheck plan revision, run cancellation and pinned identity
/// atomically in its existing publish transaction; this predicate alone cannot commit.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Finish{Complete,Partial,Canceled,Offline,Failed}
pub fn eligible_for_publish(plan_revision:i64,current_revision:i64,expected:&Identity,observed:Option<&Identity>,finish:Finish)->bool{
 plan_revision==current_revision&&observed==Some(expected)&&finish==Finish::Complete
}

/// Read-only operation-local plan for one previously registered root. The
/// saved multi-root configuration never determines or changes the selection.
pub fn plan_one_registered(c:&Connection,p:&impl Platform,protect:&Protected,registered:&RegisteredRoot)->R<(i64,Scope)>{
 let (revision,_,prior)=current(c)?;
 let path=normalize(&registered.path)?;
 if !id_ok(&registered.id)||registered.depth>32||!id_ok(&registered.volume_id)||registered.baseline_file_id.as_ref().is_some_and(|s|!id_ok(s)){return Err(Error::InvalidId)}
 let ch=ordinary(p,&path)?;let live=ch.last().ok_or(Error::NotReady)?;
 if !same(&live.path,&path)||live.identity.volume_id!=registered.volume_id||registered.baseline_file_id.as_ref().is_some_and(|f|f!=&live.identity.file_id){return Err(Error::VolumeChanged)}
 if let Some(s)=prior.iter().find(|s|s.id==registered.id){
   if !same(&s.path,&path)||s.depth!=registered.depth||s.identity!=live.identity{return Err(Error::VolumeChanged)}
 }
 if prior.iter().any(|s|s.id!=registered.id&&(same(&s.path,&path)||s.identity==live.identity)){return Err(Error::AliasedScope)}
 let exclusions=limit(&ch,&protections(p,protect))?;
 Ok((revision,Scope{root:SavedRoot{id:registered.id.clone(),path:live.path.clone(),depth:registered.depth,identity:live.identity.clone()},
   excludes:exclusions.iter().map(|e|e.absolute.clone()).collect(),exclusion_anchors:exclusions}))
}

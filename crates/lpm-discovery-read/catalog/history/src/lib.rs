use std::{collections::{BTreeMap,BTreeSet},path::{Path,Component},fs,fmt};
use rusqlite::{Connection,OpenFlags,params,OptionalExtension,TransactionBehavior};
use serde_json::{Value as V,json};
mod relations;
mod projection;
type R<T>=Result<T,String>;
fn e<T:fmt::Display>(_:T)->String{"fixture store unavailable or invalid".into()}
const APP:i64=0x504d3148;
const DB:&str="preflight.sqlite3";
fn plain(path:&Path)->R<()>{
 if !path.is_absolute()||path.components().any(|x|matches!(x,Component::ParentDir|Component::CurDir)){return Err("choose an explicit absolute fixture path".into())}
 for ancestor in path.ancestors(){
  let m=fs::symlink_metadata(ancestor).map_err(e)?;
  if m.is_symlink(){return Err("linked fixture path refused".into())}
  #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return Err("reparse fixture path refused".into())}}
 } Ok(())
}
pub fn init(dir:&Path)->R<V>{
 plain(dir.parent().ok_or_else(||e(0))?)?;fs::create_dir(dir).map_err(e)?;
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(dir,fs::Permissions::from_mode(0o700)).map_err(e)?;}
 let c=Connection::open(dir.join(DB)).map_err(e)?;
 init_connection(&c)?;
 Ok(json!({"initialized":true}))
}
/// Initialize only a completely empty connection. Does not open a path, alter an existing
/// schema, or contact any external service; usable with an in-memory SQLite handle.
pub fn init_connection(c:&Connection)->R<()>{
 let existing:i64=c.query_row("SELECT count(*) FROM sqlite_master",[],|r|r.get(0)).map_err(e)?;
 let app:i64=c.query_row("PRAGMA application_id",[],|r|r.get(0)).map_err(e)?;
 if existing!=0||app!=0{return Err("initialization requires completely empty state".into())}
 c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA application_id=1347236168;
 CREATE TABLE root(k TEXT PRIMARY KEY,stamp TEXT NOT NULL, seq INTEGER NOT NULL);
 CREATE TABLE current(k TEXT,path TEXT,identity TEXT,kind TEXT,delivery TEXT,mode TEXT,seq INTEGER,PRIMARY KEY(k,path));
 CREATE TABLE pin(k TEXT,path TEXT,identity TEXT,kind TEXT,PRIMARY KEY(k,path,identity));
 CREATE TABLE attention(k TEXT,path TEXT,identity TEXT,reason TEXT,PRIMARY KEY(k,path,identity));
 CREATE TABLE recognition_item(k TEXT,bucket TEXT,idx INTEGER,metadata TEXT,PRIMARY KEY(k,bucket,idx));
 CREATE TABLE relation_observation(k TEXT,seq INTEGER,source TEXT,target TEXT,si TEXT,ti TEXT,kind TEXT,basis TEXT,strength TEXT,PRIMARY KEY(k,seq,source,target,kind));
 CREATE TABLE scope_status(k TEXT PRIMARY KEY,status TEXT,coverage TEXT,advanced INTEGER);
 CREATE TABLE audit(i INTEGER PRIMARY KEY,k TEXT,path TEXT,reason TEXT,seq INTEGER);").map_err(e)?;
 Ok(())
}
pub fn open(dir:&Path,write:bool)->R<Connection>{
 let p=dir.join(DB);plain(&p)?;
 for suffix in ["-wal","-shm","-journal"]{let x=dir.join(format!("{DB}{suffix}"));if x.try_exists().map_err(e)?||fs::symlink_metadata(&x).is_ok(){plain(&x)?}}
 let c=Connection::open_with_flags(&p,if write{OpenFlags::SQLITE_OPEN_READ_WRITE}else{OpenFlags::SQLITE_OPEN_READ_ONLY}).map_err(e)?;
 let a:i64=c.query_row("PRAGMA application_id",[],|r|r.get(0)).map_err(e)?;if a!=APP{return Err("not an M1 experimental store".into())}c.busy_timeout(std::time::Duration::from_secs(5)).map_err(e)?;Ok(c)
}
fn key(s:&str)->bool{!s.is_empty()&&s.len()<=96&&s.bytes().all(|x|x.is_ascii_alphanumeric()||b"._:-".contains(&x))}
fn rel(s:&str)->bool{s=="."||(!s.is_empty()&&s.len()<=4096&&!s.contains(['\\',':'])&&!s.chars().any(char::is_control)&&s.split('/').all(|x|!x.is_empty()&&x!="."&&x!=".."))}
fn field<'a>(v:&'a V,f:&str)->R<&'a str>{v[f].as_str().ok_or_else(||"incomplete input".into())}
fn id(v:&V)->String{
 let x=v["volume_id"].as_str().unwrap_or("");let y=v["file_id"].as_str().unwrap_or("");
 if key(x)&&key(y){json!([x,y]).to_string()}else{String::new()}
}
fn kind(s:&str)->bool{["app","project","package","learning_collection","cli_tool","script","archive","unknown","component","resource","environment"].contains(&s)}
fn audit(c:&Connection,k:&str,p:&str,w:&str,n:i64)->R<()>{
 c.execute("INSERT INTO audit(k,path,reason,seq) VALUES(?,?,?,?)",params![k,p,w,n]).map_err(e)?;Ok(())
}
pub fn pin(c:&mut Connection,k:&str,p:&str,n:i64,label:&str)->R<V>{
 if !key(k)||!rel(p)||!kind(label){return Err("invalid pin".into())}
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;
 let a:Option<(String,i64,i64)>=t.query_row("SELECT identity,current.seq,root.seq FROM current JOIN root USING(k) WHERE k=? AND path=?",params![k,p],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(e)?;
 let Some((target,s,current))=a else{return Err("candidate not yet observed".into())};if s!=n||s!=current||target.is_empty(){return Err("stale observation or unverifiable identity; not pinned".into())}
 t.execute("INSERT INTO pin(k,path,identity,kind) VALUES(?,?,?,?) ON CONFLICT(k,path,identity) DO UPDATE SET kind=excluded.kind",params![k,p,target,label]).map_err(e)?;
 t.execute("DELETE FROM attention WHERE k=? AND path=? AND identity=?",params![k,p,target]).map_err(e)?;
 audit(&t,k,p,"explicit_pin",n)?;t.commit().map_err(e)?;Ok(json!({"pinned":true,"kind":label,"scan_seq":n}))
}
fn coverage_summary(cov:&[V])->R<V>{
 let mut counts=BTreeMap::new();
 for item in cov{let k=field(item,"status")?;if !key(k){return Err("unrecognized coverage status".into())};*counts.entry(k).or_insert(0usize)+=1}
 Ok(json!(counts))
}
fn outcome(c:&Connection,k:&str,status:&str,coverage:&V,advanced:bool)->R<()>{
 c.execute("INSERT INTO scope_status VALUES(?,?,?,?) ON CONFLICT(k) DO UPDATE SET status=excluded.status,coverage=excluded.coverage,advanced=excluded.advanced",params![k,status,coverage.to_string(),advanced]).map_err(e)?;Ok(())
}
pub fn view(c:&Connection,k:&str)->R<V>{
 // All three SELECTs describe one immutable WAL read snapshot. Never combine
 // a pre-rescan status with post-rescan objects when the GUI has a writer.
 let tx=c.unchecked_transaction().map_err(e)?;
 let report=view_in_snapshot(&tx,k)?;
 tx.commit().map_err(e)?;
 Ok(report)
}
fn view_in_snapshot(c:&Connection,k:&str)->R<V>{
 if !key(k){return Err("invalid scope".into())}
 let status:Option<(String,String,bool)>=c.query_row("SELECT status,coverage,advanced FROM scope_status WHERE k=?",[k],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(e)?;
 let (status,coverage,advanced)=status.unwrap_or(("not_scanned".into(),"{}".into(),false));
 let seq:Option<i64>=c.query_row("SELECT seq FROM root WHERE k=?",[k],|r|r.get(0)).optional().map_err(e)?;
 let mut query=c.prepare("SELECT c.path,c.kind,c.delivery,c.seq,p.kind,a.reason FROM current c LEFT JOIN pin p ON p.k=c.k AND p.path=c.path AND p.identity=c.identity LEFT JOIN attention a ON a.k=c.k AND a.path=c.path AND a.identity=c.identity WHERE c.k=? ORDER BY c.path").map_err(e)?;
 let mut stmt=query.query([k]).map_err(e)?;let mut all=Vec::new();
 while let Some(r)=stmt.next().map_err(e)?{
  let path:String=r.get(0).map_err(e)?;let suggested:String=r.get(1).map_err(e)?;let delivery:String=r.get(2).map_err(e)?;
  let last:i64=r.get(3).map_err(e)?;let locked:Option<String>=r.get(4).map_err(e)?;let reason:Option<String>=r.get(5).map_err(e)?;
  let state=if !advanced{"retained_from_last_success"}else if seq==Some(last){"observed"}else{"not_observed_this_round"};
  all.push(json!({"path":path,"suggested_kind":suggested,"kind":locked.as_deref().unwrap_or(&suggested),"delivery_form":delivery,"override_retained":locked.is_some(),"requires_review":reason.is_some(),"review_reasons":reason.iter().collect::<Vec<_>>(),"last_seen_seq":last,"scope_state":state}));
 }
 Ok(json!({"status":status,"scope_state":status,"baseline_seq":seq,"baseline_advanced":advanced,"coverage":serde_json::from_str::<V>(&coverage).map_err(e)?,"last_successful_retained":!advanced&&seq.is_some(),"candidates":all,"relations":relations::load(c,k,seq,advanced)?,"recognition":projection::read(c,k)?}))
}
// No commands, scripts, names of private arguments or metadata text are persisted.
pub fn ingest(c:&mut Connection,k:&str,scan:&V,recognized:&V)->R<V>{ingest_with_commit(c,k,scan,recognized,|_|Ok(()))}
/// Atomically add the native staging projection, when the caller owns the same catalog.
pub fn ingest_with_commit<F:FnOnce(&rusqlite::Transaction)->R<()>>(c:&mut Connection,k:&str,scan:&V,recognized:&V,hook:F)->R<V>{
 ingest_with_coverage_policy(c,k,scan,recognized,true,hook)
}
/// Schema-safe native caller passes the validated optional source receipt, never synthetic filesystem errors.
pub fn ingest_with_coverage_policy<F:FnOnce(&rusqlite::Transaction)->R<()>>(c:&mut Connection,k:&str,scan:&V,recognized:&V,provider_baseline_eligible:bool,hook:F)->R<V>{
 if !key(k)||scan["schema_version"]!="1.0"||recognized["schema_version"]!="1.0"{return Err("schema/root mismatch".into())}
 let status=field(&scan["run"],"status")?;if !["completed","failed","offline","canceled","limited"].contains(&status){return Err("unrecognized status".into())}let cov=scan["coverage"].as_array().ok_or_else(||e(0))?;
 let filesystem_comparable=cov.iter().all(|v|match (v["status"].as_str(),v["reason"].as_str()){
   (Some("completed"),_)=>true,
   (Some("excluded"),Some("git_objects_not_traversed"|"dependency_or_build_boundary"|"protected_application_directory"))=>true,
   _=>false,
 });
 if !provider_baseline_eligible||status!="completed"||!filesystem_comparable{
  let s=if status=="completed"{"partial"}else{status};
  let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;outcome(&t,k,s,&coverage_summary(cov)?,false)?;hook(&t)?;t.commit().map_err(e)?;
  return Ok(json!({"advanced":false,"reason":if status=="completed"&&filesystem_comparable&&!provider_baseline_eligible{"requested_provider_incomplete"}else{"run_not_completely_observed"},"status":s}))
 }
 let mut obs=BTreeMap::new();for v in scan["observations"].as_array().ok_or_else(||e(0))?{
  let p=field(v,"path")?;if !rel(p)||obs.insert(p,v).is_some(){return Err("invalid observation path".into())}
 }
 let stamp=id(&obs.get(".").ok_or_else(||e(0))?["identity"]);if stamp.is_empty(){return Err("root identity unverifiable".into())}
 if !cov.iter().any(|v|v["path"]=="."&&v["status"]=="completed"){return Err("root coverage missing".into())}
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;
 let base:Option<(String,i64)>=t.query_row("SELECT stamp,seq FROM root WHERE k=?",[k],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(e)?;
 if base.as_ref().is_some_and(|x|x.0!=stamp){return Err("root identity changed; baseline retained".into())}
 let prev=base.map(|b|b.1).unwrap_or(0);let n=prev+1;
 let mut seen=BTreeSet::new();let mut rows=Vec::new();
 let mut items=recognized["candidates"].as_array().ok_or_else(||e(0))?.clone();
 let emitted:BTreeSet<_>=items.iter().filter_map(|x|x["path"].as_str().map(str::to_owned)).collect();
 let mut oldpins=t.prepare("SELECT DISTINCT path FROM pin WHERE k=?").map_err(e)?;
 let paths=oldpins.query_map([k],|r|r.get::<_,String>(0)).map_err(e)?.collect::<Result<Vec<_>,_>>().map_err(e)?;drop(oldpins);
 for p in paths{
  if !emitted.contains(&p){if let Some(o)=obs.get(p.as_str()){
   // User pin history makes its observed path a review location, not a proof of new class.
   items.push(json!({"path":p,"kind":"unknown","delivery_form":"unknown","tier":"pending_review","identity":o["identity"],"entries":[]}));
  }}
 }
 for v in &items {
  let p=field(v,"path")?;if !seen.insert(p){return Err("duplicate candidate".into())};let o=obs.get(p).ok_or_else(||"candidate missing from scan".to_owned())?;
  let target=id(&o["identity"]);if !v["identity"].is_null()&&target!=id(&v["identity"]){return Err("candidate identity mismatch".into())}
  let suggested=field(v,"kind")?;let delivery=field(v,"delivery_form")?;if !kind(suggested)||!key(delivery){return Err("unknown enumeration".into())}
  let mut modes=BTreeSet::new();if let Some(m)=o["details"]["entry_mode"].as_str(){if key(m){modes.insert(m);}}
  for entry in v["entries"].as_array().into_iter().flatten(){
   if let Some(o)=entry["path"].as_str().and_then(|p|obs.get(p)){
    if let Some(m)=o["details"]["entry_mode"].as_str(){if key(m){modes.insert(m);}}
   }
  }
  let mode=json!(modes).to_string();
  let old:Option<(String,String,String,String)>=t.query_row("SELECT identity,kind,delivery,mode FROM current WHERE k=? AND path=?",params![k,p],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(e)?;
  let lock:Option<String>=if target.is_empty(){None}else{t.query_row("SELECT kind FROM pin WHERE k=? AND path=? AND identity=?",params![k,p,target],|r|r.get(0)).optional().map_err(e)?};
  let reason=match old.as_ref(){None=>"new",Some((a,_,_,_)) if target.is_empty()||a.is_empty()=>"identity_unverified",
   Some((a,_,_,_)) if a!=&target=>"identity_replaced",Some((_,b,d,m)) if b!=suggested||d!=delivery||m!=&mode=>"reclassified",_=>"unchanged"};
  let stage_reason=if matches!(reason,"identity_unverified"|"identity_replaced"|"reclassified"){Some(reason)}else if reason=="new"&&v["tier"]=="pending_review"&&lock.is_none(){Some("rule_requires_review")}else{None};
  if let Some(pending_reason)=stage_reason{
   t.execute("INSERT INTO attention VALUES(?,?,?,?) ON CONFLICT(k,path,identity) DO UPDATE SET reason=excluded.reason",params![k,p,target,pending_reason]).map_err(e)?;
  }
  let pending:Option<String>=t.query_row("SELECT reason FROM attention WHERE k=? AND path=? AND identity=?",params![k,p,target],|r|r.get(0)).optional().map_err(e)?;
  let review=pending.is_some()||v["tier"]=="pending_review";
  if reason!="unchanged"{audit(&t,k,p,reason,n)?}
  t.execute("INSERT INTO current VALUES(?,?,?,?,?,?,?) ON CONFLICT(k,path) DO UPDATE SET identity=excluded.identity,kind=excluded.kind,delivery=excluded.delivery,mode=excluded.mode,seq=excluded.seq",params![k,p,target,suggested,delivery,mode,n]).map_err(e)?;
  rows.push(json!({"path":p,"event":reason,"suggested_kind":suggested,"effective_kind":lock.as_deref().unwrap_or(suggested),"manual_lock":lock.is_some(),"requires_review":review,"open_review":pending}));
 }
 t.execute("INSERT INTO root VALUES(?,?,?) ON CONFLICT(k) DO UPDATE SET seq=excluded.seq",params![k,stamp,n]).map_err(e)?;
 let relation_input=match recognized.get("relation_evidence"){None=>&[][..],Some(v)=>v.as_array().ok_or_else(||e(0))?.as_slice()};
 relations::persist(&t,k,n,relation_input,&obs)?;
 projection::replace(&t,k,recognized)?;
 outcome(&t,k,"completed",&coverage_summary(cov)?,true)?;hook(&t)?;t.commit().map_err(e)?;Ok(json!({"advanced":true,"scan_seq":n,"previous_seq":prev,"candidates":rows,"unobserved_history":"retained; no removal inferred"}))
}

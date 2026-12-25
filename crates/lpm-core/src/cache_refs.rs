//! V91 read-only cross-scope declared cache references. Trust only receipts
//! made during explicitly selected actual scans; re-open exact named observed
//! objects, never a path parsed from .links. Formal edges use the V90 transaction.
use super::*;
use std::{collections::{BTreeMap,BTreeSet},path::PathBuf,time::{Instant,Duration}};
use pandian_scanner::playwright_cache::{path_key,supported_payload};
const ADAPTER:&str="playwright_ffmpeg_registry_v91";
const CAP:usize=1024*1024;
fn bad()->CoreError{err("ERR_VALIDATION","请选择不超过8个已登记扫描范围及其当前扫描代")}
fn stale()->CoreError{err("ERR_STALE_REVISION","缓存引用证据、范围或台账已变化，请重新扫描核对")}
fn scope_unknown()->CoreError{err("ERR_CACHE_REFERENCE_UNKNOWN","声明引用证据不完整、超限或身份变化；没有写入关系")}
fn token(v:&Value)->R<&str>{v.as_str().filter(|x|!x.is_empty()&&x.len()<=128&&x.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn s<'a>(v:&'a Value,k:&str)->R<&'a str>{v[k].as_str().filter(|x|!x.is_empty()).ok_or_else(bad)}
fn keys(v:&Value,ks:&[&str])->R<()>{if v.as_object().is_none_or(|m|m.keys().any(|k|!ks.contains(&k.as_str()))){Err(bad())}else{Ok(())}}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn norm(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn inside(p:&str,r:&str)->bool{let(p,r)=(norm(p),norm(r));p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|x|x.starts_with('/'))}
fn rel(p:&str)->bool{p=="."||pandian_native_catalog_bridge::relation_evidence::relation_path(p)}
fn at(root:&str,p:&str)->R<PathBuf>{if !rel(p)||!Path::new(root).is_absolute(){return Err(bad())}Ok(if p=="."{PathBuf::from(root)}else{Path::new(root).join(p)})}
fn label(root:&str,p:&str)->R<String>{Ok(at(root,p)?.to_str().ok_or_else(bad)?.replace('\\',"/"))}
fn digest(v:&Value)->String{format!("{:x}",Sha256::digest(json!([ADAPTER,v]).to_string().as_bytes()))}
struct Budget{used:usize,start:Instant}
impl Budget{fn new()->Self{Self{used:0,start:Instant::now()}}fn check(&self)->R<()>{if self.start.elapsed()>Duration::from_secs(1)||self.used>CAP{return Err(scope_unknown())}Ok(())}fn charge(&mut self,n:usize)->R<()>{self.used=self.used.saturating_add(n);self.check()}}
fn busy(c:&Connection)->R<bool>{Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get(0))?)}
struct Scope{rid:String,sid:String,root:String,volume:String,proof:Value}
fn current(c:&Connection,data:&Path,rid:&str,sid:&str)->R<Scope>{
 let(root,vol,depth,baseline,ex):(String,Option<String>,u8,Option<String>,String)=c.query_row("SELECT path,volume_id,max_depth,last_baseline_scan_id,exclude_patterns_json FROM scan_roots WHERE id=? AND is_enabled=1",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(scope_unknown)?;
 let volume=vol.ok_or_else(scope_unknown)?;if baseline.as_deref()!=Some(sid)||!serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty()){return Err(scope_unknown())}
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;if latest.as_deref()!=Some(sid){return Err(scope_unknown())}
 if !c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status='completed') AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status!='completed')",params![sid,rid],|r|r.get::<_,bool>(0))?{return Err(scope_unknown())}
 let exe=std::env::current_exe().map_err(|_|bad())?;for p in [data,exe.parent().ok_or_else(bad)?]{let p=p.to_str().ok_or_else(bad)?;if inside(&root,p)||inside(p,&root){return Err(scope_unknown())}}
 let raw:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.playwright_cache_evidence_v91') AS BLOB))<=524288 THEN json_extract(summary_json,'$.playwright_cache_evidence_v91') END FROM scan_sessions WHERE id=? AND status='completed' AND json_extract(summary_json,'$.baseline_advanced')=1",[sid],|r|r.get(0)).optional()?.flatten();
 let proof:Value=serde_json::from_str(&raw.ok_or_else(scope_unknown)?).map_err(|_|scope_unknown())?;
 if proof["adapter"]!=ADAPTER||proof["state"]!="observed"||proof["platform_payload"].as_str()!=supported_payload()||proof["root_identity"]["volume_id"]!=volume||proof["scan_depth"]!=depth||pandian_scanner::observe_item_identity(Path::new(&root)).as_ref()!=Some(&proof["root_identity"]){return Err(scope_unknown())}
 for k in ["packages","links","caches"]{if proof[k].as_array().is_none_or(|v|v.len()>128){return Err(scope_unknown())}}
 Ok(Scope{rid:rid.into(),sid:sid.into(),root,volume,proof})
}
fn ident(scp:&Scope,id:&Value)->bool{id["volume_id"]==scp.volume&&id["file_id"].as_str().is_some_and(|v|!v.is_empty()&&v.len()<=256)}
fn dir(scp:&Scope,path:&str,id:&Value,b:&Budget)->R<()>{b.check()?;if !ident(scp,id)||pandian_scanner::observe_item_identity(&at(&scp.root,path)?).as_ref()!=Some(id){return Err(scope_unknown())}b.check()}
fn file(scp:&Scope,receipt:&Value,max:usize,b:&mut Budget)->R<()>{
 let size=receipt["size"].as_u64().filter(|v|*v<=max as u64).ok_or_else(scope_unknown)? as usize;b.charge(size.max(1).saturating_add(1))?;
 if !ident(scp,&receipt["identity"])||pandian_scanner::observe_file_receipt(&at(&scp.root,s(receipt,"path")?)?,size.max(1)).is_none_or(|v|v["identity"]!=receipt["identity"]||v["size"]!=receipt["size"]||v["sha256"]!=receipt["sha256"]){return Err(scope_unknown())}b.check()
}
fn joined(scp:&Scope,v:&Value,kind:&str,b:&mut Budget)->R<Value>{
 let mut x=v.clone();
 match kind{
 "package"=>{let base=s(v,"base")?;dir(scp,base,&v["identity"],b)?;file(scp,&v["package_receipt"],65536,b)?;file(scp,&v["descriptor_receipt"],65536,b)?;
 let path=label(&scp.root,base)?;if path_key(&path).as_deref()!=v["package_key"].as_str(){return Err(scope_unknown())}x["absolute"]=json!(path);
 },
 "link"=>{dir(scp,s(v,"cache_base")?,&v["cache_identity"],b)?;dir(scp,s(v,"links_dir")?,&v["links_identity"],b)?;file(scp,&v["index_receipt"],4096,b)?;x["absolute"]=json!(label(&scp.root,s(&v["index_receipt"],"path")?)?);},
 "cache"=>{dir(scp,s(v,"cache_base")?,&v["cache_identity"],b)?;dir(scp,s(v,"deployment")?,&v["deployment_identity"],b)?;file(scp,&v["marker_receipt"],1,b)?;if v["marker_receipt"]["size"]!=0||!ident(scp,&v["payload_identity"]){return Err(scope_unknown())}
 let path=at(&scp.root,s(v,"payload")?)?;
 let stamp=pandian_scanner::observe_resource_stamp(&path).ok_or_else(scope_unknown)?;if stamp["identity"]!=v["payload_identity"]||stamp["size_bytes"]!=v["payload_size"]{return Err(scope_unknown())}
 x["absolute"]=json!(label(&scp.root,s(v,"payload")?)?);x["deployment_absolute"]=json!(label(&scp.root,s(v,"deployment")?)?);
 },_=>return Err(bad())}
 x["scope"]=json!({"root_id":scp.rid,"session_id":scp.sid,"root":scp.root,"root_identity":scp.proof["root_identity"]});b.check()?;Ok(x)
}
fn candidate_options(c:&Connection,data:&Path,item:&Value,source:bool)->R<Vec<Value>>{
 let (path,id,scope)=if source{(s(&item["package"],"absolute")?,&item["package"]["identity"],&item["package"]["scope"])}else{(s(&item["cache"],"absolute")?,&item["cache"]["payload_identity"],&item["cache"]["scope"])};
 let cache_dir=if source{path}else{s(&item["cache"],"deployment_absolute")?};let cache_id=if source{id}else{&item["cache"]["deployment_identity"]};
 let mut q=c.prepare("SELECT a.id,d.id,e.id FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.archive_status='active' AND d.is_archived=0 AND d.volume_id=?1 AND ((replace(d.canonical_path,char(92),'/')=?2 COLLATE NOCASE AND d.root_dir_file_id=?3) OR (replace(d.canonical_path,char(92),'/')=?4 COLLATE NOCASE AND d.root_dir_file_id=?5)) AND e.role IN ('primary','secondary','api','cli','train') AND e.kind IN ('script','executable') ORDER BY e.id LIMIT 9")?;
 let raw=q.query_map(params![s(id,"volume_id")?,path,s(id,"file_id")?,cache_dir,s(cache_id,"file_id")?],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if raw.len()>8{return Ok(vec![])}
 let mut out=vec![];for (a,d,e) in raw{
   let selection=json!({"asset_id":a,"deployment_id":d,"entrypoint_id":e,"root_id":scope["root_id"],"session_id":scope["session_id"]});
   let Ok(endpoint)=crate::shared_dependency::endpoint(c,data,&selection,false)else{continue};
   let valid=if source{norm(s(&endpoint,"path")?)==norm(path)&&endpoint["deployment_identity"]==*id}else{norm(s(&endpoint,"entry_path")?)==norm(path)&&endpoint["entry_identity"]==*id&&endpoint["entry_locked"]==true&&endpoint["entry_identity_basis"]=="registered_entry_identity"};
   if valid{out.push(json!({"selection":selection,"name":endpoint["name"],"path":endpoint["path"],"entry_path":endpoint["entry_path"],"entry_identity_basis":endpoint["entry_identity_basis"]}))}
 }Ok(out)
}
fn collect(c:&Connection,data:&Path,p:&Value,options:bool)->R<Value>{
 keys(p,&["scopes","expected_revision","include_local_labels"])?;if p["include_local_labels"]!=true{return Err(bad())}
 let revision=rev(c)?;if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 if busy(c)?{return Err(scope_unknown())}
 let req=p["scopes"].as_array().filter(|v|(1..=8).contains(&v.len())).ok_or_else(bad)?;
 let mut seen=BTreeSet::new();let mut states=vec![];let mut packages=vec![];let mut links=vec![];let mut caches=vec![];let mut unknowns=0usize;let mut b=Budget::new();
 for x in req{
  keys(x,&["root_id","session_id"])?;let(rid,sid)=(token(&x["root_id"])?,token(&x["session_id"])?);if !seen.insert(rid){return Err(bad())}b.check()?;
  let Ok(scp)=current(c,data,rid,sid)else{states.push(json!({"root_id":rid,"session_id":sid,"state":"unknown_scope"}));unknowns+=1;continue};
  let mut current_caches=BTreeSet::new();let mut state_unknown=scp.proof["unknown"].as_u64().unwrap_or(0).min(384) as usize;
  for(kind,rows,out)in [("package",&scp.proof["packages"],&mut packages),("cache",&scp.proof["caches"],&mut caches),("link",&scp.proof["links"],&mut links)]{
   for v in rows.as_array().ok_or_else(scope_unknown)?{
    if kind=="link"&&!current_caches.contains(&json!([v["cache_base"],v["cache_identity"]]).to_string()){state_unknown+=1;continue}
    match joined(&scp,v,kind,&mut b){Ok(r)=>{if kind=="cache"{current_caches.insert(json!([r["cache_base"],r["cache_identity"]]).to_string());}out.push(r)},Err(_)=>state_unknown+=1};b.check()?;}
  }
  if pandian_scanner::observe_item_identity(Path::new(&scp.root)).as_ref()!=Some(&scp.proof["root_identity"]){return Err(scope_unknown())}
  states.push(json!({"root_id":rid,"session_id":sid,"state":if state_unknown==0{"observed"}else{"some_unknown"},"unknown":state_unknown}));unknowns+=state_unknown;
 }
 let mut package_index:BTreeMap<String,Vec<&Value>>=BTreeMap::new();for p in &packages{package_index.entry(s(p,"package_key")?.into()).or_default().push(p)}
 let mut cache_index:BTreeMap<String,Vec<&Value>>=BTreeMap::new();for p in &caches{let key=json!([p["scope"]["root_id"],p["scope"]["session_id"],p["cache_identity"],p["revision"]]).to_string();cache_index.entry(key).or_default().push(p)}
 let mut dedup=BTreeSet::new();let mut physical=BTreeSet::new();let mut items=vec![];
 for l in links{
  b.check()?;let Some(ps)=package_index.get(s(&l,"target_key")?)else{unknowns+=1;continue};let [p]=ps.as_slice()else{unknowns+=1;continue};
  let key=json!([l["scope"]["root_id"],l["scope"]["session_id"],l["cache_identity"],p["descriptor"]["revision"]]).to_string();
  let Some(cs)=cache_index.get(&key)else{unknowns+=1;continue};let [cache]=cs.as_slice()else{unknowns+=1;continue};
  if cache["cache_base"]!=l["cache_base"]{unknowns+=1;continue}
  let dedup_key=json!([p["identity"],cache["deployment_identity"],cache["payload_identity"]]).to_string();
  if !dedup.insert(dedup_key){continue}
  physical.insert(cache["payload_identity"].to_string());if items.len()>=128{return Err(scope_unknown())}
  let proof=json!({"adapter":ADAPTER,"source_kind":"observed_package_cache_index_and_marker","relation":"declared_cache_reference","package":p,"index":l,"cache":cache,"runtime_verified":false,"ownership_inferred":false});
  let mut item=proof.clone();item["proposal_id"]=json!(digest(&proof));
  if options{let a=candidate_options(c,data,&item,true)?;let bchoices=candidate_options(c,data,&item,false)?;item["source_choices"]=json!(a);item["target_choices"]=json!(bchoices);item["can_confirm"]=json!(!a.is_empty()&&!bchoices.is_empty());}
  items.push(item)
 }
 b.check()?;Ok(json!({"revision":revision,"state":if unknowns>0{"some_unknown"}else{"observed"},"scopes":states,"items":items,"unique_physical_cache_objects":physical.len(),"unknown_count":unknowns,"read_budget_reserved_bytes":b.used,"runtime_verified":false,"auto_registration":false}))
}
pub fn status(data:&Path,p:&Value)->R<Value>{let c=connection(data,false)?;let t=c.unchecked_transaction()?;collect(&t,data,p,true)}
/// Called inside each V90 plan (read-only preview, before snapshot, and
/// immediate write transaction). Candidate proof is rebound to exact selected
/// identities and current scan/revision, never accepted from GUI payload.
pub(crate) fn verify_binding(c:&Connection,data:&Path,req:&Value,source:&Value,target:&Value)->R<Value>{
 keys(req,&["scopes","proposal_id"])?;let id=s(req,"proposal_id")?;if id.len()!=64||!id.bytes().all(|b|b.is_ascii_hexdigit()){return Err(bad())}
 let result=collect(c,data,&json!({"scopes":req["scopes"],"expected_revision":rev(c)?,"include_local_labels":true}),false)?;
 let candidates=result["items"].as_array().ok_or_else(scope_unknown)?;let rows=candidates.iter().filter(|x|x["proposal_id"]==id).collect::<Vec<_>>();let [row]=rows.as_slice()else{return Err(stale())};
 let a=&row["package"];let b=&row["cache"];
 if norm(s(source,"path")?)!=norm(s(a,"absolute")?)||source["deployment_identity"]!=a["identity"]||source["scope"]["root_id"]!=a["scope"]["root_id"]||source["scope"]["session_id"]!=a["scope"]["session_id"]||norm(s(target,"entry_path")?)!=norm(s(b,"absolute")?)||target["entry_identity"]!=b["payload_identity"]||target["scope"]["root_id"]!=b["scope"]["root_id"]||target["scope"]["session_id"]!=b["scope"]["session_id"]||target["entry_locked"]!=true{return Err(stale())}
 Ok((*row).clone())
}

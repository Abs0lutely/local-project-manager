//! R19: retained archive resources, exact physical identity, explicit user
//! registration, and a bounded byte-proved relation to a registered deployment.
//! No extraction, execution, inferred deletion/reclaim, or arbitrary path input.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX:usize=64;const MAX_ALIASES:usize=128;
fn bad()->CoreError{err("ERR_VALIDATION","归档登记范围或参数无效")}
fn stale()->CoreError{err("ERR_STALE_REVISION","归档、部署、范围或原台账已变化；重新完整扫描及预览")}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn digest(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn rel(p:&str)->bool{p!="."&&pandian_native_catalog_bridge::relation_evidence::relation_path(p)}
fn archive(p:&str)->bool{rel(p)&&matches!(Path::new(p).extension().and_then(|s|s.to_str()).map(str::to_ascii_lowercase).as_deref(),Some("zip"|"7z"|"rar"))}
fn ident(v:&Value,volume:&str)->bool{v["volume_id"]==volume&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn token(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn keys(p:&Value,k:&[&str])->R<()>{if p.as_object().is_none_or(|v|v.len()!=k.len()||v.keys().any(|x|!k.contains(&x.as_str()))){Err(bad())}else{Ok(())}}
fn abs(root:&str,p:&str)->String{Path::new(root).join(p).to_string_lossy().replace('\\',"/")}
fn pathkey(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|v|v.0)}
fn leaf(p:&str)->&str{p.rsplit('/').next().unwrap_or(p)}
fn bounded_link(root:&Path,idx:&BTreeMap<&str,&Value>,cov:&pandian_native_catalog_bridge::relation_evidence::Coverage,rec:&Value,arc:&Value,edge:&Value,volume:&str)->Option<Value>{
 let target=edge["to"].as_str().filter(|p|rel(p)&&cov.contains(p))?;
 let o=idx.get(target)?;if o["kind"]!="directory"||o["identity"]!=edge["to_identity"]||!ident(&o["identity"],volume){return None}
 if arc["format"]!="zip"||arc["health_status"]!="complete"||arc["payload_verified"]!=true{return None}
 // The exact same-scan recognized project, never an arbitrary association
 // inferred from the archive filename or user-supplied destination.
 if !rec["candidates"].as_array()?.iter().any(|r|r["path"]==target&&r["identity"]==o["identity"]&&r["kind"]=="project"&&r["tier"]=="auto_recommended"&&r["owner"].is_null()){return None}
 let members=arc["members"].as_array().filter(|v|(2..=32).contains(&v.len()))?;
 let children=idx.iter().filter(|(p,_)|parent(p)==target).collect::<Vec<_>>();
 if children.len()!=members.len()||children.iter().any(|(_,o)|o["kind"]!="file"){return None}
 let mut matching=Vec::new();
 for m in members{
   let name=m["name"].as_str().filter(|p|rel(p)&&!p.contains('/'))?;let path=format!("{target}/{name}");
   let item=idx.get(path.as_str()).filter(|o|o["kind"]=="file"&&o["size_bytes"]==m["size"]&&ident(&o["identity"],volume)&&cov.contains(&path))?;
   let witness=pandian_scanner::observe_file_receipt(&root.join(&path),65536)?;
   if witness["identity"]!=item["identity"]||witness["size"]!=m["size"]||witness["sha256"]!=m["sha256"]{return None}
   matching.push(json!({"path":path,"identity":item["identity"],"size":m["size"],"sha256":m["sha256"]}));
 }
 Some(json!({"target":target,"target_identity":o["identity"],"members":matching,"basis":"flat_zip_exact_member_bytes_same_scan","payload_verified":true}))
}
pub(crate) fn projection(root:&Path,snapshot:&Value,rec:&Value,relations:&Value,volume:&str,depth:u8)->Value{
 let mut out=json!({"version":1,"state":"unavailable","items":[],"root_identity":null,"depth":depth,"withheld":0});
 if snapshot["run"]["status"]!="completed"{return out}
 let Some(obs)=snapshot["observations"].as_array()else{return out};let Some(cov)=snapshot["coverage"].as_array()else{return out};
 if !cov.iter().all(|r|r["status"]=="completed"||(r["status"]=="excluded"&&r["reason"]=="git_objects_not_traversed")){return out}
 let covered=pandian_native_catalog_bridge::relation_evidence::Coverage::new(cov);
 let idx=obs.iter().filter_map(|o|Some((o["path"].as_str()?,o))).collect::<BTreeMap<_,_>>();
 let Some(anchor)=idx.get(".").map(|o|o["identity"].clone()).filter(|v|ident(v,volume))else{return out};out["root_identity"]=anchor;
 let mut groups:BTreeMap<String,Value>=BTreeMap::new();let mut withheld=0usize;let mut aliases=0usize;let mut total_read=0u64;let clock=std::time::Instant::now();
 for (&path,o) in &idx{
   if o["kind"]!="file"||!archive(path){continue}
   if !covered.contains(path)||!ident(&o["identity"],volume)||aliases>=MAX_ALIASES||clock.elapsed()>Duration::from_secs(3){withheld+=1;continue}
   let file=o["identity"]["file_id"].as_str().unwrap().to_owned();
   if groups.len()>=MAX&&!groups.contains_key(&file){withheld+=1;continue}
   let size=o["size_bytes"].as_u64().unwrap_or(u64::MAX);
   if size<=4*1024*1024{total_read=total_read.saturating_add(size);if total_read>16*1024*1024{withheld+=1;continue}}
   let Some(arc)=pandian_scanner::observe_archive_receipt(&root.join(path)).filter(|a|a["stamp"]["identity"]==o["identity"]&&a["stamp"]["size_bytes"]==o["size_bytes"])else{withheld+=1;continue};
   let edges=relations["edges"].as_array().into_iter().flatten().filter(|e|e["kind"]=="archive_of"&&e["from"]==path&&e["from_identity"]==o["identity"]).collect::<Vec<_>>();
   let link=if let [e]=edges.as_slice(){bounded_link(root,&idx,&covered,rec,&arc,e,volume)}else{None};
   let g=groups.entry(file).or_insert_with(||json!({"receipt":arc,"aliases":[],"linked":link,"link_uncertain":!edges.is_empty()&&link.is_none()}));
   if g["receipt"]!=arc||g["linked"]!=json!(link)||g["link_uncertain"]!=json!(!edges.is_empty()&&link.is_none()){withheld+=1;continue}
   g["aliases"].as_array_mut().unwrap().push(json!(path));aliases+=1;
 }
 let mut result=Vec::new();
 for (_,g) in groups{if g["receipt"]["stamp"]["link_count"].as_u64().unwrap_or(0)<g["aliases"].as_array().unwrap().len() as u64{withheld+=1;continue}result.push(g);}
 if json!(result).to_string().len()>512*1024{return out}
 out["state"]=json!(if withheld==0{"complete"}else{"partial"});out["items"]=json!(result);out["withheld"]=json!(withheld);out
}
struct Ctx{rid:String,sid:String,root:String,volume:String,rev:i64,proof:Value,available:bool}
fn context(c:&Connection,p:&Value)->R<Ctx>{
 let rid=token(&p["root_id"])?;let sid=token(&p["session_id"])?;
 let (root,volume,enabled,baseline,depth,ex):(String,Option<String>,bool,Option<String>,u8,String)=c.query_row("SELECT path,volume_id,is_enabled,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(bad)?;
 let (status,raw):(String,Option<String>)=c.query_row("SELECT s.status,CASE WHEN length(CAST(json_extract(s.summary_json,'$.archive_evidence_v71') AS BLOB))<=528384 THEN json_extract(s.summary_json,'$.archive_evidence_v71') END FROM scan_sessions s WHERE s.id=?1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?2)",params![sid,rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(bad)?;
 let proof=match raw{Some(v)=>serde_json::from_str(&v).map_err(|_|bad())?,None=>Value::Null};let volume=volume.unwrap_or_default();
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 let rev=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let active:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')",[],|r|r.get(0))?;
 let rules:i64=c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get(0))?;
 let version:i64=c.pragma_query_value(None,"user_version",|r|r.get(0))?;
 let available=version>=4&&enabled&&active==0&&rules==0&&Path::new(&root).is_absolute()&&baseline.as_deref()==Some(sid)&&latest.as_deref()==Some(sid)&&status=="completed"&&proof["version"]==1&&proof["state"]=="complete"&&proof["depth"]==depth&&ident(&proof["root_identity"],&volume)&&serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty());
 Ok(Ctx{rid:rid.into(),sid:sid.into(),root,volume,rev,proof,available})
}
fn groups(ctx:&Ctx)->R<&[Value]>{if ctx.proof.is_null(){return Ok(&[])}ctx.proof["items"].as_array().filter(|v|v.len()<=MAX).map(|v|v.as_slice()).ok_or_else(bad)}
fn paths(g:&Value)->R<Vec<&str>>{g["aliases"].as_array().filter(|v|!v.is_empty()&&v.len()<=MAX_ALIASES).ok_or_else(bad)?.iter().map(|r|r.as_str().filter(|p|archive(p)).ok_or_else(bad)).collect()}
fn linked(c:&Connection,ctx:&Ctx,g:&Value)->R<Option<(String,String)>>{
 if g["linked"].is_null(){return Ok(None)}
 let e=&g["linked"];let path=e["target"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;
 if !ident(&e["target_identity"],&ctx.volume){return Err(bad())}
 let mut q=c.prepare("SELECT d.id,d.asset_id FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.canonical_path=? AND d.volume_id=? AND d.root_dir_file_id=? AND a.kind='project' LIMIT 2")?;
 let rows=q.query_map(params![abs(&ctx.root,path),ctx.volume,e["target_identity"]["file_id"].as_str()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [(did,aid)]=rows.as_slice()else{return Err(err("ERR_VALIDATION","先确认登记字节匹配的已解压项目；不会猜测归档属于哪个项目"))};Ok(Some((did.clone(),aid.clone())))
}
fn candidate_ids(c:&Connection,ctx:&Ctx,g:&Value)->R<Vec<String>>{
 let fid=g["receipt"]["stamp"]["identity"]["file_id"].as_str().ok_or_else(bad)?;
 let pin_key=format!("{}:{fid}",ctx.volume);let mut result=Vec::new();
 for p in paths(g)?{
   let full=abs(&ctx.root,p);let locked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM user_overrides WHERE (scope_type='file_id' AND scope_value=?) OR (scope_type='canonical_path' AND scope_value=?) OR json_extract(payload_json,'$.path')=?)",params![pin_key,full,full],|r|r.get(0))?;
   if locked{return Err(stale())}
   let mut q=c.prepare("SELECT id,proposed_asset_json,review_state,target_asset_id FROM discovery_candidates WHERE scan_id=? AND json_extract(proposed_asset_json,'$.path')=? LIMIT 2")?;
   let rows=q.query_map(params![ctx.sid,p],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
   // Name-only/unknown archive files may lack a classifier row; explicit
   // protected resource registration remains allowed, never app creation.
   if rows.is_empty(){continue}
   let [(id,raw,state,asset)]=rows.as_slice()else{return Err(stale())};
   let r:Value=serde_json::from_str(raw).map_err(|_|bad())?;
   if r["kind"]!="archive"||r["identity"]!=g["receipt"]["stamp"]["identity"]||!r["manual_decision"].is_null()||!r["owner"].is_null()||state!="unreviewed"||asset.is_some(){return Err(stale())}
   result.push(id.clone());
 }
 Ok(result)
}
fn registered(c:&Connection,ctx:&Ctx,g:&Value)->R<Option<String>>{
 let file=g["receipt"]["stamp"]["identity"]["file_id"].as_str().ok_or_else(bad)?;
 let full=paths(g)?.iter().map(|p|pathkey(&abs(&ctx.root,p))).collect::<BTreeSet<_>>();
 let q=c.query_row("SELECT i.resource_id,i.root_id,i.root_file_index,s.resource_type,s.protection_level,a.receipt_json,a.linked_deployment_id,a.archive_format,a.health_status,a.integrity_basis,a.payload_verified,i.size_bytes,i.observed_link_count,s.file_size_bytes FROM resource_file_identities i JOIN shared_resources s ON s.id=i.resource_id LEFT JOIN archive_package_details a ON a.resource_id=s.id WHERE i.volume_id=? AND i.file_index=?",params![ctx.volume,file],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,Option<String>>(6)?,r.get::<_,Option<String>>(7)?,r.get::<_,Option<String>>(8)?,r.get::<_,Option<String>>(9)?,r.get::<_,Option<bool>>(10)?,r.get::<_,i64>(11)?,r.get::<_,i64>(12)?,r.get::<_,Option<i64>>(13)?))).optional()?;
 if let Some((id,rid,anchor,kind,protect,raw,did,format,health,basis,payload,size,links,shared_size))=q{
   let mut stmt=c.prepare("SELECT canonical_path FROM resource_file_aliases WHERE resource_id=?")?;
   let old=stmt.query_map([&id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?.iter().map(|p|pathkey(p)).collect::<BTreeSet<_>>();
   let link=linked(c,ctx,g)?;
   if rid!=ctx.rid||json!(anchor)!=ctx.proof["root_identity"]["file_id"]||kind!="archive_package"||protect!="protected"||json!(format)!=g["receipt"]["format"]||json!(health)!=g["receipt"]["health_status"]||json!(basis)!=g["receipt"]["integrity_basis"]||json!(payload)!=g["receipt"]["payload_verified"]||json!(size)!=g["receipt"]["stamp"]["size_bytes"]||json!(links)!=g["receipt"]["stamp"]["link_count"]||shared_size!=Some(size)||raw.as_deref().and_then(|r|serde_json::from_str::<Value>(r).ok()).as_ref()!=Some(g)||old!=full||did.as_ref()!=link.as_ref().map(|v|&v.0){return Err(stale())}
   let mut e=c.prepare("SELECT source_asset_id,relation_type,link_mechanism,evidence_json FROM asset_relations WHERE target_resource_id=?")?;
   let edges=e.query_map([&id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
   match link{None if edges.is_empty()=>{},Some((did,aid)) if edges.len()==1&&edges[0].0==aid&&edges[0].1=="uses_resource"&&edges[0].2.as_deref()==Some("explicit")&&serde_json::from_str::<Value>(&edges[0].3).ok().is_some_and(|r|r[0]["deployment_id"]==did&&r[0]["archive_link"]==g["linked"])=>{},_=>return Err(stale())}
   return Ok(Some(id))
 }
 let mut stmt=c.prepare("SELECT canonical_path FROM shared_resources UNION SELECT canonical_path FROM resource_file_aliases LIMIT 8193")?;
 let known=stmt.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if known.len()>8192||known.iter().any(|p|full.contains(&pathkey(p))){return Err(stale())}
 Ok(None)
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;let c=connection(data,false)?;
 if c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0))?<4{return Ok(json!({"items":[],"historical":[],"can_register":false,"upgrade_required":true}))}
 let t=c.unchecked_transaction()?;let ctx=context(&t,p)?;let labels=p["include_local_labels"]==true;
 let mut items=Vec::new();let mut new=0usize;let mut ready=true;let mut seen=BTreeSet::new();
 for g in groups(&ctx)?{
   let (state,id)=match registered(&t,&ctx,g){Ok(Some(id))=>("registered",Some(id)),Ok(None) if candidate_ids(&t,&ctx,g).is_ok()&&linked(&t,&ctx,g).is_ok()=>("unregistered",None),Ok(None)=>("requires_confirmation_or_project",None),Err(_)=>("conflict",None)};
   if state=="unregistered"{new+=1}else if state!="registered"{ready=false}
   if let Some(id)=&id{seen.insert(id.clone());}
   let r=&g["receipt"];
   items.push(json!({"resource_id":id,"status":if ctx.available{state}else{"historical_unknown"},"name":if labels{paths(g)?.first().map(|p|leaf(p))}else{None},"aliases":if labels{g["aliases"].clone()}else{Value::Null},"format":r["format"],"health_status":r["health_status"],"integrity_basis":r["integrity_basis"],"payload_verified":r["payload_verified"],"protected":true,"logical_bytes_count_once":r["stamp"]["size_bytes"],"link_target":if labels{g["linked"]["target"].clone()}else{Value::Null},"link_state":if g["linked"].is_object(){"exact_match"}else if g["link_uncertain"]==true{"unknown"}else{"not_proven"},"reclaimable_bytes":Value::Null}));
 }
 let mut q=t.prepare("SELECT s.id,s.name,a.health_status FROM shared_resources s JOIN resource_file_identities i ON i.resource_id=s.id JOIN archive_package_details a ON a.resource_id=s.id WHERE i.root_id=? LIMIT 257")?;
 let history=q.query_map([&ctx.rid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|(id,..)|!seen.contains(id)||!ctx.available).map(|(id,name,last)|json!({"resource_id":id,"name":if labels{Some(name)}else{None},"last_health":last,"status":"unknown_current_scope","protected":true})).collect::<Vec<_>>();
 Ok(json!({"revision":ctx.rev,"items":items,"can_register":ctx.available&&ready&&new>0,"historical":history,"withheld":ctx.proof["withheld"],"disk_mutation":false,"reclaimable_bytes":Value::Null}))
}
struct Plan{new:Vec<(Value,Option<(String,String)>,Vec<String>)>,digest:String}
fn plan(c:&Connection,ctx:&Ctx,p:&Value)->R<Plan>{
 if !ctx.available||p["expected_revision"].as_i64()!=Some(ctx.rev){return Err(stale())}
 let mut new=Vec::new();
 for g in groups(ctx)?{if registered(c,ctx,g)?.is_some(){continue}new.push((g.clone(),linked(c,ctx,g)?,candidate_ids(c,ctx,g)?));}
 if new.is_empty(){return Err(bad())}let d=digest(&json!(["archive_register_v71",ctx.rid,ctx.sid,ctx.rev,ctx.proof,new]));Ok(Plan{new,digest:d})
}
fn fresh(data:&Path,ctx:&Ctx)->R<crate::discovery::ObservedRoot>{
 if !ctx.available{return Err(stale())}
 let o=crate::discovery::observe_root(data,&json!({"root_id":ctx.rid,"confirm":true}),None,crate::scan_jobs::FsBudget{requested_entries:4096,effective_entries:4096,max_ms:5000,batch_clamped:false})?;
 if o.status!="completed"||o.revision!=ctx.rev{return Err(stale())}
 let r=pandian_m1_session_evidence::collect_one(o.evidence_input(),Default::default()).map_err(|_|stale())?;
 let (edges,_)=crate::discovery::relation_projection(&o.snapshot,&r.recognition,&o.volume,&o.status,|p|pandian_scanner::observe_item_identity(&if p=="."{o.root.clone()}else{o.root.join(p)}));
 if projection(&o.root,&o.snapshot,&r.recognition,&edges,&o.volume,o.depth)!=ctx.proof{return Err(stale())}
 Ok(o)
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","expected_revision"])?;let c=connection(data,false)?;let ctx=context(&c,p)?;let plan=plan(&c,&ctx,p)?;drop(c);let _lease=fresh(data,&ctx)?;
 Ok(json!({"digest":plan.digest,"expected_revision":ctx.rev,"new_resources":plan.new.len(),"new_relations":plan.new.iter().filter(|x|x.1.is_some()).count(),"new_assets":0,"protected":true,"entries":plan.new.iter().map(|(g,_,_)|json!({"aliases":g["aliases"],"health_status":g["receipt"]["health_status"],"integrity_basis":g["receipt"]["integrity_basis"],"link_target":g["linked"]["target"]})).collect::<Vec<_>>(),"disk_mutation":false,"reclaimable_bytes":Value::Null}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","expected_revision","digest","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认仅登记并保护原始归档，不执行或移动文件"))}
 let c=connection(data,false)?;let ctx=context(&c,p)?;let pre=plan(&c,&ctx,p)?;if p["digest"]!=pre.digest{return Err(stale())}drop(c);
 let restore=catalog_snapshot(data,true)?;let _lease=fresh(data,&ctx)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let ctx=context(&t,p)?;let current=plan(&t,&ctx,p)?;if p["digest"]!=current.digest{return Err(stale())}
 let restore_ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,ctx.rev],|r|r.get(0))?;if !restore_ok{return Err(stale())}
 if pandian_scanner::observe_item_identity(Path::new(&ctx.root)).as_ref()!=Some(&ctx.proof["root_identity"]){return Err(stale())}
 // Final same-object and bounded content recheck inside the real write fence.
 for (g,_,_) in &current.new{
  for p in paths(g)?{if pandian_scanner::observe_archive_receipt(Path::new(&abs(&ctx.root,p))).as_ref()!=Some(&g["receipt"]){return Err(stale())}}
  if let Some(target)=g["linked"]["target"].as_str(){if pandian_scanner::observe_item_identity(Path::new(&abs(&ctx.root,target))).as_ref()!=Some(&g["linked"]["target_identity"]){return Err(stale())}
   for m in g["linked"]["members"].as_array().ok_or_else(bad)?{let mp=m["path"].as_str().filter(|v|rel(v)).ok_or_else(bad)?;let proof=pandian_scanner::observe_file_receipt(Path::new(&abs(&ctx.root,mp)),65536).ok_or_else(stale)?;if proof["identity"]!=m["identity"]||proof["size"]!=m["size"]||proof["sha256"]!=m["sha256"]{return Err(stale())}}
  }
 }
 let batch=uid()?;let next=ctx.rev.checked_add(1).ok_or_else(bad)?;let mut ids=Vec::new();let mut edges=Vec::new();let mut candidates=Vec::new();
 for (g,link,cids) in &current.new{
  let r=&g["receipt"];let stamp=&r["stamp"];let id=uid()?;let aliases=paths(g)?;let can=aliases[0];let size=stamp["size_bytes"].as_u64().and_then(|v|i64::try_from(v).ok()).ok_or_else(bad)?;
  t.execute("INSERT INTO shared_resources(id,name,resource_type,canonical_path,volume_id,file_size_bytes,protection_level,origin_type,created_at,updated_at) VALUES(?,?,'archive_package',?,?,?,'protected','unknown',datetime('now'),datetime('now'))",params![id,leaf(can),abs(&ctx.root,can),ctx.volume,size])?;
  t.execute("INSERT INTO resource_file_identities(resource_id,volume_id,file_index,root_id,root_file_index,source_scan_id,size_bytes,observed_link_count) VALUES(?,?,?,?,?,?,?,?)",params![id,ctx.volume,stamp["identity"]["file_id"].as_str(),ctx.rid,ctx.proof["root_identity"]["file_id"].as_str(),ctx.sid,size,stamp["link_count"].as_i64()])?;
  for p in aliases{t.execute("INSERT INTO resource_file_aliases(resource_id,canonical_path,relative_path) VALUES(?,?,?)",params![id,abs(&ctx.root,p),p])?;}
  t.execute("INSERT INTO archive_package_details(resource_id,archive_format,health_status,integrity_basis,payload_verified,linked_deployment_id,receipt_json) VALUES(?,?,?,?,?,?,?)",params![id,r["format"].as_str(),r["health_status"].as_str(),r["integrity_basis"].as_str(),r["payload_verified"].as_bool(),link.as_ref().map(|v|&v.0),g.to_string()])?;
  if let Some((did,aid))=link{let eid=uid()?;
   t.execute("INSERT INTO asset_relations(id,source_asset_id,target_resource_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'uses_resource','explicit',?,'user',datetime('now'))",params![eid,aid,id,json!([{"source":"archive_of_exact_bytes","session_id":ctx.sid,"deployment_id":did,"archive_link":g["linked"],"runtime_verified":false}]).to_string()])?;edges.push(eid);}
  for cid in cids{if t.execute("UPDATE discovery_candidates SET review_state='accepted' WHERE id=? AND review_state='unreviewed' AND target_asset_id IS NULL",[cid])?!=1{return Err(stale())}candidates.push(cid.clone());}ids.push(id);
 }
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,ctx.rev,next,json!({"operation":"archive_register_v71","resources":ids,"relations":edges,"candidates":candidates}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'archive.register',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"resources":ids,"relations":edges,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"new_resources":ids.len(),"new_relations":edges.len(),"new_assets":0,"protected":true,"restore_point_id":restore,"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认只撤销归档台账；保留原文件"))}
 let id=token(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let r:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if v["operation"]!="archive_register_v71"||undone||after!=r{return Err(stale())}
 let ids=v["resources"].as_array().filter(|v|!v.is_empty()&&v.len()<=MAX).ok_or_else(stale)?;
 let expected=v["relations"].as_array().ok_or_else(stale)?.iter().filter_map(Value::as_str).collect::<BTreeSet<_>>();
 let mut seen=BTreeSet::new();for x in ids{let x=token(x)?;let mut q=t.prepare("SELECT id FROM asset_relations WHERE target_resource_id=?")?;for e in q.query_map([x],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?{if !expected.contains(e.as_str()){return Err(stale())}seen.insert(e);}}
 if seen.len()!=expected.len(){return Err(stale())}
 for x in v["candidates"].as_array().ok_or_else(stale)?{if t.execute("UPDATE discovery_candidates SET review_state='unreviewed' WHERE id=? AND review_state='accepted' AND target_asset_id IS NULL",[token(x)?])?!=1{return Err(stale())}}
 for x in ids{if t.execute("DELETE FROM shared_resources WHERE id=? AND resource_type='archive_package' AND protection_level='protected' AND EXISTS(SELECT 1 FROM archive_package_details WHERE resource_id=?)",params![token(x)?,token(x)?])?!=1{return Err(stale())}}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":id,"archive_records":ids.len(),"disk_mutation":false}).to_string()])?;t.commit()?;Ok(json!({"global_revision":next,"undone_batch":id,"disk_mutation":false}))
}
/// Local asset-library details for the exact registered deployment. Old
/// schemas can still be read during the explicit upgrade prompt.
pub(crate) fn attach(c:&Connection,asset_id:&str,asset:&mut Value)->R<()>{
 if c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0))?<4{return Ok(())}
 let mut q=c.prepare("SELECT s.id,s.name,s.canonical_path,s.protection_level,a.archive_format,a.health_status,a.integrity_basis,a.payload_verified,a.linked_deployment_id FROM asset_relations r JOIN shared_resources s ON s.id=r.target_resource_id JOIN archive_package_details a ON a.resource_id=s.id JOIN deployments d ON d.id=a.linked_deployment_id AND d.asset_id=r.source_asset_id WHERE r.source_asset_id=? AND r.relation_type='uses_resource' ORDER BY s.id LIMIT 100")?;
 let rows=q.query_map([asset_id],|r|Ok(json!({"resource_id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"protection_level":r.get::<_,String>(3)?,"format":r.get::<_,String>(4)?,"last_health_status":r.get::<_,String>(5)?,"integrity_basis":r.get::<_,String>(6)?,"payload_verified":r.get::<_,bool>(7)?,"linked_deployment_id":r.get::<_,String>(8)?,"historical_observation":true,"runtime_verified":false})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 asset["archive_packages"]=json!(rows);Ok(())
}

/// Only preexisting, formal V71 exact-byte linked protected ZIP resources
/// with a CURRENT completed source-scope proof. Read-only; no broad rescan.
pub(super) fn recovery_source(c:&Connection,resource:&str,did:&str)->R<Value>{
 let (rid,volume,file,path,linked):(String,String,String,String,Option<String>)=c.query_row("SELECT i.root_id,i.volume_id,i.file_index,s.canonical_path,a.linked_deployment_id FROM resource_file_identities i JOIN shared_resources s ON s.id=i.resource_id JOIN archive_package_details a ON a.resource_id=s.id WHERE s.id=? AND s.archive_status='active' AND s.resource_type='archive_package' AND s.protection_level='protected' AND a.archive_format='zip' AND a.health_status='complete' AND a.payload_verified=1",[resource],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(stale)?;
 if linked.as_deref()!=Some(did){return Err(stale())}
 let latest:Option<String>=c.query_row("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?",[&rid],|r|r.get(0)).optional()?.flatten();
 let ctx=context(c,&json!({"root_id":rid,"session_id":latest.ok_or_else(stale)?}))?;
 if !ctx.available||ctx.volume!=volume{return Err(stale())}
 let matches:Vec<_>=groups(&ctx)?.iter().filter(|g|g["receipt"]["stamp"]["identity"]["file_id"]==file&&g["receipt"]["stamp"]["identity"]["volume_id"]==volume).collect();
 let [g]=matches.as_slice()else{return Err(stale())};
 if registered(c,&ctx,g)?.as_deref()!=Some(resource)||g["receipt"]["format"]!="zip"||g["receipt"]["health_status"]!="complete"||g["receipt"]["payload_verified"]!=true||g["linked"]["basis"]!="flat_zip_exact_member_bytes_same_scan"||g["linked"]["payload_verified"]!=true{return Err(stale())}
 let aliases=paths(g)?;let exact:Vec<_>=aliases.iter().filter(|p|abs(&ctx.root,p)==path).collect();
 let [relative]=exact.as_slice()else{return Err(stale())};
 Ok(json!({"resource_id":resource,"root":ctx.root,"root_identity":ctx.proof["root_identity"],"session":ctx.sid,"volume":volume,"archive_relative":relative,"archive_path":path,"receipt":g["receipt"],"linked":g["linked"],"revision":ctx.rev}))
}

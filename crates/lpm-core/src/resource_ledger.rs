//! R16 bounded model-like observation + explicit shared-resource ledger. Never
//! reads model contents, executes programs, replaces files or estimates reclaimable space.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX:usize=256;const MAX_ALIASES:usize=1024;const MAX_DOC:usize=512*1024;
fn bad()->CoreError{err("ERR_VALIDATION","资源登记范围或凭据无效")}
fn stale()->CoreError{err("ERR_STALE_REVISION","资源、范围或台账已变化，请重新完整扫描及预览")}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn digest(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn rel(s:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(s)&&s.len()<=2048}
fn ident(v:&Value,volume:&str)->bool{v["volume_id"]==volume&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn abs(root:&Path,p:&str)->std::path::PathBuf{if p=="."{root.into()}else{root.join(p)}}
fn pathkey(s:&str)->String{if cfg!(windows){s.replace('\\',"/").to_lowercase()}else{s.into()}}
fn under(a:&Path,b:&Path)->bool{let a=pathkey(&a.to_string_lossy());let b=pathkey(&b.to_string_lossy());a==b||a.strip_prefix(b.trim_end_matches('/')).is_some_and(|v|v.starts_with('/'))}
fn token(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn keys(p:&Value,k:&[&str])->R<()>{if p.as_object().is_none_or(|x|x.len()!=k.len()||x.keys().any(|s|!k.contains(&s.as_str()))){Err(bad())}else{Ok(())}}
fn model(s:&str)->bool{rel(s)&&matches!(Path::new(s).extension().and_then(|v|v.to_str()).map(|s|s.to_ascii_lowercase()).as_deref(),Some("safetensors"|"gguf"|"ckpt"))}
/// Every observed name and relation is tied to one physical file. Config
/// claims re-read bounded content, but model bytes never read or hashed.
pub(crate) fn projection(root:&Path,snapshot:&Value,rec:&Value,relations:&Value,volume:&str,depth:u8)->Value{
 let mut out=json!({"version":1,"state":"unavailable","items":[],"withheld":null,"root_identity":null,"scan_depth":depth});
 if snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false{return out}
 let Some(obs)=snapshot["observations"].as_array()else{return out};let Some(cov)=snapshot["coverage"].as_array()else{return out};
 let index:BTreeMap<_,_>=obs.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();let cover=pandian_native_catalog_bridge::relation_evidence::Coverage::new(cov);
 let Some(anchor)=index.get(".").map(|r|r["identity"].clone()).filter(|v|ident(v,volume))else{return out};out["root_identity"]=anchor;
 let mut groups:BTreeMap<String,Value>=BTreeMap::new();let mut omitted=0usize;let mut aliases=0usize;let clock=std::time::Instant::now();
 let mut seen=BTreeSet::new();
 for r in rec["resources"].as_array().into_iter().flatten(){
   let Some(path)=r["path"].as_str().filter(|p|model(p))else{continue};if !seen.insert(path){omitted+=1;continue}
   if !matches!(r["kind"].as_str(),Some("model"|"model_name_unverified"|"user_trained")){omitted+=1;continue}
   let Some(o)=index.get(path).filter(|o|o["kind"]=="file"&&ident(&o["identity"],volume)&&cover.contains(path))else{omitted+=1;continue};
   let file=o["identity"]["file_id"].as_str().unwrap_or("").to_owned();
   if aliases>=MAX_ALIASES||groups.len()>=MAX&&!groups.contains_key(&file)||clock.elapsed()>Duration::from_secs(2){omitted+=1;continue}
   let Some(stamp)=pandian_scanner::observe_resource_stamp(&root.join(path)).filter(|s|s["identity"]==o["identity"]&&s["size_bytes"]==o["size_bytes"]&&s["link_count"].as_u64().is_some_and(|v|v>0))else{omitted+=1;continue};
   let g=groups.entry(file).or_insert_with(||json!({"stamp":stamp,"aliases":[],"protected":false,"training_claims":[],"consumer_claims":[]}));
   if g["stamp"]!=stamp{omitted+=1;continue}g["aliases"].as_array_mut().unwrap().push(json!(path));aliases+=1;
   if r["kind"]=="user_trained"||r["protected"]==true{g["protected"]=json!(true);}
 }
 // Explicit trained output claims: a supported training.toml literal output,
 // and observed same-root config identity. Unknown protected output never becomes normal.
 for (&path,o) in &index{
   if o["kind"]!="file"||!path.ends_with("training.toml")||!cover.contains(path)||clock.elapsed()>Duration::from_secs(2){continue}
   let Some(claim)=pandian_scanner::resource_config_claim(root,path,true).filter(|x|x["identity"]==o["identity"])else{continue};
   let target=claim["targets"].as_array().and_then(|v|v.first()).and_then(Value::as_str);
   if let Some(g)=groups.values_mut().find(|g|g["aliases"].as_array().is_some_and(|v|v.iter().any(|p|p.as_str()==target))){
       g["protected"]=json!(true);if g["training_claims"].as_array().unwrap().len()<16{g["training_claims"].as_array_mut().unwrap().push(claim)}else{omitted+=1}
   }
 }
 // Each consumer is a recognized same-scan uses_resource edge and a freshly
 // parsed literal config claim from the same observed source directory.
 for e in relations["edges"].as_array().into_iter().flatten().filter(|e|e["kind"]=="uses_resource"){
   let (Some(from),Some(to))=(e["from"].as_str(),e["to"].as_str())else{continue};
   let Some(g)=groups.get_mut(e["to_identity"]["file_id"].as_str().unwrap_or("")).filter(|g|g["aliases"].as_array().unwrap().contains(&json!(to))&&g["stamp"]["identity"]==e["to_identity"])else{continue};
   if clock.elapsed()>Duration::from_secs(2)||g["consumer_claims"].as_array().unwrap().len()>=64{omitted+=1;continue}
   let conf=if from=="."{"settings.json".to_owned()}else{format!("{from}/settings.json")};
   let Some(o)=index.get(conf.as_str()).filter(|o|o["kind"]=="file"&&cover.contains(&conf))else{omitted+=1;continue};
   let Some(claim)=pandian_scanner::resource_config_claim(root,&conf,false).filter(|c|c["identity"]==o["identity"]&&c["targets"]==json!([to]))else{omitted+=1;continue};
   g["consumer_claims"].as_array_mut().unwrap().push(json!({"source":from,"source_identity":e["from_identity"],"target":to,"config":claim}));
 }
 let mut entries=Vec::new();let mut bytes=0usize;
 for (_,mut g) in groups{
   let mut aliases=g["aliases"].as_array().unwrap().clone();aliases.sort_by_key(|v|v.as_str().unwrap_or("").to_owned());g["aliases"]=json!(aliases);
   if g["protected"]==true&&g["training_claims"].as_array().unwrap().is_empty()||g["stamp"]["link_count"].as_u64().unwrap_or(0)<aliases.len() as u64{omitted+=1;continue}
   let canon=g["consumer_claims"].as_array().unwrap().first().and_then(|v|v["target"].as_str()).or_else(||aliases.first().and_then(Value::as_str)).unwrap_or("").to_owned();g["canonical_relative"]=json!(canon);
   bytes+=g.to_string().len();if bytes>MAX_DOC{omitted+=1;continue}entries.push(g)
 }
 out["state"]=json!(if omitted==0{"complete"}else{"partial"});out["withheld"]=json!(omitted);out["items"]=json!(entries);out
}
struct Context{root:String,volume:String,sid:String,rid:String,proof:Value,revision:i64,available:bool}
fn context(c:&Connection,p:&Value)->R<Context>{
 let rid=token(&p["root_id"])?;let sid=token(&p["session_id"])?;
 let (root,volume,enabled,baseline,depth,ex):(String,Option<String>,bool,Option<String>,u8,String)=c.query_row("SELECT path,volume_id,is_enabled,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(bad)?;
 let (status,raw):(String,Option<String>)=c.query_row("SELECT s.status,CASE WHEN length(CAST(json_extract(s.summary_json,'$.resource_evidence_v68') AS BLOB))<=528384 THEN json_extract(s.summary_json,'$.resource_evidence_v68') END FROM scan_sessions s WHERE s.id=?1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?2)",params![sid,rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(bad)?;
 let proof=match raw{Some(v)=>serde_json::from_str(&v).map_err(|_|bad())?,None=>Value::Null};let volume=volume.unwrap_or_default();
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 let revision=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let busy:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')",[],|r|r.get(0))?;
 let rules:i64=c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get(0))?;
 let available=busy==0&&rules==0&&enabled&&Path::new(&root).is_absolute()&&!volume.is_empty()&&baseline.as_deref()==Some(sid)&&latest.as_deref()==Some(sid)&&status=="completed"&&proof["version"]==1&&proof["state"]=="complete"&&proof["scan_depth"]==depth&&ident(&proof["root_identity"],&volume)&&serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty());
 Ok(Context{root,volume,sid:sid.into(),rid:rid.into(),proof,revision,available})
}
fn groups(ctx:&Context)->R<&[Value]>{if ctx.proof.is_null(){return Ok(&[])}ctx.proof["items"].as_array().filter(|x|x.len()<=MAX).map(|v|v.as_slice()).ok_or_else(bad)}
fn alias_paths(g:&Value)->R<Vec<&str>>{let rows=g["aliases"].as_array().filter(|v|!v.is_empty()&&v.len()<=MAX_ALIASES).ok_or_else(bad)?;rows.iter().map(|v|v.as_str().filter(|s|model(s)).ok_or_else(bad)).collect()}
fn registered(c:&Connection,ctx:&Context,g:&Value)->R<(&'static str,Option<String>)>{
 let file=g["stamp"]["identity"]["file_id"].as_str().ok_or_else(bad)?;let size=g["stamp"]["size_bytes"].as_u64().ok_or_else(bad)?;
 let found:Option<(String,i64,i64,String,String,String)>=c.query_row("SELECT i.resource_id,i.size_bytes,i.observed_link_count,i.root_id,i.root_file_index,s.protection_level FROM resource_file_identities i JOIN shared_resources s ON s.id=i.resource_id WHERE i.volume_id=? AND i.file_index=?",params![ctx.volume,file],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
 let paths=alias_paths(g)?;let full:BTreeSet<_>=paths.iter().map(|p|pathkey(&abs(Path::new(&ctx.root),p).to_string_lossy())).collect();
 let mut st=c.prepare("SELECT canonical_path FROM shared_resources UNION SELECT canonical_path FROM resource_file_aliases LIMIT 8193")?;
 let known=st.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;if known.len()>8192{return Err(bad())}
 if let Some((id,stored,links,rid,anchor,protection))=found{
   let mut q=c.prepare("SELECT canonical_path FROM resource_file_aliases WHERE resource_id=?")?;
   let aliases=q.query_map([&id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?.iter().map(|s|pathkey(s)).collect::<BTreeSet<_>>();
   if full==aliases&&size==stored as u64&&g["stamp"]["link_count"]==links&&rid==ctx.rid&&ctx.proof["root_identity"]["file_id"]==anchor&&(g["protected"]==true)==(protection=="user_trained"){
      let mut q=c.prepare("SELECT source_asset_id,evidence_json FROM asset_relations WHERE target_resource_id=? AND relation_type='uses_resource'")?;
      let old=q.query_map([&id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
      let old=BTreeSet::from_iter(old.iter().filter_map(|(aid,raw)|{let v:Value=serde_json::from_str(raw).ok()?;let config=v.as_array()?.first()?.get("config")?;Some((aid.clone(),config.to_string()))}));
      let proposed=g["consumer_claims"].as_array().ok_or_else(bad)?.iter().map(|e|Ok((consumer_id(c,ctx,e)?,e["config"].to_string()))).collect::<R<BTreeSet<_>>>();
      if proposed.as_ref().is_ok_and(|new|*new==old){return Ok(("registered",Some(id)))}
   }
   return Ok(("conflict",None))
 }
 if known.iter().any(|p|full.contains(&pathkey(p))){return Ok(("conflict",None))}
 Ok(("unregistered",None))
}
fn consumer_id(c:&Connection,ctx:&Context,edge:&Value)->R<String>{
 let source=edge["source"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;let full=abs(Path::new(&ctx.root),source).to_string_lossy().replace('\\',"/");let id=edge["source_identity"]["file_id"].as_str().ok_or_else(bad)?;
 if !ident(&edge["source_identity"],&ctx.volume){return Err(bad())}
 let mut st=c.prepare("SELECT DISTINCT d.asset_id FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.canonical_path=? AND d.volume_id=? AND d.root_dir_file_id=? AND a.kind='project' LIMIT 2")?;
 let found=st.query_map(params![full,ctx.volume,id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [id]=found.as_slice()else{return Err(err("ERR_VALIDATION","请先确认登记共享模型的来源项目；不会猜测归属"))};Ok(id.clone())
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;let ctx=context(&t,p)?;let labels=p["include_local_labels"]==true&&Path::new(&ctx.root).is_absolute();
 let mut items=Vec::new();let mut seen=BTreeSet::new();let mut total=0u64;let mut ready=true;
 for g in groups(&ctx)?{let paths=alias_paths(g)?;let (mut st,id)=registered(&t,&ctx,g)?;if !ctx.available{st="historical"}if st=="registered"{if let Some(id)=&id{seen.insert(id.clone());}}
    if st=="conflict"{ready=false}
    let size=g["stamp"]["size_bytes"].as_u64().ok_or_else(bad)?;total=total.checked_add(size).ok_or_else(bad)?;
    let mut consumers=Vec::new();for e in g["consumer_claims"].as_array().into_iter().flatten(){let a=consumer_id(&t,&ctx,e).ok();if a.is_none(){ready=false}
      consumers.push(json!({"asset_id":a,"label":if labels{e["source"].as_str().and_then(|s|s.rsplit('/').next())}else{None},"mechanism":"config_ref","runtime_verified":false}));}
    items.push(json!({"resource_id":if st=="registered"{id}else{None},"status":st,"label":if labels{g["canonical_relative"].as_str().and_then(|s|s.rsplit('/').next())}else{None},"alias_count":paths.len(),"aliases":if labels{json!(paths)}else{Value::Null},"logical_bytes_count_once":size,"observed_link_count":g["stamp"]["link_count"],"user_trained":g["protected"],"consumers":consumers,"model_format_verified":false,"reclaimable_bytes":Value::Null}));
 }
 let mut q=t.prepare("SELECT s.id,s.name,s.origin_type FROM shared_resources s JOIN resource_file_identities i ON i.resource_id=s.id WHERE i.root_id=? AND s.resource_type='model' ORDER BY s.id")?;
 let history=q.query_map([&ctx.rid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|(id,..)|!seen.contains(id)).map(|(id,name,origin)|json!({"resource_id":id,"name":if labels{Some(name)}else{None},"origin_type":origin,"status":"unknown_current_scope"})).collect::<Vec<_>>();
 Ok(json!({"items":items,"revision":ctx.revision,"can_register":ctx.available&&ready&&items.iter().any(|g|g["status"]=="unregistered"),"current_receipt":ctx.proof["state"],"withheld":ctx.proof["withheld"],"distinct_logical_bytes":if ctx.proof.is_null(){Value::Null}else{json!(total)},"historical":history,"reclaimable_bytes":Value::Null}))
}
fn proof(data:&Path,ctx:&Context,g:&Value)->R<()>{
 let root=Path::new(&ctx.root);if pandian_scanner::observe_item_identity(root).as_ref()!=Some(&ctx.proof["root_identity"]){return Err(stale())}
 let stamp=&g["stamp"];if !ident(&stamp["identity"],&ctx.volume){return Err(bad())}
 for p in alias_paths(g)?{let path=root.join(p);if under(&path,data)||pandian_scanner::observe_resource_stamp(&path).as_ref()!=Some(stamp){return Err(stale())}}
 for cl in g["training_claims"].as_array().into_iter().flatten(){let p=cl["config_path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;if pandian_scanner::resource_config_claim(root,p,true).as_ref()!=Some(cl){return Err(stale())}}
 for e in g["consumer_claims"].as_array().into_iter().flatten(){let cl=&e["config"];let p=cl["config_path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;let source=e["source"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;
   if pandian_scanner::resource_config_claim(root,p,false).as_ref()!=Some(cl)||pandian_scanner::observe_item_identity(&abs(root,source)).as_ref()!=Some(&e["source_identity"]){return Err(stale())}}
 Ok(())
}
fn plan(data:&Path,c:&Connection,p:&Value)->R<(Context,Vec<(Value,Vec<String>)>,String)>{
 let ctx=context(c,p)?;if !ctx.available||p["expected_revision"].as_i64()!=Some(ctx.revision){return Err(stale())}
 let mut new=Vec::new();let mut scanned=0;let clock=std::time::Instant::now();
 for g in groups(&ctx)?{let (state,_)=registered(c,&ctx,g)?;if state=="conflict"{return Err(stale())}if state=="registered"{continue}
   scanned+=1;if scanned>MAX||clock.elapsed()>Duration::from_secs(4){return Err(stale())}proof(data,&ctx,g)?;
   let refs=g["consumer_claims"].as_array().ok_or_else(bad)?.iter().map(|e|consumer_id(c,&ctx,e)).collect::<R<Vec<_>>>()?;
   new.push((g.clone(),refs));}
 if new.is_empty(){return Err(err("ERR_VALIDATION","没有可新登记的资源"))}
 let d=digest(&json!(["resource_register_v68",ctx.revision,ctx.root,ctx.rid,ctx.sid,ctx.proof["root_identity"],new]));Ok((ctx,new,d))
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","expected_revision"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;let (ctx,new,d)=plan(data,&t,p)?;
 Ok(json!({"digest":d,"expected_revision":ctx.revision,"new_resources":new.len(),"new_relations":new.iter().map(|x|x.1.iter().collect::<BTreeSet<_>>().len()).sum::<usize>(),"new_assets":0,"disk_mutation":false,"reclaimable_bytes":Value::Null}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","expected_revision","digest","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认后才登记资源台账"))}
 let ro=connection(data,false)?;let read=ro.unchecked_transaction()?;let(_,_,pre)=plan(data,&read,p)?;if p["digest"]!=pre{return Err(stale())}drop(read);drop(ro);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let(ctx,new,d)=plan(data,&t,p)?;if p["digest"]!=d{return Err(stale())}
 let restore_ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,ctx.revision],|r|r.get(0))?;
 if !restore_ok{return Err(stale())}
 let batch=uid()?;let next=ctx.revision.checked_add(1).ok_or_else(bad)?;
 let (ids,relations)=insert_groups(&t,&ctx,&new)?;
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,ctx.revision,next,json!({"operation":"resource_register_v68","resources":ids,"relations":relations}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'resource.register',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"resources":ids,"relations":relations,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"new_resources":ids.len(),"new_relations":relations.len(),"new_assets":0,"restore_point_id":restore,"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认仅撤销新增资源记录"))}
 let id=token(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let r:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if after!=r||undone||v["operation"]!="resource_register_v68"{return Err(stale())}
 let ids=v["resources"].as_array().filter(|v|!v.is_empty()&&v.len()<=MAX).ok_or_else(stale)?;let edges=v["relations"].as_array().ok_or_else(stale)?;let expected:BTreeSet<_>=edges.iter().filter_map(Value::as_str).collect();
 let mut seen=BTreeSet::new();for id in ids{let id=token(id)?;let mut q=t.prepare("SELECT id FROM asset_relations WHERE target_resource_id=?")?;let current=q.query_map([id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;for e in current{if !expected.contains(e.as_str()){return Err(stale())}seen.insert(e);}drop(q);}
 if seen.len()!=expected.len(){return Err(stale())}
 for id in ids{if t.execute("DELETE FROM shared_resources WHERE id=? AND EXISTS(SELECT 1 FROM resource_file_identities WHERE resource_id=?)",params![token(id)?,token(id)?])?!=1{return Err(stale())}}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":id,"resource_records":ids.len(),"disk_mutation":false}).to_string()])?;t.commit()?;Ok(json!({"restored_resources":ids.len(),"global_revision":next,"disk_mutation":false}))
}

fn insert_groups(t:&Connection,ctx:&Context,new:&[(Value,Vec<String>)])->R<(Vec<String>,Vec<String>)>{
 let mut ids=Vec::new();let mut relations=Vec::new();
 for (g,consumers) in new{let id=uid()?;let can=g["canonical_relative"].as_str().filter(|s|model(s)).ok_or_else(bad)?;let canonical=abs(Path::new(&ctx.root),can).to_string_lossy().replace('\\',"/");let name=can.rsplit('/').next().ok_or_else(bad)?;let size=g["stamp"]["size_bytes"].as_u64().and_then(|x|i64::try_from(x).ok()).ok_or_else(bad)?;
   let trained=g["protected"]==true;
   t.execute("INSERT INTO shared_resources(id,name,resource_type,canonical_path,volume_id,file_size_bytes,protection_level,origin_type,created_at,updated_at) VALUES(?,?,'model',?,?,?,?,?,datetime('now'),datetime('now'))",params![id,name,canonical,ctx.volume,size,if trained{"user_trained"}else{"normal"},if trained{"user_trained"}else{"unknown"}])?;
   t.execute("INSERT INTO resource_file_identities(resource_id,volume_id,file_index,root_id,root_file_index,source_scan_id,size_bytes,observed_link_count) VALUES(?,?,?,?,?,?,?,?)",params![id,ctx.volume,g["stamp"]["identity"]["file_id"].as_str(),ctx.rid,ctx.proof["root_identity"]["file_id"].as_str(),ctx.sid,size,g["stamp"]["link_count"].as_i64()])?;
   for p in alias_paths(g)?{let path=abs(Path::new(&ctx.root),p).to_string_lossy().replace('\\',"/");t.execute("INSERT INTO resource_file_aliases(resource_id,canonical_path,relative_path) VALUES(?,?,?)",params![id,path,p])?;}
   let mut seen=BTreeSet::new();for (edge,aid) in g["consumer_claims"].as_array().ok_or_else(bad)?.iter().zip(consumers){if !seen.insert(aid){continue}let rid=uid()?;
      t.execute("INSERT INTO asset_relations(id,source_asset_id,target_resource_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'uses_resource','config_ref',?,'user',datetime('now'))",params![rid,aid,id,json!([{"source":"same_scan_literal_resource_config","session_id":ctx.sid,"config":edge["config"],"runtime_verified":false}]).to_string()])?;relations.push(rid);}
   ids.push(id);
 }
 Ok((ids,relations))
}
/// Reuse the exact V68 physical resource registration transaction for one
/// selected suite. No unrelated resource is registered or guessed.
pub(crate) fn suite_check(data:&Path,c:&Connection,p:&Value,targets:&[Value],members:&[String])->R<Vec<Value>>{
 let ctx=context(c,p)?;if !ctx.available{return Err(stale())}
 let expected:BTreeSet<_>=members.iter().cloned().collect();let mut result=Vec::new();
 for target in targets{
 let mut matched=groups(&ctx)?.iter().filter(|g|g["stamp"]["identity"]==*target);
 let g=matched.next().ok_or_else(stale)?;if matched.next().is_some()||registered(c,&ctx,g)?.0!="unregistered"{return Err(stale())}
 let consumers:BTreeSet<String>=g["consumer_claims"].as_array().ok_or_else(bad)?.iter().map(|e|e["source"].as_str().map(str::to_owned).ok_or_else(bad)).collect::<R<_>>()?;
 if consumers!=expected{return Err(stale())}proof(data,&ctx,g)?;result.push(g.clone());
 }
 if result.is_empty(){return Err(stale())}Ok(result)
}
pub(crate) fn suite_insert(data:&Path,c:&Connection,p:&Value,targets:&[Value],members:&[String])->R<(Vec<String>,Vec<String>)>{
 let ctx=context(c,p)?;let groups=suite_check(data,c,p,targets,members)?;
 let mut new=Vec::new();for g in groups{let consumers=g["consumer_claims"].as_array().ok_or_else(bad)?.iter().map(|e|consumer_id(c,&ctx,e)).collect::<R<Vec<_>>>()?;new.push((g,consumers));}
 insert_groups(c,&ctx,&new)
}

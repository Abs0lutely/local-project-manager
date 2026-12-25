//! Confirm a recognized suite, its exact children and shared configuration
//! references. Formal ledger only: no execution, no filesystem mutation.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
fn bad()->CoreError{err("ERR_VALIDATION","需要完整合集证据、总入口、子项目和共同资源配置")}
fn stale()->CoreError{err("ERR_STALE_REVISION","合集、范围或台账已变化；先完整扫描再确认")}
fn why(stage:&str)->CoreError{err("ERR_STALE_REVISION",&format!("合集证据核验未通过：{stage}；请重新扫描核对"))}
fn val<'a>(p:&'a Value,k:&str)->R<&'a str>{p[k].as_str().filter(|x|!x.is_empty()).ok_or_else(bad)}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn relative(p:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(p)}
fn parent(p:&str)->&str{p.rsplit_once('/').map(|v|v.0).unwrap_or(".")}
fn full(root:&Path,p:&str)->std::path::PathBuf{if p=="."{root.into()}else{root.join(p)}}
fn norm(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn inside(p:&str,r:&str)->bool{let(p,r)=(norm(p),norm(r));p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|v|v.starts_with('/'))}
fn keys(p:&Value,k:&[&str])->R<()>{if p.as_object().is_none_or(|v|v.len()!=k.len()||v.keys().any(|x|!k.contains(&x.as_str()))){Err(bad())}else{Ok(())}}
fn no_scan(c:&Connection)->R<()>{let busy:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')) OR EXISTS(SELECT 1 FROM recognition_rule_packs WHERE is_enabled=1)",[],|r|r.get(0))?;if busy{Err(stale())}else{Ok(())}}
struct Ctx{root:String,volume:String,sid:String,rid:String,depth:u8,revision:i64,summary:Value,available:bool}
fn context(c:&Connection,p:&Value)->R<Ctx>{
 let rid=val(p,"root_id")?;let sid=val(p,"session_id")?;
 let(root,volume,depth,enabled,baseline,ex):(String,Option<String>,u8,bool,Option<String>,String)=c.query_row("SELECT path,volume_id,max_depth,is_enabled,last_baseline_scan_id,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(bad)?;
 let(status,raw):(String,String)=c.query_row("SELECT status,summary_json FROM scan_sessions WHERE id=?1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2) AND length(CAST(summary_json AS BLOB))<=5000000",params![sid,rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(bad)?;
 let summary:Value=serde_json::from_str(&raw).map_err(|_|bad())?;let volume=volume.unwrap_or_default();
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 let cov:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status!='completed')",params![sid,rid],|r|r.get(0))?;
 let available=enabled&&baseline.as_deref()==Some(sid)&&latest.as_deref()==Some(sid)&&status=="completed"&&!cov&&no_scan(c).is_ok()&&summary["suite_declaration_policy_v93"]=="strict_v93_r3"&&summary["relation_evidence_v1"]["state"]=="complete"&&summary["resource_evidence_v68"]["state"]=="complete"&&summary["environment_evidence_v65"]["state"]=="complete"&&serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|x|x.is_empty())&&!volume.is_empty()&&Path::new(&root).is_absolute();
 Ok(Ctx{root,volume,sid:sid.into(),rid:rid.into(),depth,revision:rev(c)?,summary,available})
}
fn edges(receipt:&Value)->R<&[Value]>{receipt["edges"].as_array().filter(|v|v.len()<=512).map(Vec::as_slice).ok_or_else(bad)}
fn grouping(receipt:&Value,root:&str)->R<Vec<Value>>{
 let e=edges(receipt)?;let mut picked=e.iter().filter(|x|x["kind"]=="parent_child"&&x["to"]==root).cloned().collect::<Vec<_>>();
 if !(2..=32).contains(&picked.len()){return Err(bad())}
 let members:BTreeSet<_>=picked.iter().map(|x|val(x,"from").map(str::to_owned)).collect::<R<_>>()?;
 if members.len()!=picked.len()||members.iter().any(|x|!relative(x)||parent(x)!=root){return Err(bad())}
 for child in &members{
  let own=e.iter().filter(|x|x["kind"]=="parent_child"&&x["from"]==*child).count();if own!=1{return Err(stale())}
  for x in e.iter().filter(|x|x["from"]==*child&&matches!(x["kind"].as_str(),Some("uses_resource"|"uses_environment"))){picked.push(x.clone())}
 }
 picked.sort_by_key(Value::to_string);Ok(picked)
}
fn stored(c:&Connection,sid:&str,path:&str)->R<Value>{
 let mut q=c.prepare("SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND json_extract(proposed_asset_json,'$.path')=? LIMIT 2")?;
 let rows=q.query_map(params![sid,path],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [row]=rows.as_slice()else{return Err(stale())};serde_json::from_str(row).map_err(|_|stale())
}
fn registered(c:&Connection,path:&str,id:&Value,kind:&str)->R<Option<Value>>{
 let mut q=c.prepare("SELECT a.id,d.id,d.canonical_path,d.volume_id,d.root_dir_file_id,a.kind,a.archive_status,a.revision FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.canonical_path IS NOT NULL LIMIT 4097")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?,r.get::<_,i64>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>4096{return Err(stale())}
 let found=rows.iter().filter(|x|norm(&x.2)==norm(path)||x.3.as_deref()==id["volume_id"].as_str()&&x.4.as_deref()==id["file_id"].as_str()).collect::<Vec<_>>();
 if found.is_empty(){return Ok(None)}let [row]=found.as_slice()else{return Err(stale())};if norm(&row.2)!=norm(path)||row.3.as_deref()!=id["volume_id"].as_str()||row.4.as_deref()!=id["file_id"].as_str()||row.5!=kind||row.6!="active"{return Err(stale())}
 let valid:bool=c.query_row("SELECT (SELECT count(*) FROM deployments WHERE asset_id=?1)=1 AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1)",[&row.0],|r|r.get(0))?;
 if !valid{return Err(stale())}
 Ok(Some(json!({"asset_id":row.0,"deployment_id":row.1,"asset_revision":row.7})))
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;let c=connection(data,false)?;let ctx=context(&c,p)?;let mut groups=vec![];
 if let Ok(es)=edges(&ctx.summary["relation_evidence_v1"]){let targets:BTreeSet<_>=es.iter().filter(|x|x["kind"]=="parent_child").filter_map(|x|x["to"].as_str()).collect();
 for target in targets{if let Ok(g)=grouping(&ctx.summary["relation_evidence_v1"],target){let path=full(Path::new(&ctx.root),target).to_string_lossy().replace('\\',"/");let registered_parent=stored(&c,&ctx.sid,target).ok().and_then(|prop|registered(&c,&path,&prop["identity"],"package").ok()).flatten();
 let old_group:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM deployments d JOIN asset_relations r ON d.asset_id=r.source_asset_id WHERE d.canonical_path=? AND r.relation_type='parent_child')",[&path],|r|r.get(0))?;
 groups.push(json!({"relative_path":if p["include_local_labels"]==true{Some(target)}else{None},"child_count":g.iter().filter(|x|x["kind"]=="parent_child").count(),"candidate":ctx.available&&!old_group&&no_independent_descendants(&c,&path).is_ok(),"existing_group":old_group,"parent_registered":registered_parent.is_some()||old_group}));}}}
 Ok(json!({"revision":ctx.revision,"current_complete":ctx.available,"items":groups,"ownership_inferred_only":true}))
}
fn entryproof(root:&Path,snapshot:&Value,c:&Value,rel:&str)->R<Value>{
 let es=c["entries"].as_array().filter(|v|v.len()==1).ok_or_else(stale)?;let e=&es[0];let p=val(e,"path")?;
 if e["role"]!="primary"||!relative(p)||parent(p)!=rel{return Err(stale())}
 let f=full(root,p);let stamp=pandian_scanner::observe_file_receipt(&f,4*1024*1024).ok_or_else(stale)?;
 let observed=snapshot["observations"].as_array().ok_or_else(stale)?.iter().find(|v|v["path"]==p&&v["kind"]=="file").ok_or_else(stale)?;
 if observed["identity"]!=stamp["identity"]||observed["size_bytes"]!=stamp["size"]{return Err(stale())}
 let ext=f.extension().and_then(|v|v.to_str()).ok_or_else(stale)?.to_ascii_lowercase();let k=match ext.as_str(){"exe"|"com"=>"executable","py"|"cmd"|"bat"|"js"|"ps1"|"sh"=>"script",_=>return Err(stale())};
 Ok(json!({"path":p,"stamp":stamp,"kind":k,"requires_review":true}))
}
fn docproof(root:&Path,snapshot:&Value,rel:&str,entry:&Value)->R<Value>{
 use pandian_recognize_m1_dev::suite_declaration::{self as policy,Claim};
 let filename=Path::new(val(entry,"path")?).file_name().and_then(|v|v.to_str()).ok_or_else(stale)?;
 let mut found=None;let mut documents=Vec::new();
 for o in snapshot["observations"].as_array().ok_or_else(stale)?{
  let Some(p)=o["path"].as_str().filter(|p|relative(p)&&parent(p)==rel)else{continue};
  if o["kind"]!="file"||!policy::doc_name(p.rsplit('/').next().unwrap_or("")){continue}
  if documents.len()>=policy::MAX_DOCUMENTS||o["details"]["content_truncated"]!=false{return Err(stale())}
  let text=o["text"].as_str().ok_or_else(stale)?;
  let receipt=pandian_scanner::observe_file_receipt(&full(root,p),8192).ok_or_else(stale)?;
  if receipt["identity"]!=o["identity"]||receipt["sha256"]!=format!("{:x}",Sha256::digest(text.as_bytes())){return Err(stale())}
  let doc=json!({"path":p,"stamp":receipt});
  match policy::parse(text){
    Claim::None=>{},
    Claim::Affirmative(n) if n==filename&&found.is_none()=>found=Some(doc.clone()),
    _=>return Err(stale()),
  }
  documents.push(doc);
 }
 let mut doc=found.ok_or_else(stale)?;
 doc["all_documents"]=json!(documents);
 doc["directory"]=pandian_scanner::jpackage_runtime::directory_names_receipt(&full(root,rel)).ok_or_else(stale)?;
 Ok(doc)
}
/// Existing independent deployments under a purported suite are contradictory.
/// Never convert them into subordinate tools or rewrite their prior locks.
fn no_independent_descendants(c:&Connection,path:&str)->R<()>{
 let mut q=c.prepare("SELECT canonical_path FROM deployments WHERE canonical_path IS NOT NULL LIMIT 4097")?;
 let rows=q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>4096||rows.iter().any(|r|norm(r)!=norm(path)&&inside(r,path)){return Err(stale())}
 Ok(())
}

fn plan(data:&Path,c:&Connection,p:&Value)->R<Value>{
 let ctx=context(c,p)?;if !ctx.available||p["expected_revision"].as_i64()!=Some(ctx.revision){return Err(why("范围或版本"))}
 let suite=val(p,"relative_path")?;if !relative(suite){return Err(bad())}
 let root=Path::new(&ctx.root);let root_identity=&ctx.summary["environment_evidence_v65"]["root_identity"];
 if pandian_scanner::observe_item_identity(root).as_ref()!=Some(root_identity){return Err(stale())}
 let rootpath=root.to_str().ok_or_else(bad)?;let dp=data.to_str().ok_or_else(bad)?;
 let path=full(root,suite).to_string_lossy().replace('\\',"/");
 if inside(&path,dp)||inside(dp,&path){return Err(stale())}
 let mut q=c.prepare("SELECT path FROM scan_roots WHERE is_enabled=1 LIMIT 101")?;let roots=q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if roots.len()>100||roots.iter().filter(|x|inside(&path,x)||inside(x,&path)).count()!=1{return Err(stale())}
 no_independent_descendants(c,&path)?;
 let old=grouping(&ctx.summary["relation_evidence_v1"],suite)?;
 let o=crate::discovery::observe_root(data,&json!({"root_id":ctx.rid,"confirm":true}),None,crate::scan_jobs::FsBudget{requested_entries:4096,effective_entries:4096,max_ms:5000,batch_clamped:false})?;
 if o.status!="completed"||o.revision!=ctx.revision||o.volume!=ctx.volume||o.depth!=ctx.depth||o.path!=rootpath{return Err(why("复扫范围"))}
 let rr=pandian_m1_session_evidence::collect_one(o.evidence_input(),pandian_m1_session_evidence::Includes{windows_installation_evidence:false,windows_start_menu:false}).map_err(|_|stale())?;
 let(rec,_)=crate::discovery::relation_projection(&o.snapshot,&rr.recognition,&ctx.volume,"completed",|p|pandian_scanner::observe_item_identity(&full(root,p)));
 if rec["state"]!="complete"||grouping(&rec,suite)?!=old{return Err(why("父子或引用变更"))}
 let children:BTreeMap<String,Value>=old.iter().filter(|e|e["kind"]=="parent_child").map(|e|Ok((val(e,"from")?.into(),e["from_identity"].clone()))).collect::<R<_>>()?;
 let members:Vec<String>=children.keys().cloned().collect();let parentid=old.iter().find(|e|e["kind"]=="parent_child").ok_or_else(stale)?["to_identity"].clone();
 let recs=rr.recognition["candidates"].as_array().ok_or_else(stale)?;
 let mut claims=Vec::new();let all=std::iter::once((suite.to_owned(),parentid,"package")).chain(children.iter().map(|(p,i)|(p.clone(),i.clone(),"project")));
 for(rel,id,kind)in all{
  let latest=recs.iter().find(|v|v["path"]==rel&&v["kind"]==kind&&v["identity"]==id).ok_or_else(||why("识别对象身份"))?;
  let prev=stored(c,&ctx.sid,&rel)?;
  if prev["kind"]!=kind||prev["identity"]!=id{return Err(why("候选类别或身份"))}
  if prev["owner"]!=latest["owner"]{return Err(why("候选父项"))}
  let entry_claim=|v:&Value|->R<Vec<(String,String)>>{v["entries"].as_array().ok_or_else(stale)?.iter().map(|e|Ok((val(e,"path")?.into(),val(e,"role")?.into()))).collect()};
  if entry_claim(&prev)?!=entry_claim(latest)?{return Err(why("候选入口路径或角色"))}
  if kind=="package"{if !latest["owner"].is_null(){return Err(stale())}}else if latest["owner"]!=suite{return Err(stale())}
  if latest["tier"]!="auto_recommended"{return Err(why("识别置信层级"))}
  let absolute=full(root,&rel);let path=absolute.to_string_lossy().replace('\\',"/");
  if !absolute.is_dir()||pandian_scanner::observe_item_identity(&absolute).as_ref()!=Some(&id){return Err(stale())}
  let prior=registered(c,&path,&id,kind)?;if kind=="project"&&prior.is_some(){return Err(stale())}
  crate::component_ledger::no_lock(c,&path,&id,prior.as_ref().and_then(|v|v["asset_id"].as_str()))?;
  let entry=entryproof(root,&o.snapshot,latest,&rel).map_err(|_|why("入口证据"))?;
  let repair=if let Some(p)=&prior{
   let mut q=c.prepare("SELECT id,target_file_id FROM entrypoints WHERE deployment_id=? AND program_path=? AND requires_review=1 AND role='primary' AND kind=? AND created_by='scan' AND args_json='[]' AND pre_launch_hook IS NULL AND post_launch_hook IS NULL AND env_id IS NULL LIMIT 2")?;
   let rows=q.query_map(params![val(p,"deployment_id")?,full(root,val(&entry,"path")?).to_string_lossy().replace('\\',"/"),val(&entry,"kind")?],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
   let [row]=rows.as_slice()else{return Err(why("已登记总入口需人工核对"))};let fid=val(&entry["stamp"]["identity"],"file_id")?;
   let total:i64=c.query_row("SELECT count(*) FROM entrypoints WHERE deployment_id=?",[val(p,"deployment_id")?],|r|r.get(0))?;
   if total!=1||row.1.as_deref().is_some_and(|x|x!=fid){return Err(why("已登记总入口身份冲突"))}
   if row.1.is_none(){json!({"entrypoint_id":row.0,"deployment_id":p["deployment_id"],"file_id":fid})}else{Value::Null}
  }else{Value::Null};
  let doc=if kind=="package"{docproof(root,&o.snapshot,&rel,&entry).map_err(|_|why("共同分发说明与总入口"))?}else{Value::Null};
  claims.push(json!({"path":rel,"identity":id,"kind":kind,"entry":entry,"document":doc,"existing":prior,"repair":repair}));
 }
 let mut resource_targets:BTreeMap<String,Value>=BTreeMap::new();let mut env_targets:BTreeMap<String,Value>=BTreeMap::new();let mut env_claims=Vec::new();
 let mut prev_resource:Option<BTreeSet<String>>=None;let mut prev_env:Option<BTreeSet<String>>=None;
 for child in &members{
   let mut rs=BTreeSet::new();let mut es=BTreeSet::new();
   for e in old.iter().filter(|e|e["from"]==*child){
    if e["kind"]=="uses_resource"{let target=val(e,"to")?;if !relative(target)||!inside(&full(root,target).to_string_lossy(),&path){return Err(stale())}
     let id=&e["to_identity"];let key=val(id,"file_id")?.to_owned();rs.insert(key.clone());resource_targets.insert(key,id.clone());
    }else if e["kind"]=="uses_environment"{
     let target=val(e,"to")?;if !relative(target)||!inside(&full(root,target).to_string_lossy(),&path){return Err(stale())}
     let id=&e["to_identity"];if env_targets.insert(target.to_owned(),id.clone()).is_some_and(|x|x!=*id){return Err(stale())}
     es.insert(target.to_owned());
     let config=format!("{child}/settings.json");let claim=pandian_scanner::suite_environment_claim(root,&config).ok_or_else(stale)?;
     if claim["target"]!=target||pandian_scanner::observe_item_identity(&full(root,target)).as_ref()!=Some(id)||!o.snapshot["observations"].as_array().ok_or_else(stale)?.iter().any(|x|x["path"]==config&&x["identity"]==claim["identity"]){return Err(stale())}
     env_claims.push(json!({"child":child,"environment":target,"claim":claim}));
    }
   }
   if rs.is_empty()||es.is_empty()||prev_resource.as_ref().is_some_and(|x|x!=&rs)||prev_env.as_ref().is_some_and(|x|x!=&es){return Err(stale())}
   prev_resource=Some(rs);prev_env=Some(es);
 }
 if resource_targets.len()>16||env_targets.len()>16{return Err(stale())}
 let target_ids:Vec<_>=resource_targets.into_values().collect();
 let resources=crate::resource_ledger::suite_check(data,c,p,&target_ids,&members).map_err(|_|why("模型物理记录或消费者"))?;
 let fresh_resources=crate::resource_ledger::projection(root,&o.snapshot,&rr.recognition,&rec,&ctx.volume,ctx.depth);if fresh_resources["state"]!="complete"||resources.iter().any(|g|!fresh_resources["items"].as_array().is_some_and(|v|v.contains(g))){return Err(why("模型配置复扫"))}
 let mut environments=Vec::new();for(path,id)in env_targets{let e=crate::environment_ledger::suite_check(data,c,&ctx.rid,&ctx.sid,&path)?;if e["row"]["identity"]!=id{return Err(stale())}environments.push(e)}
 Ok(json!({"revision":ctx.revision,"root":ctx.root,"root_id":ctx.rid,"session_id":ctx.sid,"root_identity":root_identity,"suite":suite,"members":members,"assets":claims,"edges":old,"resource_targets":target_ids,"resource_groups":resources,"environment_targets":environments,"environment_claims":env_claims}))
}
/// Generic review can register an independently confirmed parent (the original
/// R05 flow), but cannot revive a historical loose suite assertion.
pub(crate) fn generic_guards(data:&Path,c:&Connection,sid:&str,ids:&[String],rev:i64)->R<Vec<Value>>{
 // Avoid touching large evidence for ordinary review operations.
 let mut candidates=Vec::new();
 for id in ids{
  let raw:String=c.query_row("SELECT proposed_asset_json FROM discovery_candidates WHERE id=? AND scan_id=?",params![id,sid],|r|r.get(0))?;
  let cand:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
  if cand["kind"]=="package"||cand["suite_claim_v93"]==true{candidates.push(cand);}
 }
 if candidates.is_empty(){return Ok(vec![])}
 let raw:String=c.query_row("SELECT summary_json FROM scan_sessions WHERE id=? AND length(CAST(summary_json AS BLOB))<=5000000",[sid],|r|r.get(0))?;
 let summary:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
 let targets:BTreeSet<_>=summary["relation_evidence_v1"]["edges"].as_array().into_iter().flatten().filter(|e|e["kind"]=="parent_child").filter_map(|e|e["to"].as_str()).collect();
 let mut guards=Vec::new();
 for cand in candidates{
  let rid=val(&cand,"root_id")?;let rel=val(&cand,"path")?;
  if summary["suite_declaration_policy_v93"]!="strict_v93_r3"{return Err(why("历史整合包或合集来源须重新扫描"))}
  if cand["suite_claim_v93"]==true&&(!targets.contains(rel)||summary["relation_evidence_v1"]["state"]!="complete"){return Err(why("合集关系证据不足"))}
  if !targets.contains(rel){continue}
  if guards.len()>=4{return Err(why("请分批核验合集"))}
  let claim=plan(data,c,&json!({"root_id":rid,"session_id":sid,"relative_path":rel,"expected_revision":rev}))?;
  guards.push(json!({"root":claim["root"],"path":rel,"entry":claim["assets"][0]["entry"],"document":claim["assets"][0]["document"]}));
 }
 Ok(guards)
}
pub(crate) fn generic_guard_matches(p:&Path,g:&Value)->bool{
 let Some(root)=g["root"].as_str().map(Path::new)else{return false};
 let Some(rel)=g["path"].as_str()else{return false};
 if p!=full(root,rel){return true}
 let Some(ep)=g["entry"]["path"].as_str()else{return false};
 if pandian_scanner::observe_file_receipt(&full(root,ep),4*1024*1024).as_ref()!=Some(&g["entry"]["stamp"]){return false}
 let Some(docs)=g["document"]["all_documents"].as_array()else{return false};
 docs.iter().all(|d|relative(d["path"].as_str().unwrap_or(""))&&pandian_scanner::observe_file_receipt(&full(root,d["path"].as_str().unwrap()),8192).as_ref()==Some(&d["stamp"]))
 &&pandian_scanner::jpackage_runtime::directory_names_receipt(p).as_ref()==Some(&g["document"]["directory"])
}
pub fn preview(data:&Path,p:&Value)->R<Value>{keys(p,&["root_id","session_id","relative_path","expected_revision"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(data,&t,p)?;
 Ok(json!({"digest":hash(&x),"expected_revision":x["revision"],"members":x["members"],"parent":x["suite"],"child_count":x["members"].as_array().unwrap().len(),"shared_resources":x["resource_groups"].as_array().unwrap().len(),"environments":x["environment_targets"].as_array().unwrap().len(),"creates_parent":x["assets"][0]["existing"].is_null(),"repairs_locked_parent_entry_identity":!x["assets"][0]["repair"].is_null(),"launch_locked":true,"disk_mutation":false}))}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","relative_path","expected_revision","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请预览后确认登记合集与共享资源，不会运行"))}
 let c=connection(data,false)?;let read=c.unchecked_transaction()?;let pre=plan(data,&read,p)?;if p["digest"]!=hash(&pre){return Err(stale())}drop(read);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let x=plan(data,&t,p)?;if p["digest"]!=hash(&x){return Err(stale())}
 let r=x["revision"].as_i64().ok_or_else(stale)?;let next=r.checked_add(1).ok_or_else(stale)?;
 let ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,r],|r|r.get(0))?;if !ok{return Err(stale())}
 let root=Path::new(val(&x,"root")?);let sid=val(&x,"session_id")?;let rid=val(&x,"root_id")?;let mut map=BTreeMap::new();let mut created=Vec::new();let mut relations=Vec::new();let mut repairs=Vec::new();
 for a in x["assets"].as_array().ok_or_else(bad)?{
  let rel=val(a,"path")?;let abs=full(root,rel);let name=abs.file_name().and_then(|s|s.to_str()).ok_or_else(bad)?;let path=abs.to_string_lossy().replace('\\',"/");
  let id=&a["identity"];let kind=val(a,"kind")?;let entry=&a["entry"];let program=full(root,val(entry,"path")?).to_string_lossy().replace('\\',"/");
  let aid=if a["existing"].is_object(){
   if a["repair"].is_object(){let rep=&a["repair"];if t.execute("UPDATE entrypoints SET target_file_id=? WHERE id=? AND deployment_id=? AND target_file_id IS NULL AND requires_review=1 AND created_by='scan'",params![val(rep,"file_id")?,val(rep,"entrypoint_id")?,val(rep,"deployment_id")?])?!=1{return Err(stale())}repairs.push(rep.clone());}
   val(&a["existing"],"asset_id")?.to_owned()
  }else{
   let(aid,did,eid)=(uid()?,uid()?,uid()?);let origin=json!({"source":"explicit_suite_v77","root_id":rid,"source_session_id":sid,"physical_identity":id,"runtime_verified":false,"explicit_user_confirmation":true});
   t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,?,datetime('now'),datetime('now'))",params![aid,format!("item-{aid}"),name,kind])?;
   t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,source_origin_json,last_seen_scan_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'unknown',?,?,datetime('now'),datetime('now'))",params![did,aid,name,path,path,val(id,"volume_id")?,val(id,"file_id")?,origin.to_string(),sid])?;
   t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,working_dir,requires_review,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,'primary',?,?,?,1,?,'user',datetime('now'),datetime('now'))",params![eid,did,Path::new(&program).file_name().and_then(|s|s.to_str()).ok_or_else(bad)?,val(entry,"kind")?,program,path,val(&entry["stamp"]["identity"],"file_id")?])?;
   created.push(json!({"asset_id":aid,"deployment_id":did,"entrypoint_id":eid,"origin":origin}));aid
  };map.insert(rel.to_owned(),aid);
 }
 let parent=map.get(val(&x,"suite")?).ok_or_else(stale)?.clone();
 for e in x["edges"].as_array().ok_or_else(bad)?.iter().filter(|e|e["kind"]=="parent_child"){
  let id=uid()?;let child=map.get(val(e,"from")?).ok_or_else(stale)?;
  t.execute("INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'parent_child','explicit',?,'user',datetime('now'))",params![id,parent,child,json!({"format":"explicit_suite_v77","edge":e,"document":x["assets"][0]["document"],"launcher":x["assets"][0]["entry"],"source_scan_id":sid,"runtime_verified":false}).to_string()])?;relations.push(id)
 }
 let mut env_map=BTreeMap::new();let mut created_env=Vec::new();
 for e in x["environment_targets"].as_array().ok_or_else(bad)?{
  let path=val(&e["row"],"path")?;let (id,new)=crate::environment_ledger::suite_insert(data,&t,rid,sid,path)?;if new{created_env.push(id.clone())}env_map.insert(path.to_owned(),id);
 }
 for e in x["environment_claims"].as_array().ok_or_else(bad)?{
  let id=uid()?;t.execute("INSERT INTO asset_relations(id,source_asset_id,target_env_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'uses_env','config_ref',?,'user',datetime('now'))",params![id,map.get(val(e,"child")?).ok_or_else(stale)?,env_map.get(val(e,"environment")?).ok_or_else(stale)?,json!({"format":"explicit_suite_v77","claim":e["claim"],"source_scan_id":sid,"runtime_verified":false}).to_string()])?;relations.push(id)
 }
 let members=x["members"].as_array().ok_or_else(bad)?.iter().map(|v|v.as_str().map(str::to_owned).ok_or_else(bad)).collect::<R<Vec<_>>>()?;
 let (res,mut resource_relations)=crate::resource_ledger::suite_insert(data,&t,p,x["resource_targets"].as_array().ok_or_else(bad)?,&members)?;
 relations.append(&mut resource_relations);
 let batch=uid()?;
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,r,next,json!({"operation":"suite_register_v77","assets":created,"relations":relations,"resources":res,"environments":created_env,"repairs":repairs}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'suite.register',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"parent_asset_id":parent,"child_count":members.len(),"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"parent_asset_id":parent,"new_assets":created.len(),"children":members.len(),"resources":res.len(),"environment_count":env_map.len(),"created_environment_count":created_env.len(),"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","仅撤销合集新增台账，不碰磁盘"))}
 let batch=val(p,"batch_id")?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;no_scan(&t)?;let r=rev(&t)?;
 if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let(after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if after!=r||undone||v["operation"]!="suite_register_v77"{return Err(stale())}
 let edges=v["relations"].as_array().filter(|v|v.len()<=1024).ok_or_else(stale)?;
 for e in edges{let id=e.as_str().ok_or_else(stale)?;if t.execute("DELETE FROM asset_relations WHERE id=? AND created_by='user'",[id])?!=1{return Err(stale())}}
 for resource in v["resources"].as_array().ok_or_else(stale)?{let id=resource.as_str().ok_or_else(stale)?;
  let clean:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM resource_file_identities WHERE resource_id=?1) AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE target_resource_id=?1)",[id],|r|r.get(0))?;
  if !clean||t.execute("DELETE FROM shared_resources WHERE id=?",[id])?!=1{return Err(stale())}
 }
 for env in v["environments"].as_array().ok_or_else(stale)?{let id=env.as_str().ok_or_else(stale)?;
  let clean:bool=t.query_row("SELECT NOT EXISTS(SELECT 1 FROM asset_relations WHERE target_env_id=?1) AND NOT EXISTS(SELECT 1 FROM entrypoints WHERE env_id=?1)",[id],|r|r.get(0))?;
  if !clean||t.execute("DELETE FROM environments WHERE id=? AND json_extract(metadata_json,'$.source')='observed_environment_v66'",[id])?!=1{return Err(stale())}
 }
 for a in v["assets"].as_array().ok_or_else(stale)?{
  let id=val(a,"asset_id")?;let good:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id WHERE a.id=?1 AND a.revision=1 AND d.id=?2 AND d.revision=1 AND e.id=?3 AND e.requires_review=1 AND d.source_origin_json=?4) AND (SELECT count(*) FROM deployments WHERE asset_id=?1)=1 AND (SELECT count(*) FROM entrypoints WHERE deployment_id=?2)=1 AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1)",params![id,val(a,"deployment_id")?,val(a,"entrypoint_id")?,a["origin"].to_string()],|r|r.get(0))?;
  if !good||t.execute("DELETE FROM assets WHERE id=? AND revision=1",[id])?!=1{return Err(stale())}
 }
 for rep in v["repairs"].as_array().ok_or_else(stale)?{if t.execute("UPDATE entrypoints SET target_file_id=NULL WHERE id=? AND deployment_id=? AND target_file_id=? AND requires_review=1 AND created_by='scan'",params![val(rep,"entrypoint_id")?,val(rep,"deployment_id")?,val(rep,"file_id")?])?!=1{return Err(stale())}}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;t.commit()?;Ok(json!({"undone_batch":batch,"global_revision":next,"disk_mutation":false}))
}
/// Formal relationship read-back from the actual ledger, independent of current discovery.
pub(crate) fn attach(c:&Connection,id:&str,a:&mut Value)->R<()>{
 let mut q=c.prepare("SELECT r.id,r.source_asset_id,r.target_asset_id,p.display_name,ch.display_name,ch.is_pinned FROM asset_relations r JOIN assets p ON p.id=r.source_asset_id JOIN assets ch ON ch.id=r.target_asset_id WHERE r.relation_type='parent_child' AND (r.source_asset_id=?1 OR r.target_asset_id=?1) ORDER BY ch.is_pinned DESC,ch.display_name,r.id LIMIT 101")?;
 let children=q.query_map([id],|r|Ok(json!({"relation_id":r.get::<_,String>(0)?,"parent_asset_id":r.get::<_,String>(1)?,"child_asset_id":r.get::<_,String>(2)?,"parent_name":r.get::<_,String>(3)?,"child_name":r.get::<_,String>(4)?,"child_is_pinned":r.get::<_,bool>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut q=c.prepare("SELECT DISTINCT s.id,s.name,s.canonical_path,s.file_size_bytes,s.protection_level FROM shared_resources s JOIN asset_relations r ON r.target_resource_id=s.id AND r.relation_type='uses_resource' WHERE s.resource_type='model' AND (r.source_asset_id=?1 OR r.source_asset_id IN (SELECT target_asset_id FROM asset_relations WHERE source_asset_id=?1 AND relation_type='parent_child')) ORDER BY s.id LIMIT 101")?;
 let mut resources=q.query_map([id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"logical_bytes":r.get::<_,Option<i64>>(3)?,"protection":r.get::<_,String>(4)?,"historical":true})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 for resource in &mut resources{
  let rid=val(resource,"id")?;let n:i64=c.query_row("SELECT count(DISTINCT source_asset_id) FROM asset_relations WHERE target_resource_id=? AND relation_type='uses_resource'",[rid],|r|r.get(0))?;
  let mut q=c.prepare("SELECT DISTINCT a.id,a.display_name FROM assets a JOIN asset_relations r ON r.source_asset_id=a.id WHERE r.target_resource_id=? AND r.relation_type='uses_resource' ORDER BY a.display_name,a.id LIMIT 100")?;
  let consumers=q.query_map([rid],|r|Ok(json!({"asset_id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
  resource["consumer_count"]=json!(n);resource["consumers"]=json!(consumers);resource["runtime_verified"]=json!(false);
 }
 let mut q=c.prepare("SELECT DISTINCT e.id,e.name,e.root_path,e.env_type FROM environments e JOIN asset_relations r ON r.target_env_id=e.id AND r.relation_type='uses_env' WHERE COALESCE(json_extract(r.evidence_json,'$.format'),'')!='explicit_jpackage_bundled_v92' AND (r.source_asset_id=?1 OR r.source_asset_id IN (SELECT target_asset_id FROM asset_relations WHERE source_asset_id=?1 AND relation_type='parent_child')) ORDER BY e.id LIMIT 101")?;
 let env=q.query_map([id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,"runtime_verified":false})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 a["suite_members"]=json!(children.iter().take(100).collect::<Vec<_>>());a["suite_shared_resources"]=json!(resources.iter().take(100).collect::<Vec<_>>());a["suite_shared_environments"]=json!(env.iter().take(100).collect::<Vec<_>>());a["suite_relations_truncated"]=json!(children.len()>100||resources.len()>100||env.len()>100);Ok(())
}

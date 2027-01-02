use super::*;
use std::{path::PathBuf,collections::{BTreeSet,BTreeMap},time::Instant};
use pandian_native_catalog_bridge::{publish,publish_cancellable,Scope};
use pandian_m1_session_evidence::{collect_one,collect_session_with_rules,ScannedRoot,Includes,MenuLimits};
fn id()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn allowed(p:&Value,keys:&[&str])->R<()>{
 if p.as_object().is_none_or(|v|v.keys().any(|k|!keys.contains(&k.as_str()))){return Err(err("ERR_VALIDATION","请求参数无效"))}Ok(())
}
pub fn add_root(data:&Path,p:&Value)->R<Value>{
 allowed(p,&["path","depth"])?;
 let raw=p["path"].as_str().ok_or_else(||err("ERR_VALIDATION","须明确选择本机目录"))?;
 let depth=p.get("depth").map_or(Some(6),Value::as_u64).filter(|d|*d<=32).ok_or_else(||err("ERR_VALIDATION","深度须为0至32"))?;
 let path=PathBuf::from(raw);
 let vol=pandian_scanner::registerable_scope(&path,data).map_err(|_|err("ERR_IO_PERMISSION","目录不是可验证的本机独立范围，或与台账重叠"))?;
 let normalized=path.to_str().ok_or_else(||err("ERR_VALIDATION","路径不可表示"))?.replace('\\',"/");
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if let Some((existing,oldvol))=tx.query_row("SELECT id,volume_id FROM scan_roots WHERE path=?",[&normalized],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?))).optional()?{
   if oldvol.as_deref()!=Some(&vol){return Err(err("ERR_VALIDATION","已登记路径卷身份变更，需复核"))}
   return Ok(json!({"root_id":existing,"path":normalized,"already_saved":true,"scanned":false}))
 }
 let new=id()?;
 tx.execute("INSERT INTO scan_roots(id,path,volume_id,max_depth,created_at) VALUES(?,?,?,?,datetime('now'))",params![new,normalized,vol,depth])?;
 bump(&tx)?;
 tx.commit()?;
 Ok(json!({"root_id":new,"path":normalized,"already_saved":false,"scanned":false}))
}
fn bump(t:&rusqlite::Transaction)->R<()>{
 if t.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=datetime('now') WHERE id=1 AND global_revision<9223372036854775807",[]) ?!=1{return Err(err("ERR_DB_INCOMPATIBLE","修订号无法推进"))}Ok(())
}
pub fn roots(c:&Connection,p:&Value)->R<Value>{
 allowed(p,&[])?;
 let t=c.unchecked_transaction()?;let revision:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let mut st=t.prepare("SELECT id,path,max_depth,is_enabled,last_baseline_scan_id FROM scan_roots ORDER BY created_at DESC,id LIMIT 101")?;
 let rows=st.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"path":r.get::<_,String>(1)?,"depth":r.get::<_,u8>(2)?,"enabled":r.get::<_,bool>(3)?,"baseline":r.get::<_,Option<String>>(4)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>100{return Err(err("ERR_VALIDATION","登记目录超过当前界面上限"))}drop(st);t.commit()?;Ok(json!({"items":rows,"read_only":true,"revision":revision}))
}
fn unavailable_snapshot(status:&str,reason:&str)->Value{
 json!({"schema_version":"1.0","run":{"status":status,"incomplete":true,"entries_enumerated":0},
    "coverage":[{"path":".","status":status,"reason":reason}],"observations":[]})
}
#[cfg(windows)]
fn scope_observation_failure(e:pandian_m1_scopes::Error)->Option<(&'static str,&'static str)>{
 use pandian_m1_scopes::Error::*;
 Some(match e {
    Unavailable|NoMedia|NotReady=>("offline","scope_volume_offline"),
    AccessDenied=>("failed","permission_denied"),
    ReparsePoint=>("failed","symlink_or_reparse"),
    VolumeChanged=>("failed","scope_identity_changed"),
    _=>return None,
 })
}
pub(crate) fn observe_root(data:&Path,p:&Value,batch:Option<&str>,budget:crate::scan_jobs::FsBudget)->R<ObservedRoot>{
 allowed(p,&["root_id","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认后才开始只读扫描"))}
 let rid=p["root_id"].as_str().filter(|v|!v.is_empty()&&v.len()<=128).ok_or_else(||err("ERR_VALIDATION","须选择已登记根"))?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;
 let rev:i64=tx.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let (path,vol,depth,excluded,enabled):(String,Option<String>,u8,String,bool)=tx.query_row("SELECT path,volume_id,max_depth,exclude_patterns_json,is_enabled FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","未登记目录"))?;
 if !enabled{return Err(err("ERR_VALIDATION","目录已禁用"))}
 let rule_state=crate::rule_config::snapshot(&tx)?.receipt;
 if let Some(task)=batch{crate::scan_jobs::assert_rules(&tx,task,&rule_state)?;}
 pandian_review_commit::manual_pin::validate_overrides(&tx).map_err(|_|err("ERR_VALIDATION","存在发现层尚不支持的人工覆盖，拒绝扫描写入候选"))?;
 tx.commit()?;drop(c);
 let vol=vol.ok_or_else(||err("ERR_VALIDATION","目录缺少卷身份"))?;
 let mut exclusions:BTreeSet<String>=serde_json::from_str(&excluded).map_err(|_|err("ERR_VALIDATION","范围排除规则无效"))?;
 let scope_partition=if let Some(task)=batch{crate::scan_jobs::assert_observed_root(data,task,rid,&path,&vol,depth,&excluded)?;crate::scan_jobs::nested_exclusions(data,task,rid)?}else{BTreeSet::new()};
 let user_exclusions=exclusions.clone();
 exclusions.extend(scope_partition.iter().cloned());
 if exclusions.iter().any(|v|v.contains(['*','?','\\',':'])||v.split('/').any(|s|s.is_empty()||s=="."||s=="..")){return Err(err("ERR_VALIDATION","仅支持明确相对排除路径"))}
 let root=PathBuf::from(&path);
 let start=Instant::now();
 use pandian_m1_session_evidence::scan_profile::{Accumulator,Span};
 let profile_scope=Span::start();
 let mut profile_open=Accumulator::new();let mut profile_checkpoint=Accumulator::new();
 let mut user_cancel=false;let mut control_failed=false;let mut budget_hit=None;let mut last_check=0usize;let mut last_time=Instant::now();
 let monitor=|n:usize|{if let Some(task)=batch{
   // Unit/native qualification build only. The actual filesystem walker
   // invokes this callback with its actual count after retrieving each
   // directory entry. No production IPC, sleep, counter or cancel behavior
   // is changed; the test simply issues the normal public cancel at n=500.
   #[cfg(test)] exact_cancel_contract::at_actual_observation(data,task,n);
   if n==0||n-last_check.min(n)>=64||last_time.elapsed()>Duration::from_millis(250){
      last_check=n;last_time=Instant::now();
      match crate::scan_jobs::observe(data,task,n,&mut profile_open,&mut profile_checkpoint) {Ok(false)=>{},Ok(true)=>{user_cancel=true},Err(_)=>{control_failed=true}}
   }
 }
 if user_cancel||control_failed{return true;}
 if budget_hit.is_none(){
    budget_hit=if n>=budget.effective_entries{Some(if budget.batch_clamped{"batch_entry_budget_reached"}else{"root_entry_budget_reached"})}
        else if start.elapsed()>=Duration::from_millis(budget.max_ms){Some("root_time_budget_reached")}else{None};
 }
 budget_hit.is_some()};
 #[cfg(windows)]
 let unobserved=|state:&str,reason:&str|ObservedRoot{rid:rid.into(),path:path.clone(),volume:vol.clone(),depth,revision:rev,root:root.clone(),rule_state:rule_state.clone(),
   snapshot:{let mut v=unavailable_snapshot(state,reason);v["run"]["filesystem_budget"]=budget.receipt(
        start.elapsed().as_millis().min(u64::MAX as u128) as u64,Some("filesystem_not_observed"));v},status:state.into(),scope_plan:None,lease:None};
 let scope_plan=if let Some(task)=batch{
   match crate::scan_jobs::scope_plan_for_root(data,task,rid){
      Ok(plan)=>plan,
      Err(e)=>{
         #[cfg(windows)] if e.code=="ERR_STALE_REVISION"{
            if let Err(failure)=pandian_m1_scopes::lease(&path){
               if let Some((status,reason))=scope_observation_failure(failure){return Ok(unobserved(status,reason))}
            }
         }
         return Err(e)
      }
   }
 }else{None};
 #[cfg(windows)] let lease=if let Some(plan)=&scope_plan{
   let root=plan["root"]["path"].as_str().ok_or_else(||err("ERR_VALIDATION","范围计划缺少根"))?;
   let held=match pandian_m1_scopes::lease(root){
      Ok(held)=>held,
      Err(e)=>{if let Some((status,reason))=scope_observation_failure(e){return Ok(unobserved(status,reason))}
           return Err(err("ERR_IO_PERMISSION","无法安全锁定已选择范围"));}
   };
   let actual=held.directories.last().map(|v|serde_json::to_value(&v.identity).ok()).flatten().ok_or_else(||err("ERR_IO_PERMISSION","范围身份缺失"))?;
   if actual!=plan["root"]["identity"]{return Err(err("ERR_STALE_REVISION","选择的物理卷或目录已变化"))}
   Some(held)
 }else{None};
 profile_scope.finish("filesystem_scope_setup",1);
 let profile_snapshot=Span::start();
 let mut observed=match if let Some(plan)=&scope_plan{
   let root_id=json!({"volume_id":plan["root"]["identity"]["volume_id"],"file_id":plan["root"]["identity"]["file_id"]});
   let protected=plan["exclusion_anchors"].as_array().ok_or_else(||err("ERR_VALIDATION","保护范围缺少"))?.iter().map(|a|{
      let path=a["absolute"].as_str().ok_or_else(||err("ERR_VALIDATION","保护范围路径缺少"))?;
      let rel=a["relative"].as_str().map(str::to_owned);
      let id=json!({"volume_id":a["identity"]["volume_id"],"file_id":a["identity"]["file_id"]});
      Ok((PathBuf::from(path),rel,id))
   }).collect::<R<Vec<_>>>()?;
   pandian_scanner::planned_snapshot(&root,&vol,&root_id,depth,exclusions,&protected,monitor)
 }else{
   let pinned=if let Some(task)=batch{crate::scan_jobs::explicit_chain(data,task,rid)?}else{None};
   pinned.map(Ok).unwrap_or_else(||pandian_scanner::simulation_scope(&root,data,&vol)).and_then(|chain|pandian_scanner::simulation_snapshot(&root,data,&vol,depth,exclusions,&chain,monitor))
 }{
   Ok(v)=>v,Err(e)=>{
     let (state,reason)=match e.kind(){
         std::io::ErrorKind::PermissionDenied=>("failed","permission_denied"),
         std::io::ErrorKind::NotFound|std::io::ErrorKind::NotConnected=>("offline","scope_volume_offline"),
         _=>("failed","scope_not_available"),
     };unavailable_snapshot(state,reason)
   }
 };
 profile_snapshot.finish("filesystem_snapshot_inclusive",observed["run"]["entries_enumerated"].as_u64().unwrap_or(0) as usize);
 profile_open.finish("filesystem_control_connection",);
 profile_checkpoint.finish("filesystem_control_sql",);
 let status=if user_cancel{"canceled"}else if control_failed{"failed"}else{observed["run"]["status"].as_str().unwrap_or("failed")};
 let final_status=status.to_owned();
 if let Some(coverage)=observed["coverage"].as_array_mut(){
    if user_cancel||control_failed{
       coverage.retain(|v|v["reason"]!="observation_control_stopped");
       coverage.push(if user_cancel{json!({"path":".","status":"canceled","reason":"explicit_cancel"})}
         else{json!({"path":".","status":"failed","reason":"scan_control_unavailable"})});
    }else if let Some(reason)=budget_hit{
       coverage.retain(|v|v["reason"]!="observation_control_stopped");
       coverage.push(json!({"path":".","status":"skipped","reason":reason}));
    }
    for row in coverage.iter_mut().filter(|r|r["reason"]=="explicit_user_exclusion"){
        let Some(relative)=row["path"].as_str()else{continue};
        let normalized=|p:&str|if cfg!(windows){p.to_lowercase()}else{p.to_owned()};
        let rel=normalized(relative);
        let explicitly=user_exclusions.iter().map(|p|normalized(p)).any(|p|rel==p||rel.strip_prefix(&p).is_some_and(|s|s.starts_with('/')));
        if !explicitly&&scope_partition.iter().map(|p|normalized(p)).any(|p|p==rel){
            row["rule_id"]=json!("system.scope.partitioned_selected_child");
        }
    }
 }
 if user_cancel||control_failed{observed["run"]["status"]=json!(&final_status);observed["run"]["incomplete"]=json!(true);}
 let end_reason=if user_cancel{Some("explicit_cancel")}else if control_failed{Some("scan_control_unavailable")}
    else if budget_hit.is_some(){budget_hit}else if final_status=="limited"{Some("scanner_internal_limit")}
    else if final_status!="completed"{Some("filesystem_not_observed")}else{None};
 observed["run"]["filesystem_budget"]=budget.receipt(start.elapsed().as_millis().min(u64::MAX as u128) as u64,end_reason);

 Ok(ObservedRoot{rid:rid.into(),path,volume:vol,depth,revision:rev,root,rule_state,snapshot:observed,status:final_status,scope_plan,#[cfg(windows)] lease})
}
pub(crate) struct ObservedRoot{
 pub rid:String,pub path:String,pub volume:String,pub depth:u8,pub revision:i64,pub root:PathBuf,pub snapshot:Value,pub status:String,pub scope_plan:Option<Value>,pub rule_state:Value,
 #[cfg(windows)] pub(crate) lease:Option<pandian_m1_scopes::RootLease>,
}
impl ObservedRoot{
 pub fn evidence_input(&self)->ScannedRoot<'_>{ScannedRoot{root_id:&self.rid,root:&self.root,expected_volume:&self.volume,snapshot:&self.snapshot}}
}
fn source_receipt(status:&str,reason:&str)->Value{json!({"status":status,"reason":reason})}
fn conservative_policy(sources:&Value,opts:Includes,failed:bool)->Value{
 let unavailable=failed||!cfg!(windows);
 let status=if unavailable{"unavailable"}else if sources["provider_coverage_complete"]==true{"complete"}else{"partial"};
 let reason=if failed{"session_fusion_unavailable"}else if !cfg!(windows){"unsupported_platform"}else if status=="complete"{"provider_reported_complete"}else{"provider_not_confirmed"};
 let native=if opts.windows_installation_evidence{source_receipt(status,reason)}else{source_receipt("not_requested","user_not_selected")};
 let menu=if opts.windows_start_menu{source_receipt(if status=="complete"&&sources["start_menu"]=="not_run_no_scoped_executable"{"complete"}else if unavailable{"unavailable"}else{"partial"},if unavailable{reason}else{"menu_coverage_not_independently_confirmed"})}else{source_receipt("not_requested","user_not_selected")};
 json!({"sources":{"registry":native,"pe_version":native,"app_paths":native,"start_menu":menu,"path":source_receipt("not_requested","provider_not_enabled")}})
}
/// Construct a narrow, same-scan observation receipt from actual engine edges.
/// Components can be intentionally absent from discovery_candidates.
pub(crate) fn relation_projection(snapshot:&Value,recognition:&Value,volume:&str,status:&str,
 verify:impl Fn(&str)->Option<Value>)->(Value,Value){
 use pandian_native_catalog_bridge::relation_evidence as policy;
 use std::collections::{BTreeMap,BTreeSet};
 let raw=recognition["relations"].as_array();
 let total=raw.map_or(0,Vec::len);
 let observations=snapshot["observations"].as_array();
 let coverage=snapshot["coverage"].as_array();
 if status!="completed"||raw.is_none()||observations.is_none()||coverage.is_none(){
    return (policy::receipt("unavailable",total,vec![]),json!([]))
 }
 let covered=policy::Coverage::new(coverage.expect("checked coverage"));
 let mut demand=BTreeSet::new();let mut edges=Vec::new();let mut requests=Vec::new();let mut triplets=BTreeSet::new();
 // Bound endpoint allocation even when the engine reports a large set; every
 // edge not selected for this bounded pass is recorded as withheld.
 for edge in raw.into_iter().flatten(){
    if requests.len()>=policy::MAX_EDGES{break}
    let (Some(from),Some(to),Some(kind))=(edge["from"].as_str(),edge["to"].as_str(),edge["kind"].as_str())else{continue};
    if from==to||!policy::relation_path(from)||!policy::relation_path(to)||!policy::relation_type(kind)||!covered.contains(from)||!covered.contains(to)||!triplets.insert((from,to,kind)){continue;}
    demand.insert(from);demand.insert(to);requests.push((from,to,kind));
 }
 let mut observed=BTreeMap::new();let mut aliases=BTreeSet::new();
 for row in observations.into_iter().flatten(){
    let Some(p)=row["path"].as_str().filter(|p|demand.contains(p))else{continue};
    if !matches!(row["kind"].as_str(),Some("file"|"directory")){continue;}
    let Some(id)=policy::relation_identity(&row["identity"],volume)else{continue};
    if observed.insert(p,id).is_some(){aliases.insert(p);}
 }
 let begin=std::time::Instant::now();
 let mut looked= BTreeMap::<&str,bool>::new();
 let mut endpoints=BTreeMap::new();let mut bytes=0usize;
 for (from,to,kind) in requests {
    let (Some(&fi),Some(&ti))=(observed.get(from),observed.get(to))else{continue};
    if fi==ti||aliases.contains(from)||aliases.contains(to){continue;}
    let same_now=|p:&str,id:(&str,&str)|begin.elapsed()<Duration::from_secs(2)
       &&verify(p).as_ref().and_then(|r|policy::relation_identity(r,volume))==Some(id);
    // Do not hold a database write transaction while reopening observed files.
    let from_ok=*looked.entry(from).or_insert_with(||same_now(from,fi));
    let to_ok=*looked.entry(to).or_insert_with(||same_now(to,ti));
    if !from_ok||!to_ok{continue;}
    let e=json!({"from":from,"to":to,"kind":kind,"from_identity":{"volume_id":fi.0,"file_id":fi.1},"to_identity":{"volume_id":ti.0,"file_id":ti.1}});
    let size=e.to_string().len().saturating_add(1);
    if bytes.saturating_add(size)>policy::MAX_BYTES{continue;}bytes+=size;
    endpoints.insert(from,fi);endpoints.insert(to,ti);edges.push(e);
 }
 let witnesses=endpoints.into_iter().map(|(path,(v,f))|json!({"path":path,"identity":{"volume_id":v,"file_id":f}})).collect::<Vec<_>>();
 let state=if edges.len()==total{"complete"}else{"partial"};
 (policy::receipt(state,total,edges),json!(witnesses))
}
/// Reopen physically observed documentary/launch/source endpoints for
/// repack-specific edges before commit. This is local evidence, not an
/// authenticated publisher or actual execution proof.
fn verify_distribution_witnesses(snapshot:&Value,recognition:&Value,volume:&str,mut verify:impl FnMut(&str,usize)->Option<Value>)->Option<BTreeSet<(String,String)>>{
 use std::collections::BTreeMap;
 let rows=snapshot["observations"].as_array()?;
 let index:BTreeMap<_,_>=rows.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();
 let candidates:BTreeMap<_,_>=recognition["candidates"].as_array().into_iter().flatten().filter_map(|c|Some((c["path"].as_str()?,c))).collect();
 let mut wrappers=BTreeMap::<(&str,&str),Vec<(&str,&Value)>>::new();
 for (&loc,row) in &index{
  let base=loc.rsplit_once('/').map_or(".",|(p,_)|p);
  for r in row["references"].as_array().into_iter().flatten().filter(|r|r["relation"]=="launches_source"){
    if let Some(target)=r["target"].as_str(){wrappers.entry((base,target)).or_default().push((loc,row));}
  }
 }
 let start=std::time::Instant::now();let mut checked_bytes=0usize;
 let mut current=|p:&str,limit:usize,expected:&Value|{
    let Some(row)=index.get(p)else{return false};
    let Some(size)=expected["size"].as_u64().filter(|n|*n<=limit as u64)else{return false};
    if checked_bytes.saturating_add(size as usize)>16*1024*1024{return false}checked_bytes+=size as usize;
    pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&row["kind"]=="file"&&row["identity"]["volume_id"]==volume&&
       row["identity"]==expected["identity"]&&row["size_bytes"]==expected["size"]&&expected["sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))&&
       start.elapsed()<Duration::from_secs(2)&&verify(p,limit).as_ref()==Some(expected)
 };
 let join=|base:&str,leaf:&str|if base=="."{leaf.to_owned()}else{format!("{base}/{leaf}")};
 let mut confirmed=BTreeSet::new();
 for edge in recognition["relations"].as_array().into_iter().flatten().filter(|e|e["kind"]=="bundled_component"){
   let (Some(f),Some(t))=(edge["from"].as_str(),edge["to"].as_str())else{continue};
   let Some(owner)=candidates.get(t).filter(|c|c["kind"]=="package"&&c["delivery_form"]=="repack")else{continue};
   if index.get(f).is_some_and(|r|r["references"].as_array().is_some_and(|a|a.iter().any(|x|x["relation"]=="bundled_component"&&x["target"]==t))){continue}
   if !owner["declared_evidence"].as_array().is_some_and(|v|v.iter().any(|d|d["fact"]=="third_party_distribution")){continue}
   let docs=owner["declared_evidence"].as_array().into_iter().flatten().filter(|d|d["fact"]=="third_party_distribution").filter_map(|d|d["path"].as_str());
   let wrapped=docs.into_iter().any(|doc|{
      let Some(d)=index.get(doc).filter(|d|d["details"]["content_truncated"]==false)else{return false};
      let Some(names)=d["text"].as_str().and_then(pandian_recognize_m1_dev::distribution_launch_names)else{return false};
      let doc_receipt=json!({"identity":d["identity"],"size":d["size_bytes"],"sha256":d["details"]["content_sha256"]});
      if !current(doc,8192,&doc_receipt){return false}
      let Some(items)=wrappers.get(&(t,f))else{return false};
      names.iter().all(|named|items.iter().find(|(loc,_)|loc.rsplit('/').next().unwrap_or("").to_lowercase()==*named).is_some_and(|(loc,row)|{
         let(Some(exe),Some(script))=(row["details"]["literal_wrapper_interpreter"].as_str(),row["details"]["literal_wrapper_script"].as_str())else{return false};
         let executable=join(t,exe);let source=join(t,script);
         if source.rsplit_once('/').map_or(".",|(p,_)|p)!=f{return false}
         let Some(proofs)=row["details"]["distribution_witnesses"].as_array().filter(|a|a.len()==4)else{return false};
         let mut seen=BTreeSet::new();let mut manifest=false;
         for proof in proofs{
           let Some(path)=proof["path"].as_str().filter(|p|seen.insert(*p))else{return false};
           let limit=if path==*loc{2048}else if path==executable{4*1024*1024}else if path==source{256*1024}
             else if !manifest&&["pyproject.toml","requirements.txt","setup.py"].iter().any(|n|join(f,n)==path){manifest=true;256*1024}else{return false};
           if proof["max_bytes"]!=limit||path==*loc&&proof["receipt"]["sha256"]!=row["details"]["literal_wrapper_sha256"]||!current(path,limit,&proof["receipt"]){return false}
         }
         manifest&&seen.contains(*loc)&&seen.contains(executable.as_str())&&seen.contains(source.as_str())
      }))
   });
   if !wrapped{return None}
   confirmed.insert((f.to_owned(),t.to_owned()));
 }
 Some(confirmed)
}
/// Verify each native RECORD relation against fresh bounded full-file
/// receipts before publishing. Ownership here is distribution membership,
/// never exclusive runtime use or permission to delete.
fn verify_record_witnesses(snapshot:&Value,recognition:&Value,volume:&str,mut read:impl FnMut(&str,usize)->Option<Value>,mut dir_read:impl FnMut(&str)->Option<Value>)->Option<BTreeSet<(String,String)>>{
 use std::collections::BTreeMap;
 let index:BTreeMap<_,_>=snapshot["observations"].as_array()?.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();
 let mut seen=BTreeSet::new();let mut receipts=BTreeMap::<String,Value>::new();let mut bytes=0usize;let start=std::time::Instant::now();let mut dirs=BTreeMap::<String,Value>::new();
 for edge in recognition["relations"].as_array().into_iter().flatten().filter(|e|e["kind"]=="distribution_member"){
   let (f,t)=(edge["from"].as_str()?,edge["to"].as_str()?);if !seen.insert((f.to_owned(),t.to_owned()))||seen.len()>256{return None}
   let member=index.get(f)?;let owner=index.get(t)?;
   if member["kind"]!="file"||owner["kind"]!="directory"||owner["identity"]["volume_id"]!=volume||member["identity"]["volume_id"]!=volume{return None}
   let proof=&member["details"]["distribution_record_witness"];
   if proof["owner"]!=t||proof["record_path"]!=format!("{t}/RECORD")||proof["metadata_path"]!=format!("{t}/METADATA"){return None}
   let base=proof["base"].as_str()?;
   if t.rsplit_once('/').map_or(".",|(p,_)|p)!=base||!(base=="."||f.strip_prefix(base).is_some_and(|p|p.starts_with('/'))){return None}
   let stamp=&proof["base_stamp"];
   if index.get(base)?["details"]["record_base_stamp"]!=*stamp||stamp["identity"]["volume_id"]!=volume{return None}
   if let Some(previous)=dirs.get(base){if previous!=stamp{return None}}else{if dir_read(base).as_ref()!=Some(stamp){return None}dirs.insert(base.into(),stamp.clone());}
   let peers=proof["peers"].as_array().filter(|a|!a.is_empty()&&a.len()<=64)?;
   let expected_owners:BTreeSet<_>=index.iter().filter(|(p,r)|r["kind"]=="directory"&&p.rsplit_once('/').map_or(".",|(parent,_)|parent)==base&&p.rsplit('/').next().unwrap_or("").to_ascii_lowercase().ends_with(".dist-info")).map(|(p,_)|*p).collect();
   let mut got=BTreeSet::new();let mut checks=vec![(f,4*1024*1024,&proof["member"])];
   for peer in peers{
      let o=peer["owner"].as_str()?;if !got.insert(o)||!expected_owners.contains(o)||peer["record_path"]!=format!("{o}/RECORD")||peer["metadata_path"]!=format!("{o}/METADATA"){return None}
      checks.push((peer["record_path"].as_str()?,64*1024,&peer["record"]));checks.push((peer["metadata_path"].as_str()?,64*1024,&peer["metadata"]));
   }
   if got!=expected_owners||!got.contains(t){return None}
   for (path,limit,expected) in checks{
     if !pandian_native_catalog_bridge::relation_evidence::relation_path(path){return None}
     let row=index.get(path)?;let size=expected["size"].as_u64().filter(|n|*n<=limit as u64)? as usize;
     if row["kind"]!="file"||row["identity"]!=expected["identity"]||row["size_bytes"]!=expected["size"]||row["identity"]["volume_id"]!=volume{return None}
     if let Some(old)=receipts.get(path){if old!=expected{return None}}
     else{
       bytes+=size;if bytes>16*1024*1024||start.elapsed()>=Duration::from_secs(2)||read(path,limit).as_ref()!=Some(expected){return None}
       receipts.insert(path.into(),expected.clone());
     }
   }
 }
 if dirs.iter().any(|(p,stamp)|dir_read(p).as_ref()!=Some(stamp)){return None}
 Some(seen)
}
fn project_record_members(snapshot:&Value,recognition:&mut Value,receipt:&Value,verified:&BTreeSet<(String,String)>){
 use std::collections::BTreeMap;
 if !snapshot["coverage"].as_array().is_some_and(|a|a.iter().all(|v|v["status"]=="completed"||v["status"]=="excluded"&&matches!(v["reason"].as_str(),Some("git_objects_not_traversed"|"dependency_or_build_boundary"|"protected_application_directory")))){return}
 let Some(cands)=recognition["candidates"].as_array_mut()else{return};
 let index:BTreeMap<String,usize>=cands.iter().enumerate().filter_map(|(i,r)|Some((r["path"].as_str()?.to_owned(),i))).collect();
 let mut added=BTreeSet::new();let mut rows=Vec::new();
 for edge in receipt["edges"].as_array().into_iter().flatten().filter(|e|e["kind"]=="distribution_member"){
   let (Some(f),Some(t))=(edge["from"].as_str(),edge["to"].as_str())else{continue};
   if !verified.contains(&(f.into(),t.into())){continue}
   // Preserve any existing independent software candidate without assigning
   // its owner field or overriding its tier. The separate record link is informational.
   if let Some(i)=index.get(f){cands[*i]["distribution_owner"]=json!(t);}
   else if added.insert(f){rows.push(json!({"path":f,"kind":"component","delivery_form":"single_file","primary_purpose":"unknown","tier":"excluded_log","confidence":0.9,"reason":"verified_distribution_record_member","distribution_owner":t,"identity":edge["from_identity"],"entries":[],"evidence":[{"rule":"distribution.record_sha256","source":"builtin"}]}))}
   if !index.contains_key(t)&&added.insert(t){rows.push(json!({"path":t,"kind":"resource","delivery_form":"unknown","primary_purpose":"unknown","tier":"excluded_log","confidence":0.9,"reason":"verified_distribution_record_anchor","identity":edge["to_identity"],"entries":[],"evidence":[{"rule":"distribution.record_anchor","source":"builtin"}]}))}
 }
 cands.extend(rows);cands.sort_by(|a,b|a["path"].as_str().cmp(&b["path"].as_str()));
}
/// Expose physically witnessed, literal CMake-linked static/object libraries
/// as non-actionable child projections rather than silently dropping them.
fn project_verified_components(snapshot:&Value,recognition:&mut Value,relations:&Value,volume:&str,distribution_witnesses:&BTreeSet<(String,String)>){
 use std::collections::{BTreeMap,BTreeSet};
 if snapshot["run"]["status"]!="completed"||relations["state"]!="complete"||!snapshot["coverage"].as_array().is_some_and(|a|a.iter().all(|v|v["status"]=="completed"||v["status"]=="excluded"&&matches!(v["reason"].as_str(),Some("git_objects_not_traversed"|"dependency_or_build_boundary"|"protected_application_directory")))){
    return
 }
 let Some(rows)=snapshot["observations"].as_array()else{return};let Some(candidates)=recognition["candidates"].as_array_mut()else{return};
 let index:BTreeMap<_,_>=rows.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();
 let mut owners=BTreeMap::<&str,BTreeSet<&str>>::new();
 for edge in relations["edges"].as_array().into_iter().flatten().filter(|r|r["kind"]=="bundled_component"){
    if let(Some(f),Some(t))=(edge["from"].as_str(),edge["to"].as_str()){owners.entry(f).or_default().insert(t);}
 }
 let existing:BTreeSet<String>=candidates.iter().filter_map(|r|r["path"].as_str().map(str::to_owned)).collect();
 let mut additions=Vec::new();
 for edge in relations["edges"].as_array().into_iter().flatten().filter(|r|r["kind"]=="bundled_component"){
    let(Some(f),Some(t))=(edge["from"].as_str(),edge["to"].as_str())else{continue};
    if additions.len()>=8192||existing.contains(f)||owners.get(f).is_none_or(|s|s.len()!=1)||f=="."||f==t||!(t=="."||f.strip_prefix(t).is_some_and(|p|p.starts_with('/'))){continue}
    let(Some(child),Some(parent))=(index.get(f),index.get(t))else{continue};
    if child["kind"]!="directory"||parent["kind"]!="directory"||child["identity"]!=edge["from_identity"]||parent["identity"]!=edge["to_identity"]||child["identity"]["volume_id"]!=volume||parent["identity"]["volume_id"]!=volume||child["identity"]==parent["identity"]{continue}
    let signals=child["signals"].as_array().cloned().unwrap_or_default();
    if signals.iter().any(|s|matches!(s.as_str(),Some("independent_cli"|"user_registered"))){continue}
    let Some(owner)=candidates.iter().find(|c|c["path"]==t&&c["tier"]=="auto_recommended"&&c["owner"].is_null()&&c["identity"]==parent["identity"])else{continue};
    let static_proof=owner["kind"]=="project"&&signals.iter().any(|s|s=="static_component")&&!signals.iter().any(|s|s=="service_entry")&&
       child["references"].as_array().is_some_and(|v|v.iter().any(|x|x["relation"]=="bundled_component"&&x["target"]==t));
    let distribution_proof=owner["kind"]=="package"&&owner["delivery_form"]=="repack"&&distribution_witnesses.contains(&(f.to_owned(),t.to_owned()));
    if !static_proof&&!distribution_proof{continue}
    let (reason,rule)=if static_proof{("verified_static_component_projection","component.literal_cmake_link")}else{("verified_distribution_component_projection","component.declared_distribution_literal_wrapper")};
    additions.push(json!({"path":f,"kind":"component","delivery_form":"unknown","primary_purpose":"development","tier":"excluded_log","confidence":0.9,"reason":reason,"owner":t,"identity":child["identity"],"entries":[],"evidence":[{"rule":rule,"source":"builtin","confidence":0.9,"kind":"component","delivery":"unknown"}],"protected":false}));
 }
 candidates.extend(additions);candidates.sort_by(|a,b|a["path"].as_str().cmp(&b["path"].as_str()));
}
/// Native, read-only environment view; keep environments separate from
/// the independent software list. Evidence is observed marker+identity,
/// not an assertion that the interpreter runs or who actually uses it.
fn environment_projection(snapshot:&Value,recognition:&Value,volume:&str,mut verify:impl FnMut(&str)->Option<Value>)->Value{
 use std::collections::BTreeMap;
 let raw=recognition["resources"].as_array().into_iter().flatten().filter(|x|x["kind"]=="environment").collect::<Vec<_>>();
 let mut result=json!({"version":1,"source":"same_scan_environment_markers","state":"unavailable","total_recognized":raw.len(),"withheld":raw.len(),"items":[]});
 if snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false{return result}
 let Some(obs)=snapshot["observations"].as_array()else{return result};
 let Some(cov)=snapshot["coverage"].as_array()else{return result};
 let index:BTreeMap<_,_>=obs.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();
 let covered=pandian_native_catalog_bridge::relation_evidence::Coverage::new(cov);
 let clock=std::time::Instant::now();let mut seen=BTreeSet::new();let mut rows=Vec::new();let mut bytes=0usize;
 let mut check=|path:&str,row:&Value|{
    covered.contains(path)&&pandian_native_catalog_bridge::relation_evidence::relation_path(path)&&row["identity"]["volume_id"]==volume&&row["identity"]["file_id"].as_str().is_some_and(|s|!s.is_empty())&&clock.elapsed()<Duration::from_secs(2)&&verify(path).as_ref()==Some(&row["identity"])
 };
 for r in &raw{
    if rows.len()>=256{break}
    let Some(path)=r["path"].as_str()else{continue};
    let Some(env)=index.get(path).filter(|o|o["kind"]=="directory")else{continue};
    let join=|suffix:&str|if path=="."{suffix.to_owned()}else{format!("{path}/{suffix}")};
    let marker_paths=[("venv",join("pyvenv.cfg")),("conda",join("conda-meta/history"))];
    let present=marker_paths.iter().filter(|(_,p)|index.get(p.as_str()).is_some_and(|o|o["kind"]=="file")).collect::<Vec<_>>();
    if present.len()!=1{continue}
    let (kind,marker)=present[0];let m=index[marker.as_str()];
    if env["identity"]==m["identity"]||!check(path,env)||!check(marker,m){continue}
    let Some(fid)=env["identity"]["file_id"].as_str()else{continue};
    if !seen.insert(fid){continue}
    // Direct bin/Scripts file observations only. Not entrypoints, not
    // executable verification or classification of separate nearby software.
    let script_roots=[join("Scripts"),join("bin")];let mut tools=Vec::new();let mut found=0usize;
    for base in script_roots{
       let prefix=format!("{base}/");
       for (&loc,row) in index.range(prefix.as_str()..){
          if !loc.starts_with(&prefix){break}
          if row["kind"]!="file"||loc[prefix.len()..].contains('/'){continue}
          found+=1;
          if tools.len()<64&&check(loc,row){tools.push(json!({"path":loc,"identity":row["identity"]}));}
       }
    }
    let item=json!({"path":path,"identity":env["identity"],"environment_kind":kind,"marker":marker,"marker_identity":m["identity"],"observed_nested_files":found,"verified_nested_files":tools,"withheld_nested_files":found.saturating_sub(tools.len())});
    bytes+=item.to_string().len();if bytes>512*1024{break}rows.push(item);
 }
 result["state"]=json!(if rows.len()==raw.len(){"complete"}else{"partial"});result["withheld"]=json!(raw.len().saturating_sub(rows.len()));result["items"]=json!(rows);result
}

/// Reclassification input fingerprint. No files are opened and only
/// bounded actual observations related to each visible candidate are hashed.
fn add_decision_evidence(snapshot:&Value,recognition:&mut Value,volume:&str){
 use std::collections::{BTreeMap,BTreeSet};
 let Some(obs)=snapshot["observations"].as_array()else{return};
 let index:BTreeMap<_,_>=obs.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();
 let mut related=BTreeMap::<&str,BTreeSet<&str>>::new();
 let mut related_overflow=BTreeSet::new();
 for r in recognition["relations"].as_array().into_iter().flatten(){
    let (Some(f),Some(t))=(r["from"].as_str(),r["to"].as_str())else{continue};
    // Borrow canonical path spellings from the scanned index rather than holding
    // thousands of heap copies of long paths or borrowing the mutable result.
    let (Some((&f,_)),Some((&t,_)))=(index.get_key_value(f),index.get_key_value(t))else{continue};
    for (a,b) in [(f,t),(t,f)]{
       let set=related.entry(a).or_default();
       if set.len()<32||set.contains(b){set.insert(b);}else{related_overflow.insert(a);}
    }
 }
 let mut docs=BTreeMap::<&str,Vec<&str>>::new();
 for (p,o) in &index{
    if o["kind"]=="file"&&(o["text"].is_string()||o["details"]["manifest"].is_string()){
       let base=p.rsplit_once('/').map_or(".",|(base,_)|base);
       let v=docs.entry(base).or_default();
       if v.len()<17{v.push(p);}
    }
 }
 let Some(candidates)=recognition["candidates"].as_array_mut()else{return};
 for c in candidates {
    let Some(p)=c["path"].as_str()else{continue};
    let Some(root)=index.get(p)else{continue};
    if c["identity"]!=root["identity"]||root["identity"]["volume_id"]!=volume||
       !root["identity"]["file_id"].is_string()||related_overflow.contains(p){continue;}
    let mut paths=BTreeSet::from([p]);
    if let Some(edges)=related.get(p){paths.extend(edges.iter().copied());}
    if let Some(doc)=docs.get(p){if doc.len()>16{continue}paths.extend(doc.iter().copied());}
    let mut entries=BTreeSet::new();
    for e in c["entries"].as_array().into_iter().flatten(){
       if let Some((path,role))=e["path"].as_str().zip(e["role"].as_str()){
          if index.contains_key(path){paths.insert(path);entries.insert((path,role));}
       }
    }
    if paths.len()>64{continue;}
    let mut h=Sha256::new();
    h.update(b"pandian.manual-decision-evidence.v52\0");
    let entries=json!(entries).to_string();h.update((entries.len() as u64).to_be_bytes());h.update(entries.as_bytes());
    for path in paths{
       let o=index[path];
       let signals=o["signals"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<BTreeSet<_>>();
       let references=o["references"].as_array().into_iter().flatten().filter_map(|r|r["relation"].as_str().zip(r["target"].as_str())).collect::<BTreeSet<_>>();
       let details=&o["details"];
       let raw=json!({"p":path,"kind":o["kind"],"identity":o["identity"],"signals":signals,"references":references,
          "text":o["text"].as_str().filter(|s|s.len()<=8192),"manifest":details["manifest"],"entry_mode":details["entry_mode"],
          "relative_interpreter":details["relative_interpreter"],"launcher_role":details["launcher_role"],"script_keys":details["script_keys"]}).to_string();
       h.update((raw.len() as u64).to_be_bytes());h.update(raw.as_bytes());
    }
    c["decision_evidence_digest"]=json!(format!("{:x}",h.finalize()));
 }
}
fn manual_file_observations(snapshot:&Value,volume:&str)->Value{
 use pandian_native_catalog_bridge::relation_evidence::relation_identity;
 let mut rows=Vec::new();
 for o in snapshot["observations"].as_array().into_iter().flatten(){
    if rows.len()>=20_000{break;}
    if o["kind"]!="file"{continue;}
    let Some(path)=o["path"].as_str().filter(|p| *p!="."&&pandian_native_catalog_bridge::relation_evidence::relation_path(p))else{continue};
    let name=path.rsplit('/').next().unwrap_or(path);
    let Some(ext)=name.rsplit_once('.').map(|(_,e)|e.to_ascii_lowercase())else{continue};
    if !matches!(ext.as_str(),"exe"|"cmd"|"bat"|"ps1"|"py"|"sh"|"js"){continue;}
    let Some((volume,file))=relation_identity(&o["identity"],volume)else{continue};
    let signals=o["signals"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<BTreeSet<_>>();
    let references=o["references"].as_array().into_iter().flatten()
       .filter_map(|r|r["relation"].as_str().zip(r["target"].as_str())).collect::<BTreeSet<_>>();
    let facts=&o["details"];
    let payload=json!({"path":path,"identity":{"volume_id":volume,"file_id":file},"size_bytes":o["size_bytes"],"signals":signals,
        "references":references,"text":o["text"].as_str().filter(|s|s.len()<=8192),"entry_mode":facts["entry_mode"],
        "relative_interpreter":facts["relative_interpreter"],"launcher_role":facts["launcher_role"]}).to_string();
    let mut h=Sha256::new();h.update(b"pandian.manual-file-evidence.v52\0");h.update((payload.len() as u64).to_be_bytes());h.update(payload.as_bytes());
    rows.push(json!({"path":path,"identity":{"volume_id":volume,"file_id":file},"decision_evidence_digest":format!("{:x}",h.finalize())}));
 }
 json!(rows)
}
fn prepare_exclusion_witness(snapshot:&Value,recognition:&mut Value)->R<()>{
 let nonce=id()?;
 let demand=recognition["exclusions"].as_array().into_iter().flatten().filter_map(|r|r["path"].as_str())
   .filter(|p|p.len()<=2048).take(2048).collect::<BTreeSet<_>>();
 let mut observed=snapshot["observations"].as_array().into_iter().flatten()
   .filter_map(|row|row["path"].as_str().filter(|p|demand.contains(p)&&matches!(row["kind"].as_str(),Some("directory"|"file"))))
   .take(2048).collect::<Vec<_>>();
 observed.sort_unstable();observed.dedup();
 let observations=json!(observed);
 // Preserve an existing manual decision on an embedded directory even when
 // the manifest-only discovery was withheld. Paths alone never inherit a pin.
 let packed=recognition["exclusions"].as_array().into_iter().flatten()
   .filter(|e|e["reason"]=="embedded_layout_not_independent_evidence"&&e["rule_id"]=="builtin.unpacked_app_manifest_context")
   .filter_map(|e|e["path"].as_str()).collect::<BTreeSet<_>>();
 if !packed.is_empty(){
  recognition["embedded_manifest_dir_observations_v116"]=json!(snapshot["observations"].as_array().into_iter().flatten()
    .filter(|o|o["kind"]=="directory"&&o["path"].as_str().is_some_and(|p|packed.contains(p))&&o["identity"].is_object())
    .map(|o|json!({"path":o["path"],"identity":o["identity"]})).collect::<Vec<_>>());
 }
 recognition["exclusion_nonce_v1"]=json!(nonce);
 recognition["exclusion_observed_paths_v1"]=observations;
 Ok(())
}
pub(crate) fn publish_observed(data:&Path,o:ObservedRoot,batch:Option<&str>,expected:i64,recognition:Value,sources:Value,policy:Value)->R<Value>{
 publish_observed_as(data,o,batch,expected,recognition,sources,policy,None)
}
fn recognition_gate(doc:&Value,filesystem_status:&str)->(bool,bool,Value){
 let candidates=doc["candidates"].as_array();
 let mut conditions=0usize;
 let mut extraction=0usize;
 for row in candidates.into_iter().flatten(){
    match row["reason"].as_str(){
       Some("condition_budget_exceeded")=>conditions+=1,
       Some("rule_extraction_incomplete")=>extraction+=1,
       _=>(),
    }
 }
 let bounded=conditions>0||extraction>0;
 let unavailable=doc["recognition_unavailable"]==true;
 let state=if unavailable{"unavailable"}else if bounded{"limited"}else if filesystem_status=="completed"&&candidates.is_some(){
    "no_rule_limits_reported"
 }else{"not_evaluated_on_complete_filesystem"};
 let mut counts=serde_json::Map::new();
 if conditions>0{counts.insert("condition_budget_exceeded".into(),json!(conditions));}
 if extraction>0{counts.insert("rule_extraction_incomplete".into(),json!(extraction));}
 if unavailable{counts.insert("recognition_projection_unavailable".into(),json!(1));}
 let receipt=json!({"state":state,"reason_counts":counts,
    "count_unit":"returned_candidate_diagnostics_except_projection_unavailable_session_event",
    "returned_candidate_rows":if filesystem_status=="completed"&&!unavailable{candidates.map(Vec::len)}else{None},
    "blocks_staging":bounded||unavailable});
 (bounded,unavailable,receipt)
}
pub(crate) fn publish_observed_as(data:&Path,o:ObservedRoot,batch:Option<&str>,expected:i64,mut recognition:Value,mut sources:Value,policy:Value,session_id:Option<&str>)->R<Value>{
 use pandian_m1_session_evidence::scan_profile::Span;
 let profile_witness=Span::start();
 let (bounded,recognition_failed,gate)=recognition_gate(&recognition,&o.status);
 let filesystem_coverage_complete=o.status=="completed"&&o.snapshot["run"]["incomplete"]==false;
 if sources.is_object(){
    sources["recognition_gate"]=gate.clone();
    sources["filesystem_coverage_complete"]=json!(filesystem_coverage_complete);
 }
 recognition["native_projection"]=json!("recognition_v1");
 recognition["source_coverage"]=sources.clone();
 recognition["filesystem_budget_v53"]=o.snapshot["run"]["filesystem_budget"].clone();
 recognition["provider_policy_v1"]=policy;
 let status=if recognition_failed{"failed"}else if bounded{"limited"}else{&o.status};
 if crate::rule_config::active(&o.rule_state){
   let observed:BTreeMap<&str,&Value>=o.snapshot["observations"].as_array().into_iter().flatten().filter_map(|v|Some((v["path"].as_str()?,v))).collect();
   if let Some(rows)=recognition["candidates"].as_array_mut(){
    for row in rows{
     if !matches!(row["reason"].as_str(),Some("rule_conflict"|"imported_rule_proposal"))||!row["evidence"].as_array().is_some_and(|v|v.iter().any(|e|e["source"]=="pack")){continue}
     for e in row["evidence"].as_array_mut().into_iter().flatten().filter(|e|e["source"]=="pack"){
      let pack=o.rule_state["packs"].as_array().and_then(|a|a.iter().find(|r|r["pack_id"]==e["pack_id"]&&r["version"]==e["pack_version"])).ok_or_else(||err("ERR_STALE_REVISION","规则证据没有匹配已确认包"))?;
      e["manifest_sha256"]=pack["manifest_sha256"].clone();
     }
     for e in row["entries"].as_array_mut().into_iter().flatten(){
      let rel=e["path"].as_str().ok_or_else(||err("ERR_VALIDATION","规则入口路径无效"))?;
      let witness=observed.get(rel).filter(|v|v["kind"]=="file").ok_or_else(||err("ERR_VALIDATION","规则入口不在实际观测范围"))?;
      let identity=&witness["identity"];
      if identity["volume_id"]!=o.volume||pandian_scanner::observe_regular_identity(&o.root.join(rel)).as_ref()!=Some(identity){return Err(err("ERR_STALE_REVISION","规则入口物理身份变化；保留旧基线"))}
      e["identity"]=identity.clone();e["created_by"]=json!("rule_pack");e["requires_review"]=json!(true);
     }
    }
   }
 }
 recognition["rule_snapshot_v85"]=o.rule_state.clone();
 if o.status=="completed"{
   let expected=o.snapshot["observations"].as_array().and_then(|r|r.iter().find(|v|v["path"]==".")).and_then(|v|v.get("identity"));
   if expected.is_none()||pandian_scanner::observe_item_identity(&o.root).as_ref()!=expected{return Err(err("ERR_STALE_REVISION","物理扫描根在保存前发生变化"))}
 }
 if let Some(task)=batch{if o.scope_plan.is_some(){crate::scan_jobs::scope_plan_for_root(data,task,&o.rid)?;}}
 let distribution_witnesses=if status=="completed"{verify_distribution_witnesses(&o.snapshot,&recognition,&o.volume,|p,limit|{
   pandian_scanner::observe_file_receipt(&o.root.join(p),limit)
 }).ok_or_else(||err("ERR_STALE_REVISION","发行声明、启动文件或源码身份无法复核；保留原结果"))?}else{BTreeSet::new()};
 let record_witnesses=if status=="completed"{verify_record_witnesses(&o.snapshot,&recognition,&o.volume,|p,limit|pandian_scanner::observe_file_receipt(&o.root.join(p),limit),|p|pandian_scanner::observe_directory_receipt(&if p=="."{o.root.clone()}else{o.root.join(p)})).ok_or_else(||err("ERR_STALE_REVISION","发行清单或成员内容无法复核；保留旧结果"))?}else{BTreeSet::new()};
 profile_witness.finish("publication_witness_checks",distribution_witnesses.len()+record_witnesses.len());
 let profile_projection=Span::start();
 // A partial root cannot establish a joint-distribution boundary. Keep
 // independently visible child projects, not a guessed common parent.
 if status!="completed"||!o.snapshot["coverage"].as_array().is_some_and(|v|v.iter().all(|r|r["status"]=="completed")){
   let parents:std::collections::BTreeSet<String>=recognition["relations"].as_array().into_iter().flatten().filter(|r|r["kind"]=="parent_child").filter_map(|r|r["to"].as_str().map(str::to_owned)).collect();
   if let Some(edges)=recognition["relations"].as_array_mut(){edges.retain(|r|r["kind"]!="parent_child");}
   if let Some(candidates)=recognition["candidates"].as_array_mut(){
    for c in candidates{
     if c["owner"].as_str().is_some_and(|p|parents.contains(p)){c["owner"]=Value::Null;}
     if c["path"].as_str().is_some_and(|p|parents.contains(p)){c["kind"]=json!("unknown");c["tier"]=json!("pending_review");c["reason"]=json!("suite_scope_incomplete");}
    }
   }
 }
 crate::source_declaration::project(&o.root,&o.snapshot,&mut recognition,&o.volume,status=="completed");
 recognition["suite_declaration_policy_v93"]=json!("strict_v93_r3");
 let (relation_receipt,witnesses)=relation_projection(&o.snapshot,&recognition,&o.volume,status,|p|{
   let path=if p=="."{o.root.clone()}else{o.root.join(p)};
   pandian_scanner::observe_item_identity(&path)
 });
 if status=="completed"{project_record_members(&o.snapshot,&mut recognition,&relation_receipt,&record_witnesses);}
 if status=="completed"{project_verified_components(&o.snapshot,&mut recognition,&relation_receipt,&o.volume,&distribution_witnesses);}
 if status=="completed"{
   let mut env=environment_projection(&o.snapshot,&recognition,&o.volume,|p|pandian_scanner::observe_item_identity(&if p=="."{o.root.clone()}else{o.root.join(p)}));
   env["root_identity"]=o.snapshot["observations"].as_array().and_then(|v|v.iter().find(|r|r["path"]==".")).map(|r|r["identity"].clone()).unwrap_or(Value::Null);
   env["scan_depth"]=json!(o.depth);
   recognition["environment_evidence_v65"]=env;
 }
 if status=="completed"{recognition["archive_evidence_v71"]=crate::archive_ledger::projection(&o.root,&o.snapshot,&recognition,&relation_receipt,&o.volume,o.depth);}
 if status=="completed"{recognition["resource_evidence_v68"]=crate::resource_ledger::projection(&o.root,&o.snapshot,&recognition,&relation_receipt,&o.volume,o.depth);}
 if status=="completed"{recognition["product_evidence_v70"]=crate::product_ledger::projection(&o.snapshot,&recognition,&o.volume,o.depth);}
 if status=="completed"{recognition["jpackage_runtime_evidence_v92"]=pandian_scanner::jpackage_runtime::project(&o.root,&o.snapshot,&o.volume,o.depth);}
 if status=="completed"{recognition["playwright_cache_evidence_v91"]=pandian_scanner::playwright_cache::project(&o.root,&o.snapshot,&o.volume,o.depth);}
 if status=="completed"{recognition["git_evidence_v69"]=crate::git_ledger::projection(&o.snapshot,&o.volume,o.depth);}
 recognition["relation_evidence_v1"]=relation_receipt;
 recognition["relation_observations_v1"]=witnesses;
 if status=="completed"{
   add_decision_evidence(&o.snapshot,&mut recognition,&o.volume);
   recognition["manual_observations_v52"]=manual_file_observations(&o.snapshot,&o.volume);
   if let Some(cov)=o.snapshot["coverage"].as_array(){
    let safe=pandian_native_catalog_bridge::relation_evidence::Coverage::new(cov);
    let paths=recognition["manual_observations_v52"].as_array().into_iter().flatten().filter_map(|v|v["path"].as_str().filter(|p|safe.contains(p))).collect::<BTreeSet<_>>();
    let (pe,diag)=pandian_scanner::scoped_pe::collect_with_diagnostics(&o.root,&o.snapshot,&o.volume,&paths);
    recognition["scoped_pe_v117"]=pe;
    recognition["pe_diagnostics_v123"]=diag;
   }
 }
 // Late weak root question is intentionally not a rule/owner promotion and
 // cannot alter existing candidate/relationship projections. Only completed
 // bounded scope, no competing recognized objects, and no formal entry.
 if status=="completed" && !crate::rule_config::active(&o.rule_state) {
   let (receipt,candidate)=crate::root_review::project(&o.root,&o.snapshot,&recognition,&o.volume,|p|pandian_scanner::observe_item_identity(p));
   recognition["root_review_diagnostics_v123"]=crate::root_review::diagnostics(&o.snapshot,&recognition,&receipt,&o.volume);
   recognition["root_review_v122"]=receipt;
   if let Some(c)=candidate {recognition["candidates"].as_array_mut().expect("typed candidate array").push(c);}
 }else{recognition["root_review_v122"]=json!({"state":"unknown","reason":if status!="completed"{"incomplete_scope"}else{"active_rules_not_overridden"},"ownership_verified":false,"selected_primary":null});}
 prepare_exclusion_witness(&o.snapshot,&mut recognition)?;
 let witness_nonce=id()?;
 recognition["observation_witness_input_v53"]=pandian_native_catalog_bridge::observation_witness::build(&o.snapshot,&witness_nonce);
 let session=match session_id{Some(s)=>s.to_owned(),None=>id()?};let mut conn=connection(data,true)?;
 // V124 adds only a separate weak question if existing strict promotion
 // declined and no recognized or catalog boundary already explains the root.
 if status=="completed"&&!crate::rule_config::active(&o.rule_state){
  if let Some(question)=crate::root_review_v124::project(&o.root,&o.snapshot,&recognition,&o.volume,&conn,&o.rid){
   recognition["root_review_v124"]=question["root_review_v124"].clone();
   recognition["candidates"].as_array_mut().expect("typed candidate array").push(question);
  }
 }
 let snapshot=crate::rule_config::snapshot(&conn)?;
 if snapshot.receipt!=o.rule_state{return Err(err("ERR_STALE_REVISION","正式规则集合在扫描期间变化；保留原基线"))}
 if crate::rule_config::personal_active(&o.rule_state){
  recognition["personal_relation_evidence_v102"]=crate::component_ledger::advice_project(&conn,&o.path,&o.rid,&session,expected,&o.snapshot,&recognition,&o.rule_state,status);
 }
 let rules_hash=o.rule_state["hash"].as_str().ok_or_else(||err("ERR_VALIDATION","规则快照无效"))?.to_owned();
 let scope=Scope{root_id:&o.rid,canonical_root:&o.path,volume_id:&o.volume,depth:o.depth,resource_tier:"low",rule_hash:&rules_hash};
 let mut coverage=o.snapshot["coverage"].as_array().ok_or_else(||err("ERR_VALIDATION","覆盖信息缺少"))?.clone();
 if recognition_failed{coverage.push(json!({"path":".","status":"failed","reason":"recognition_projection_unavailable"}));}
 let cov=&coverage;
 profile_projection.finish("publication_projection",recognition["candidates"].as_array().map_or(0,Vec::len));
 let profile_commit=Span::start();
 let receipt=match batch{Some(job)=>publish_cancellable(&mut conn,scope,&session,status,cov,&recognition,expected,job),None=>publish(&mut conn,scope,&session,status,cov,&recognition,expected)}.map_err(|e|{#[cfg(test)] if std::env::var_os("PANDIAN_V89_FORMAL").is_some(){eprintln!("synthetic publication error: {e}");}if e=="ERR_STALE_REVISION"{err("ERR_STALE_REVISION","扫描期间台账已改变；结果未发布")}else{err("ERR_DB_INCOMPATIBLE","无法原子发布发现候选；台账未改变")}})?;
 profile_commit.finish("atomic_staging_bridge",recognition["candidates"].as_array().map_or(0,Vec::len));
 #[cfg(windows)] drop(o.lease);
 let actual=receipt["status"].as_str().unwrap_or(status);
 let fs_rows=o.snapshot["observations"].as_array();
 let counts=if o.status=="completed"{fs_rows.map(|r|json!({"observed_files":r.iter().filter(|v|v["kind"]=="file").count(),"observed_directories":r.iter().filter(|v|v["kind"]=="directory").count()})).unwrap_or(Value::Null)}else{Value::Null};
 Ok(json!({"session_id":session,"root_id":o.rid,"status":actual,"coverage_complete":actual=="completed"&&o.snapshot["run"]["incomplete"]==false&&!bounded,"staging":receipt,"filesystem_coverage_complete":filesystem_coverage_complete,"recognition_gate":gate,"provider":"filesystem_and_selected_native_evidence","source_coverage":sources,"observed_counts":counts,"entries_enumerated":o.snapshot["run"]["entries_enumerated"],"filesystem_budget":o.snapshot["run"]["filesystem_budget"],"assets_created":0}))
}
pub fn scan(data:&Path,p:&Value)->R<Value>{
 let _metadata=crate::metadata_guard::acquire(data)?;
 crate::metadata_guard::reject_space(&connection(data,false)?)?;
 let o=observe_root(data,p,None,crate::scan_jobs::FsBudget::defaults())?;let rev=o.revision;
 let opts=Includes::default();
 let c=connection(data,false)?;let cfg=crate::rule_config::snapshot(&c)?;
 if cfg.receipt!=o.rule_state{return Err(err("ERR_STALE_REVISION","规则快照变化"))}
 let v=if crate::rule_config::active(&cfg.receipt){let mut set=collect_session_with_rules(&[o.evidence_input()],opts,MenuLimits::default(),||false,Some(&cfg.rules)).map_err(|e|err("ERR_VALIDATION",e.code()))?;set.roots.pop().ok_or_else(||err("ERR_VALIDATION","规则识别无结果"))?}
 else{collect_one(o.evidence_input(),opts).map_err(|e|err("ERR_VALIDATION",e.code()))?};
 let policy=v.recognition.get("provider_policy_v1").cloned().unwrap_or_else(||conservative_policy(&v.sources,opts,false));
 publish_observed(data,o,None,rev,v.recognition,v.sources,policy)
}
/// One native evidence collection after all bounded observations. No arbitrary raw paths or execution.
/// If shared session evidence fails, fall back to filesystem-only per root and mark requested sources unavailable.
pub(crate) fn fuse_batch(data:&Path,batch:&str,obs:&[ObservedRoot],options:Includes,canceled:bool)->Vec<(String,Value,Value,Value)>{
 if canceled{return obs.iter().map(|o|{let sources=json!({"status":"not_run_canceled"});(o.rid.clone(),json!({"candidates":[]}),sources.clone(),conservative_policy(&sources,options,true))}).collect()}
 let scopes=obs.iter().map(ObservedRoot::evidence_input).collect::<Vec<_>>();
 let menu_limits=MenuLimits::default();
 let menu_budget=json!({"page_items":menu_limits.page_items,"max_items":menu_limits.max_items,
   "max_dirs":menu_limits.max_dirs,"max_depth":menu_limits.max_depth,"max_pages":menu_limits.max_pages,
   "max_ms":menu_limits.max_ms,"budget_scope":"start_menu_shared_session_only"});
 let cfg=connection(data,false).and_then(|c|crate::rule_config::snapshot(&c));
 let Ok(cfg)=cfg else{return vec![]};
 if obs.iter().any(|o|o.rule_state!=cfg.receipt){return vec![]}
 let active=crate::rule_config::active(&cfg.receipt).then_some(&cfg.rules);
 if let Ok(v)=collect_session_with_rules(&scopes,options,menu_limits,||crate::scan_jobs::cancel_requested(data,batch).unwrap_or(true),active){
   let session_sources=v.session_sources;
   return v.roots.into_iter().map(|r|{
      let policy=r.recognition.get("provider_policy_v1").cloned().unwrap_or_else(||conservative_policy(&r.sources,options,false));
      let mut sources=r.sources;
      sources["shared_session_coverage"]=session_sources.clone();
      if options.windows_start_menu{sources["shared_session_menu_budget"]=menu_budget.clone();}
      (r.root_id,r.recognition,sources,policy)
   }).collect()
 }
 obs.iter().map(|o|{
    let val=if active.is_some(){collect_session_with_rules(&[o.evidence_input()],Includes::default(),MenuLimits::default(),||false,active).ok().and_then(|mut v|v.roots.pop())}else{collect_one(o.evidence_input(),Includes::default()).ok()};
    let(rec,source)=if let Some(v)=val{(v.recognition,v.sources)}else{(json!({"candidates":[],"recognition_unavailable":true}),json!({"filesystem":"unavailable"}))};
    let sources=json!({"filesystem_fallback":source,"shared_session":"unavailable"});
    let policy=conservative_policy(&sources,options,true);
    (o.rid.clone(),rec,sources,policy)
 }).collect()
}
pub(crate) fn join_observations_local(c:&Connection,p:&Value)->R<Value>{
 pandian_discovery_panel_read::join_observations_local(c,p)
    .map_err(|e|err(e.code,"匿名观察核对不可用；请确认范围与本轮回执"))
}
pub fn query(c:&Connection,method:&str,p:&Value)->R<Value>{
 let result=pandian_discovery_panel_read::query(c,json!({"method":method,"params":p})).map_err(|e|err(e.code,"发现查询不可用；请刷新或复核范围"))?;
 if result["schema"]!="pandian-discovery-read/1"{return Err(err("ERR_DB_INCOMPATIBLE","发现查询版本不兼容"))}
 Ok(result["data"].clone())
}



#[cfg(test)]
mod relation_projection_tests{
 use super::*;
 fn item(path:&str,id:&str,volume:&str,kind:&str)->Value{
    json!({"path":path,"kind":kind,"identity":{"volume_id":volume,"file_id":id}})
 }
 fn cv(path:&str,status:&str)->Value{json!({"path":path,"status":status})}
 #[test]
 fn components_and_resources_need_not_be_discovery_candidates(){
    let s=json!({"observations":[item("App","a","v","directory"),item("App/embedded.exe","b","v","file"),item("model.gguf","c","v","file")],
        "coverage":[cv(".","completed"),cv("App","completed")]});
    let recognition=json!({"candidates":[{"path":"App"}],"relations":[{"from":"App/embedded.exe","to":"App","kind":"bundled_component"},
       {"from":"App","to":"model.gguf","kind":"uses_resource"}]});
    let (r,w)=relation_projection(&s,&recognition,"v","completed",|p|s["observations"].as_array().unwrap().iter().find(|v|v["path"]==p).map(|v|v["identity"].clone()));
    assert_eq!(r["state"],"complete");assert_eq!(r["edges"].as_array().unwrap().len(),2);
    assert_eq!(w.as_array().unwrap().len(),3);
    let blank=json!({"relations":[]});let (empty,_)=relation_projection(&s,&blank,"v","completed",|_|panic!("no inferred sibling or file read"));
    assert_eq!(empty["state"],"complete");assert_eq!(empty["total_recognized"],0);
 }
 #[test]
 fn invalid_paths_cross_volume_same_identity_blocked_and_replaced_are_withheld(){
    let s=json!({"observations":[item("Good","a","v","directory"),item("Good/changing.exe","b","v","file"),
       item("Good/alias","a","v","file"),item("other","c","other-volume","file"),item("Blocked/tool","d","v","file")],
       "coverage":[cv(".","completed"),cv("Good","completed"),cv("Blocked","failed")]});
    let edges=json!({"relations":[{"from":"Good/changing.exe","to":"Good","kind":"bundled_component"},
        {"from":"Good/alias","to":"Good","kind":"bundled_component"},{"from":"Good","to":"other","kind":"uses_resource"},
        {"from":"Blocked/tool","to":"Good","kind":"uses_resource"},{"from":"../outside","to":"Good","kind":"uses_resource"},
        {"from":"C:/elsewhere","to":"Good","kind":"uses_resource"}]});
    let lookup=|p:&str|match p{"Good/changing.exe"=>Some(json!({"volume_id":"v","file_id":"replacement"})),
        "Good"=>Some(json!({"volume_id":"v","file_id":"a"})), _=>panic!("invalid endpoint reopened")};
    let (r,w)=relation_projection(&s,&edges,"v","completed",lookup);
    assert_eq!(r["state"],"partial");assert_eq!(r["withheld"],6);assert_eq!(r["edges"],json!([]));assert_eq!(w,json!([]));
    let (c,_)=relation_projection(&s,&edges,"v","canceled",|_|panic!("canceled scan reopened object"));
    assert_eq!(c["state"],"unavailable");assert_eq!(c["withheld"],6);
 }
 #[test]
 fn budget_excess_is_in_withheld_denominator(){
    use pandian_native_catalog_bridge::relation_evidence::MAX_EDGES;
    let edge_rows=(0..MAX_EDGES+7).map(|n|json!({"from":"a","to":format!("r-{n}"),"kind":"uses_resource"})).collect::<Vec<_>>();
    let s=json!({"observations":[],"coverage":[cv(".","completed")]});
    let (r,_)=relation_projection(&s,&json!({"relations":edge_rows}),"v","completed",|_|panic!("unobserved path reopened"));
    assert_eq!(r["total_recognized"],MAX_EDGES+7);assert_eq!(r["withheld"],MAX_EDGES+7);
 }
}

#[cfg(test)]
mod decision_digest_tests {
 use super::*;
 #[test]
 fn same_ordinal_entry_candidate_changes_when_runtime_reference_changes(){
    let id=|f:&str|json!({"volume_id":"vol","file_id":f});
    let mut s=json!({"observations":[{"path":"Game","kind":"directory","identity":id("a")},
      {"path":"Game/Run.cmd","kind":"file","identity":id("b"),"details":{"entry_mode":"system_python","relative_interpreter":null}}]});
    let initial=json!({"candidates":[{"path":"Game","identity":id("a"),"entries":[{"path":"Game/Run.cmd","role":"primary"}]}],"relations":[]});
    let mut a=initial.clone();add_decision_evidence(&s,&mut a,"vol");
    let facts=manual_file_observations(&s,"vol");
    s["observations"][1]["details"]=json!({"entry_mode":"local_interpreter_observed","relative_interpreter":"runtime/python.exe"});
    let mut b=initial;add_decision_evidence(&s,&mut b,"vol");
    assert_ne!(a["candidates"][0]["decision_evidence_digest"],b["candidates"][0]["decision_evidence_digest"]);
    assert_ne!(facts[0]["decision_evidence_digest"],manual_file_observations(&s,"vol")[0]["decision_evidence_digest"]);
    assert!(!b.to_string().contains("runtime/python.exe"));
 }
}

#[cfg(test)]
mod recognition_gate_tests{
 use super::*;
 #[test]fn counts_only_fixed_rule_outcomes_and_masks_candidate_contents(){
   let doc=json!({"candidates":[{"path":"synthetic/private-placeholder","reason":"condition_budget_exceeded"},
     {"reason":"rule_extraction_incomplete"},{"reason":"rule_extraction_incomplete"},{"reason":"irrelevant random detail"}]});
   let (bounded,unavailable,r)=recognition_gate(&doc,"completed");
   assert!(bounded&&!unavailable);
   assert_eq!(r["state"],"limited");
   assert_eq!(r["reason_counts"],json!({"condition_budget_exceeded":1,"rule_extraction_incomplete":2}));
   assert_eq!(r["returned_candidate_rows"],4);
   assert!(!r.to_string().contains("private-placeholder"));
 }
 #[test]fn filesystem_limit_does_not_become_a_rule_limit(){
   let (bounded,unavailable,r)=recognition_gate(&json!({"candidates":[]}),"limited");
   assert!(!bounded&&!unavailable);
   assert_eq!(r["state"],"not_evaluated_on_complete_filesystem");
   assert!(r["returned_candidate_rows"].is_null());
   let (_,unavailable,r)=recognition_gate(&json!({"recognition_unavailable":true,"candidates":[]}),"completed");
   assert!(unavailable);
   assert_eq!(r["reason_counts"]["recognition_projection_unavailable"],1);
 }
}

#[cfg(all(test,target_os="linux"))]
mod distribution_byte_guard_tests{
 use super::*;
 use std::fs;
 #[test]
 fn same_identity_same_length_restored_mtime_does_not_preserve_distribution_proof(){
  let t=tempfile::tempdir().unwrap();let root=t.path().join("scope");let stage=t.path().join("stage");fs::create_dir(&stage).unwrap();
  let owner=root.join("bundle");let child=owner.join("source");fs::create_dir_all(&child).unwrap();fs::create_dir(owner.join("runtime")).unwrap();
  for (p,s) in [("README.md","Third-party repack by Test. Run start.cmd.\n"),("start.cmd","@echo off\nruntime\\python.exe source\\server.py\nexit /b 0\n"),("runtime/python.exe","inert"),("source/server.py","# inert script"),("source/pyproject.toml","[project]\nname='test'")]{fs::write(owner.join(p),s).unwrap();}
  let scan=pandian_scanner::scan(&pandian_scanner::Config{root:root.clone(),stage,depth:12,exclude:BTreeSet::new(),cancel_file:None},|_|false).unwrap();
  let recognition=json!({"candidates":[{"path":"bundle","kind":"package","delivery_form":"repack","declared_evidence":[{"fact":"third_party_distribution","path":"bundle/README.md"}]}],"relations":[{"from":"bundle/source","to":"bundle","kind":"bundled_component"}]});
  let volume=scan["observations"].as_array().unwrap().iter().find(|v|v["path"]==".").unwrap()["identity"]["volume_id"].as_str().unwrap();
  let check=||verify_distribution_witnesses(&scan,&recognition,volume,|p,limit|pandian_scanner::observe_file_receipt(&root.join(p),limit));
  assert_eq!(check().unwrap().len(),1,"{scan}");
  for file in ["README.md","start.cmd","runtime/python.exe","source/server.py","source/pyproject.toml"]{
   let path=owner.join(file);let bytes=fs::read(&path).unwrap();let m=fs::metadata(&path).unwrap().modified().unwrap();let identity=pandian_scanner::observe_item_identity(&path).unwrap();
   let mut altered=bytes.clone();altered[0]=if altered[0]==b'X'{b'Y'}else{b'X'};
   fs::write(&path,&altered).unwrap();fs::File::options().write(true).open(&path).unwrap().set_times(fs::FileTimes::new().set_modified(m)).unwrap();
   assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(),m);
   assert_eq!(fs::metadata(&path).unwrap().len(),bytes.len() as u64);
   assert_eq!(pandian_scanner::observe_item_identity(&path).unwrap(),identity);
   assert!(check().is_none(),"changed bytes were accepted for {file}");
   fs::write(&path,&bytes).unwrap();fs::File::options().write(true).open(&path).unwrap().set_times(fs::FileTimes::new().set_modified(m)).unwrap();
   assert_eq!(check().unwrap().len(),1);
  }
  let path=owner.join("start.cmd");let old=owner.join("old.cmd");fs::rename(&path,&old).unwrap();std::os::unix::fs::symlink(&old,&path).unwrap();assert!(check().is_none());
 }
}

#[cfg(all(test,target_os="linux"))]
mod installed_record_byte_tests{
 use super::*;
 use std::fs;
 use sha2::{Digest,Sha256};
 fn b64(bytes:&[u8])->String{
  let a=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";let (mut n,mut bits)=(0usize,0u32);let mut out=String::new();
  for &b in bytes{bits=(bits<<8)|b as u32;n+=8;while n>=6{n-=6;out.push(a[((bits>>n)&63) as usize] as char)}}
  if n>0{out.push(a[((bits<<(6-n))&63) as usize] as char)}out
 }
 #[test]fn native_record_guard_rechecks_all_competing_manifests_and_member_bytes(){
  let t=tempfile::tempdir().unwrap();let root=t.path().join("scope");let stage=t.path().join("stage");fs::create_dir(&stage).unwrap();fs::create_dir_all(root.join("tools")).unwrap();
  let data=b"same bytes";for i in ["tool1.exe","tool2.exe"]{fs::write(root.join("tools").join(i),data).unwrap();}
  for (d,member) in [("demo","tool1.exe"),("other","tool2.exe")]{
    let owner=format!("{d}-1.0.dist-info");let p=root.join(&owner);fs::create_dir(&p).unwrap();
    let metadata=format!("Metadata-Version: 2.1\nName: {d}\nVersion: 1.0\n");fs::write(p.join("METADATA"),&metadata).unwrap();
    fs::write(p.join("RECORD"),format!("tools/{member},sha256={},{}\n{owner}/METADATA,sha256={},{}\n{owner}/RECORD,,\n",b64(&Sha256::digest(data)),data.len(),b64(&Sha256::digest(metadata.as_bytes())),metadata.len())).unwrap();
  }
  let scan=pandian_scanner::scan(&pandian_scanner::Config{root:root.clone(),stage,depth:12,exclude:BTreeSet::new(),cancel_file:None},|_|false).unwrap();
  let input: pandian_recognize_m1_dev::Input=serde_json::from_value(json!({"schema_version":"1.0","observations":scan["observations"]})).unwrap();
  let rules=pandian_recognize_m1_dev::Rules::compile(None).unwrap();let result=serde_json::to_value(pandian_recognize_m1_dev::recognize(&input,&rules).unwrap()).unwrap();
  let volume=scan["observations"].as_array().unwrap().iter().find(|v|v["path"]==".").unwrap()["identity"]["volume_id"].as_str().unwrap();
  let check=||verify_record_witnesses(&scan,&result,volume,|p,n|pandian_scanner::observe_file_receipt(&root.join(p),n),|p|pandian_scanner::observe_directory_receipt(&if p=="."{root.clone()}else{root.join(p)}));
  assert_eq!(check().unwrap().len(),2);
  for path in ["tools/tool1.exe","other-1.0.dist-info/RECORD","other-1.0.dist-info/METADATA"]{
    let p=root.join(path);let bytes=fs::read(&p).unwrap();let mut changed=bytes.clone();changed[0]=if changed[0]==b'X'{b'Y'}else{b'X'};
    let stamp=fs::metadata(&p).unwrap();let m=stamp.modified().unwrap();let id=pandian_scanner::observe_item_identity(&p).unwrap();
    fs::write(&p,&changed).unwrap();fs::File::options().write(true).open(&p).unwrap().set_times(fs::FileTimes::new().set_modified(m)).unwrap();
    assert_eq!(fs::metadata(&p).unwrap().modified().unwrap(),m);assert_eq!(fs::metadata(&p).unwrap().len(),stamp.len());assert_eq!(pandian_scanner::observe_item_identity(&p).unwrap(),id);
    assert!(check().is_none(),"changed bytes accepted at {path}");
    fs::write(&p,&bytes).unwrap();assert_eq!(check().unwrap().len(),2);
  }
  fs::create_dir(root.join("new-1.0.dist-info")).unwrap();assert!(check().is_none());
 }
}

#[cfg(test)]
mod exact_cancel_contract {
 use super::*;
 use std::cell::{Cell,RefCell};
 thread_local!{
  static ARM:Cell<Option<usize>>=const{Cell::new(None)};
  static RECEIPT:RefCell<Option<(usize,Value)>>=const{RefCell::new(None)};
 }
 // No environment trigger in production, no public test endpoint. This hook
 // receives the real filesystem walk counter, only in the Rust test binary.
 pub(super) fn at_actual_observation(data:&Path,task:&str,n:usize){
  if ARM.with(|v|v.get()==Some(n)){
   ARM.with(|v|v.set(None));
   let a=crate::invoke(data,"discovery.cancel",json!({"task_id":task})).expect("actual public cancel");
   RECEIPT.with(|r|*r.borrow_mut()=Some((n,a)));
  }
 }
 fn base() -> (std::path::PathBuf,Option<tempfile::TempDir>){
  if let Some(raw)=std::env::var_os("PANDIAN_R15_EXACT_TEST_BASE"){
    let p=PathBuf::from(raw);
    assert!(p.is_absolute()&&!p.exists()&&p.file_name().and_then(|v|v.to_str()).is_some_and(|s|s.starts_with("Pandian-R15-")));
    for a in p.ancestors().skip(1){
      let m=std::fs::symlink_metadata(a).expect("new test base ancestors");
      assert!(m.is_dir()&&!m.file_type().is_symlink());
      #[cfg(windows)] { use std::os::windows::fs::MetadataExt; assert_eq!(m.file_attributes()&0x400,0); }
    }
    std::fs::create_dir(&p).unwrap();(p,None)
  }else{
    let t=tempfile::Builder::new().prefix("Pandian-R15-").tempdir().unwrap();(t.path().to_owned(),Some(t))
  }
 }
 fn ordinary_project(path:&Path){
  std::fs::create_dir_all(path).unwrap();
  std::fs::write(path.join("requirements.txt"),"# fixture dependency manifest\n").unwrap();
  std::fs::write(path.join("pyproject.toml"),"[project]\nname = \"fixture-service\"\nversion = \"1.0.0\"\n").unwrap();
  std::fs::write(path.join("server.py"),"# inert fixture service; do not execute\n").unwrap();
  std::fs::write(path.join("README.md"),"# Service\nRun `python server.py` to start this local service.\n").unwrap();
 }
 fn prepare(data:&Path,rid:&str)->String{
  let p=crate::invoke(data,"discovery.prepare",json!({"root_ids":[rid],"confirm":true})).unwrap();
  p["task_id"].as_str().unwrap().to_owned()
 }
 fn baseline(data:&Path,rid:&str)->Option<String>{
  let c=connection(data,false).unwrap();
  c.query_row("SELECT last_baseline_scan_id FROM scan_roots WHERE id=?",[rid],|r|r.get(0)).unwrap()
 }
 fn ledger(data:&Path)->Vec<(String,String,String,String,String,String)>{
  let c=connection(data,false).unwrap();let mut s=c.prepare("SELECT a.id,a.kind,coalesce(a.quick_note,''),d.id,d.canonical_path,e.id FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id ORDER BY a.id,e.id").unwrap();
  s.query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap()
 }
 #[test]fn exact_500_actual_cancel_preserves_previous_baseline(){
  let (base,_guard)=base();
  for (layout,ordinary) in [("en","Ordinary"),("zh","学习 空间/项目 分类/文件 归档/普通 项目")]{
   let d=base.join(layout);let root=d.join("tree");let data=d.join("catalog");let wide=root.join("wide-actual-directory");
   std::fs::create_dir_all(&wide).unwrap();std::fs::create_dir(&data).unwrap();
   ordinary_project(&root.join(ordinary));
   for x in 0..1400{std::fs::write(wide.join(format!("fixture-{x:04}.txt")),b"inert directory entry").unwrap()}
   initialize(&data).unwrap();
   let rid=crate::invoke(&data,"roots.add",json!({"path":root,"depth":32})).unwrap()["root_id"].as_str().unwrap().to_owned();
   let t=prepare(&data,&rid);let a=crate::invoke(&data,"discovery.run",json!({"task_id":t})).unwrap();
   assert_eq!(a["status"],"completed","{a}");
   assert!(a["batch_entries_enumerated"].as_u64().is_some_and(|v|v>=1404),"{a}");
   let old=baseline(&data,&rid).expect("actual first complete baseline");
   let rev=crate::invoke(&data,"system.health",json!({})).unwrap()["global_revision"].clone();
   let mut request=json!({"selection":{"session_id":old,"root_id":rid,"filter":{"kind":"project","include_local_labels":true},"expected_revision":rev},"action":"accept"});
   let pre=crate::invoke(&data,"review.preview",request.clone()).unwrap();
   assert_eq!(pre["eligible_before_disk_check"],1,"{pre}");
   request["digest"]=pre["digest"].clone();request["confirm"]=json!(true);
   let accepted=crate::invoke(&data,"review.apply",request).unwrap();
   assert_eq!(accepted["succeeded"].as_array().unwrap().len(),1);
   let saved=ledger(&data);assert_eq!(saved.len(),1);
   let c=connection(&data,false).unwrap();
   let old_count:i64=c.query_row("SELECT count(*) FROM discovery_candidates WHERE scan_id=?",[&old],|r|r.get(0)).unwrap();assert!(old_count>0);drop(c);
   // Start an actual second scan from that formal baseline; no manual DB
   // writes, no synthetic stop counter, no timed sleeps or fabricated
   // observations. The monitor receives n=500 from the actual ReadDir loop.
   let t=prepare(&data,&rid);
   ARM.with(|v|v.set(Some(500)));RECEIPT.with(|r|*r.borrow_mut()=None);
   let a=crate::invoke(&data,"discovery.run",json!({"task_id":t})).unwrap();
   let (at,cancel)=RECEIPT.with(|r|r.borrow_mut().take()).expect("actual counter reached exact 500");
   assert_eq!(at,500);assert!(cancel["cancel_requested"]==true&&cancel["accepted_transition"]=="canceling","{cancel}");
   let checkpoint=cancel["request_checkpoint"]["last_committed_checkpoint"].as_u64().unwrap();assert!(checkpoint<=500);assert_eq!(cancel["request_checkpoint"]["semantics"],"lower_bound_not_exact_count_when_clicked");
   assert_eq!(a["status"],"canceled","{a}");
   let final_n=a["batch_entries_enumerated"].as_u64().unwrap();assert!((500..=564).contains(&final_n),"actual {final_n}");
   assert_eq!(a["entries_enumerated"],final_n,"final public progress uses receipt");
   assert!(a["coverage_complete"]==false&&a["result_state"]=="canceled");
   let sid=a["results"].as_array().unwrap().iter().find(|r|r["root_id"]==rid).unwrap()["session_id"].as_str().unwrap();
   let c=connection(&data,false).unwrap();
   let session:(String,String)=c.query_row("SELECT status,summary_json FROM scan_sessions WHERE id=?",[sid],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
   assert_eq!(session.0,"canceled");
   let detail:Value=serde_json::from_str(&session.1).unwrap();assert!(detail["baseline_advanced"]==false);
   assert_eq!(c.query_row("SELECT count(*) FROM discovery_candidates WHERE scan_id=?",[sid],|r|r.get::<_,i64>(0)).unwrap(),0);
   assert_eq!(c.query_row("SELECT count(*) FROM discovery_candidates WHERE scan_id=?",[&old],|r|r.get::<_,i64>(0)).unwrap(),old_count);
   assert!(c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=? AND status='canceled' AND reason_code='explicit_cancel')",[sid],|r|r.get::<_,bool>(0)).unwrap());
   drop(c);assert_eq!(baseline(&data,&rid),Some(old));assert_eq!(ledger(&data),saved);
   println!("R15_EXACT_CANCEL={}",json!({"layout":layout,"actual_windows":cfg!(windows),"actual_request_enumeration":at,"last_public_checkpoint_at_request":checkpoint,"final_actual_enumerations":final_n,"extra_after_request":final_n-at as u64,"actual_public_cancel":true,"task_and_session_canceled":true,"baseline_unchanged":true,"preserved_registered_asset_deployment_entry":true,"no_partial_candidate_publication":true,"public_final_progress_actual":true}));
  }
 }
}

#[cfg(all(test,windows))]
mod registered_scope_schema_tests {
    use super::*;
    use std::fs;
    #[test]
    fn registered_root_current_schema_scan_query_repeat_and_reopen() {
        let t=tempfile::tempdir().unwrap();
        let root=t.path().join("root");
        let project=root.join("SampleNode");
        let data=t.path().join("catalog");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(project.join("package.json"),br#"{"name":"scope-fixture","version":"1.0.0","scripts":{"start":"node src/index.js"}}"#).unwrap();
        fs::write(project.join("README.md"),b"Scope fixture").unwrap();
        fs::write(project.join("src/index.js"),b"console.log('inert fixture');").unwrap();
        crate::initialize(&data).unwrap();
        let added=crate::invoke(&data,"roots.add",json!({"path":root,"depth":3})).unwrap();
        let rid=added["root_id"].as_str().unwrap();
        assert_eq!(crate::connection(&data,false).unwrap().pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),18);
        let scan=||crate::invoke(&data,"discovery.scan",json!({"root_id":rid,"confirm":true})).unwrap();
        let query=|session:&Value|crate::invoke(&data,"discovery.list",json!({"session_id":session,"root_id":rid})).unwrap();
        let first=scan();
        assert_eq!(first["status"],"completed","{first}");
        assert_eq!(first["assets_created"],0);
        let first_session=&first["session_id"];
        let one=query(first_session);
        assert!(one["total_matches"].as_u64().is_some_and(|n|n>0),"{one}");
        let second=scan();
        assert_eq!(second["status"],"completed","{second}");
        assert_ne!(first_session,&second["session_id"]);
        let two=query(&second["session_id"]);
        assert_eq!(one["total_matches"],two["total_matches"]);
        assert_eq!(query(first_session)["total_matches"],one["total_matches"]);
        let c=crate::connection(&data,false).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM scan_roots",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        assert_eq!(c.query_row("SELECT count(*) FROM scan_sessions",[],|r|r.get::<_,i64>(0)).unwrap(),2);
        assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots",[],|r|r.get::<_,String>(0)).unwrap(),second["session_id"].as_str().unwrap());
        assert_eq!(c.query_row("SELECT count(*) FROM assets",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        drop(c);
        let rejected=crate::invoke(&data,"roots.add",json!({"path":root,"depth":33})).unwrap_err();
        assert_eq!(rejected.code,"ERR_VALIDATION");
    }
}

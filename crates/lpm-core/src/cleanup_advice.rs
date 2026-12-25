//! Read-only selected-file cleanup impact advice. This is intentionally NOT
//! space.plan_cleanup, a confirm_token, or authorization to move/delete files.
use super::*;
use std::{collections::{BTreeMap,BTreeSet},time::Instant};
const SAFE:u64=9_007_199_254_740_991;
const MAX_SCOPES:usize=4;
const MAX_SELECTED:usize=16;
const MAX_OUTPUT:usize=192*1024;
fn bad()->CoreError{err("ERR_VALIDATION","请选择当前完整统计页面的明确文件、已登记目标卷及只读假设模式")}
fn stale()->CoreError{err("ERR_STALE_REVISION","文件标签、台账或完整元数据已改变；未生成清理建议")}
fn limit()->CoreError{err("ERR_READ_BUDGET","完整影响核对达到安全预算；未返回部分净收益")}
fn volume_rows(c:&Connection)->R<Vec<Value>>{
 let mut q=c.prepare("SELECT d.volume_id,min(d.root_path),count(*) FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.is_archived=0 AND a.archive_status='active' AND d.volume_id IS NOT NULL AND d.volume_id<>'' AND d.root_path IS NOT NULL GROUP BY d.volume_id ORDER BY d.volume_id LIMIT 25")?;
 let rows=q.query_map([],|r|Ok(json!({"volume_id":r.get::<_,String>(0)?,"registered_example_path":r.get::<_,String>(1)?,"registered_deployments":r.get::<_,u64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>24||rows.iter().any(|r|r["registered_example_path"].as_str().is_none_or(|v|v.len()>8192)||r["volume_id"].as_str().is_none_or(|v|v.len()>256)){return Err(limit())}Ok(rows)
}
pub fn volumes(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&[])?;let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let result=json!({"items":volume_rows(&tx)?,"revision":space_analysis::revision(&tx)?,"registered_only":true,"free_space_verified":false,"filesystem_access":false});tx.commit()?;Ok(result)
}
fn choose(rows:&[Value],v:&Value)->R<String>{let x=v.as_str().filter(|s|!s.is_empty()).ok_or_else(bad)?;if rows.iter().any(|r|r["volume_id"]==x){Ok(x.into())}else{Err(bad())}}
fn plus(a:u64,b:u64)->R<u64>{a.checked_add(b).filter(|v|*v<=SAFE).ok_or_else(limit)}
#[derive(Debug,Default)]
struct Group{size:u64,links:u64,allocated:Option<u64>,paths:BTreeSet<String>,selected:Vec<Value>,risks:BTreeSet<&'static str>}
fn normalized(p:&str)->String{
 let n=p.replace('\\',"/");
 // For possible path aliases on Win, case-fold ONLY to avoid falsely
 // counting aliases or to add preventive path risk, never to clear protection.
 #[cfg(windows)] {return n.to_lowercase()}
 #[cfg(not(windows))] {n}
}
fn abs_path(d:&Value,p:&str)->R<String>{
 let base=d["path"].as_str().ok_or_else(stale)?;
 if p=="."&&d["delivery_form"]=="single_file"{return Ok(base.into())}
 if p=="."||p.is_empty()||p.len()>8192||p.split('/').any(|s|s.is_empty()||s=="."||s==".."||s.contains(['\\',':','\0'])){return Err(stale())}
 Ok(format!("{}/{}",base.trim_end_matches('/'),p))
}
fn attachment_paths(c:&Connection)->R<BTreeSet<String>>{
 let mut q=c.prepare("SELECT stored_path FROM kb_attachments WHERE storage_mode='external_ref' LIMIT 20001")?;
 let mut out=BTreeSet::new();let mut bytes=0usize;for r in q.query_map([],|r|r.get::<_,String>(0))?{
  let p=r?;bytes=bytes.saturating_add(p.len());if out.len()>=20_000||bytes>16*1024*1024||p.len()>8192{return Err(limit())}out.insert(normalized(&p));
 }Ok(out)
}
fn risks(c:&Connection,group:&mut Group,vol:&str,id:&str,dep:&str,path:&str,attached:&BTreeSet<String>)->R<()>{
 // This feature never infers rebuildability, safe absence of user data,
 // current exclusive allocation, or permission to clean. Historical keys
 // are conservative signals, including possible reclaimed/reused file IDs.
 let known:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM deployment_files WHERE volume_id=? AND file_index=? AND (is_user_protected<>0 OR category='user_output'))",params![vol,id],|r|r.get(0))?;
 if known{group.risks.insert("historical_output_protection_key");}
 let cache:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM deployment_files WHERE volume_id=? AND file_index=? AND category='cache')",params![vol,id],|r|r.get(0))?;
 if cache{group.risks.insert("cache_label_not_rebuildability_evidence");}
 let res:(bool,bool)=c.query_row("SELECT EXISTS(SELECT 1 FROM resource_file_identities i JOIN shared_resources s ON s.id=i.resource_id WHERE i.volume_id=?1 AND i.file_index=?2),EXISTS(SELECT 1 FROM resource_file_identities i JOIN shared_resources s ON s.id=i.resource_id WHERE i.volume_id=?1 AND i.file_index=?2 AND (s.protection_level IN ('protected','user_trained') OR s.origin_type='user_trained'))",params![vol,id],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if res.0{group.risks.insert("registered_resource_key");}if res.1{group.risks.insert("historical_protected_resource_key");}
 if attached.contains(&normalized(path)){group.risks.insert("registered_external_attachment_path");}
 let entry:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.volume_id=? AND e.target_file_id=?)",params![vol,id],|r|r.get(0))?;
 if entry{group.risks.insert("registered_entrypoint_key");}
 let git:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM git_repos WHERE deployment_id=?)",[dep],|r|r.get(0))?;
 if git{group.risks.insert("registered_git_worktree_contents_not_verified_safe");}
 group.risks.insert("user_data_and_rebuildability_not_fully_verified");
 Ok(())
}
pub fn advice(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["target_volume_id","mode","quarantine_volume_id","targets","expected_revision"])?;
 let rev=p["expected_revision"].as_i64().filter(|r|*r>0).ok_or_else(bad)?;
 let mode=p["mode"].as_str().filter(|s|matches!(*s,"recycle_bin"|"quarantine")).ok_or_else(bad)?;
 let inputs=p["targets"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_SCOPES).ok_or_else(bad)?;
 let _guard=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;
 if space_analysis::revision(&tx)?!=rev||space_analysis::busy(&tx)?{return Err(stale())}
 let volumes=volume_rows(&tx)?;let target=choose(&volumes,&p["target_volume_id"])?;
 let dest=if mode=="quarantine"{Some(choose(&volumes,&p["quarantine_volume_id"])?)}else{if p.get("quarantine_volume_id").is_some(){return Err(bad())}None};
 let mut contexts=vec![];let mut deps=BTreeSet::new();let mut seen=BTreeSet::new();let mut count=0;
 for input in inputs{
  scan_jobs::object(input,&["task_id","inventory_digest","paths"])?;let tid=scan_jobs::task_id(input)?;
  if !seen.insert(tid.to_owned()){return Err(bad())}
  let (d,v)=space_analysis::protection_context(&tx,tid,rev)?;
  if !deps.insert(d["id"].as_str().ok_or_else(stale)?.to_owned()){return Err(bad())}
  let inv=&v["result"]["file_inventory"];if input["inventory_digest"]!=inv["inventory_digest"]{return Err(stale())}
  let paths=input["paths"].as_array().filter(|x|!x.is_empty()&&x.len()<=10).ok_or_else(bad)?;count+=paths.len();if count>MAX_SELECTED{return Err(limit())}
  let page=inv["items"].as_array().ok_or_else(stale)?;let mut selected=BTreeMap::new();
  for v in paths{
   let path=v.as_str().filter(|s|!s.is_empty()&&s.len()<=8192).ok_or_else(bad)?;
   let x=page.iter().find(|x|x["relative_path"]==path).ok_or_else(bad)?;
   let id=x["file_index"].as_str().filter(|v|!v.is_empty()).ok_or_else(stale)?;
   if selected.insert(path.to_owned(),id.to_owned()).is_some(){return Err(bad())}
  }
  contexts.push((tid.to_owned(),d,inv["inventory_digest"].clone(),selected));
 }
 tx.commit()?;drop(c);
 let mut evidence=vec![];let start=Instant::now();let mut entries=0usize;
 for (tid,d,digest,selected) in &contexts{
  let ms=space_analysis::MS.saturating_sub(start.elapsed().as_millis().min(u64::MAX as u128) as u64);let cap=space_analysis::CAP.saturating_sub(entries);
  if ms==0||cap==0{return Err(limit())}
  let m=crate::output_protection::inventory_budget(data,d,cap,ms)?;
  if m["inventory_digest"]!=*digest{return Err(stale())}
  entries=entries.saturating_add(m["entries_checked"].as_u64().ok_or_else(stale)? as usize);
  let fs=m["files"].as_array().ok_or_else(stale)?;let mut found=0;
  for f in fs{
   let rel=f["relative_path"].as_str().ok_or_else(stale)?;
   if let Some(expected)=selected.get(rel){
    let (vol,id)=crate::output_protection::ident(f)?;
    if id!=expected||d["volume"]!=vol{return Err(stale())}found+=1;
    evidence.push(json!({"task_id":tid,"deployment":d,"file":f}));
   }
  }
  if found!=selected.len(){return Err(stale())}
 }
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;
 if space_analysis::revision(&tx)?!=rev||space_analysis::busy(&tx)?||volume_rows(&tx)?!=volumes{return Err(stale())}
 for (tid,d,_,_) in &contexts{if space_analysis::protection_context(&tx,tid,rev)?.0!=*d{return Err(stale())}}
 let attach=attachment_paths(&tx)?;let mut groups:BTreeMap<(String,String),Group>=BTreeMap::new();
 for row in evidence{
  let d=&row["deployment"];let f=&row["file"];let (vol,id)=crate::output_protection::ident(f)?;
  let physical=&f["physical"];let size=physical["size_bytes"].as_u64().filter(|v|*v<=SAFE).ok_or_else(stale)?;
  let links=physical["link_count"].as_u64().filter(|v|*v>0).ok_or_else(stale)?;
  let allocation=physical["allocated_bytes"].as_u64().filter(|v|*v<=SAFE);
  let g=groups.entry((vol.into(),id.into())).or_insert_with(||Group{size,links,allocated:allocation,..Default::default()});
  if g.size!=size||g.links!=links||g.allocated!=allocation{return Err(stale())}
  let rel=f["relative_path"].as_str().ok_or_else(stale)?;let path=abs_path(d,rel)?;
  g.paths.insert(normalized(&path));let dep=d["id"].as_str().ok_or_else(stale)?;
  risks(&tx,g,vol,id,dep,&path,&attach)?;
  g.selected.push(json!({"deployment_id":dep,"relative_path":rel,"path":path}));
 }
 let mut reports=vec![];let mut volumes_report=BTreeMap::<String,(u64,Option<u64>,usize,bool)>::new();let mut target_projected_zero=true;let mut non_target=0u64;
 for ((vol,id),mut g) in groups{
  if g.paths.len() as u64>g.links{g.risks.insert("selected_alias_count_inconsistent");}
  else if (g.paths.len() as u64)<g.links{g.risks.insert("other_hardlinks_remain");}
  // With no actual destination/backup/exclusive allocation/authorized
  // executor, only structural same-volume/no-target-involvement zeros are
  // defensible; no positive estimate is generated for any mode.
  let destination=dest.as_deref().unwrap_or(&vol);
  let relevant_cross=destination!=vol&&(vol==target||destination==target);
  if relevant_cross{target_projected_zero=false}
  let local_zero=destination==vol;
  let s=volumes_report.entry(vol.clone()).or_insert((0,Some(0),0,false));
  s.0=plus(s.0,g.size)?;s.1=s.1.and_then(|a|a.checked_add(g.allocated?)).filter(|a|*a<=SAFE);s.2+=1;s.3|=!local_zero;
  if vol!=target{non_target=plus(non_target,g.size)?}
  reports.push(json!({"volume_id":vol,"file_index":id,"linked_logical_bytes":g.size,"observed_allocated_bytes":g.allocated,"selected_distinct_path_spellings":g.paths.len(),"actual_link_count":g.links,"selected_paths":g.selected,"risk_reasons":g.risks,"same_volume_assumption":local_zero,"structural_source_volume_gain_bytes":if local_zero{Some(0)}else{None},"reclaimable_contribution_if_links_remain":if (g.paths.len() as u64)<g.links{Some(0)}else{None},"eligible":false,"disposition":"blocked_unknown_or_protected"}));
 }
 let target_linked=volumes_report.get(&target).map_or(0,|x|x.0);let summaries:Vec<_>=volumes_report.into_iter().map(|(volume,(logical,allocation,physical,cross))|json!({"volume_id":volume,"linked_logical_bytes":logical,"observed_allocated_bytes":allocation,"unique_physical_files":physical,"source_gain_if_same_volume":if cross{None}else{Some(0)},"target_volume":volume==target})).collect();
 let out=json!({"mode":mode,"target_volume_id":target,"hypothetical_quarantine_volume_id":dest,"target_selected_linked_logical_bytes":target_linked,"other_selected_linked_logical_bytes":non_target,"target_projected_net_bytes":if target_projected_zero{Some(0)}else{None},"target_currently_actionable_net_bytes":0,"target_net_basis":if target_projected_zero{"structural_zero_same_volume_or_no_target_involvement"}else{"unknown_cross_volume_allocation_destination_backup_and_exclusivity"},"selected_path_count":count,"volumes":summaries,"items":reports,"actual_entries_rechecked":entries,"eligible_targets":0,"execution_available":false,"confirm_token":Value::Null,"official_plan":false,"read_only_advice":true,"user_data_backed_up":false,"target_directory_verified":false,"disk_mutation":false,"catalog_mutation":false,"global_revision":rev,"coverage_partial":false});
 if out.to_string().len()>MAX_OUTPUT{return Err(limit())}Ok(out)
}

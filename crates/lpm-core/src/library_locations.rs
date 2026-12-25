//! Read-only details from this ledger. A deployment is a location, not another top-level asset.
//! Do not infer availability or launchability from a path, and never expose hooks/arguments/credentials.
use super::*;
// Validate historical same-scan physical observations, not a live file
// property or the current runtime. This read is not authority to execute.
fn manual_pe_provenance(c:&Connection,aid:&str,did:&str,receipt:&Value,item:&Value)->R<bool>{
 use pandian_native_catalog_bridge::observation_witness as w;
 fn label(v:&Value)->Option<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=256&&s.trim()==*s&&!s.chars().any(char::is_control))}
 fn token(v:&Value)->Option<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b)))}
 fn version(s:&str)->bool{(1..=4).contains(&s.split('.').count())&&s.split('.').all(|k|!k.is_empty()&&k.bytes().all(|b|b.is_ascii_digit())&&k.parse::<u16>().is_ok())}
 fn norm(s:&str)->String{if cfg!(windows){s.replace('\\',"/").to_lowercase()}else{s.to_owned()}}
 fn read(raw:Option<String>)->Option<Value>{serde_json::from_str(&raw?).ok()}
 let m=&receipt["metadata"];
 let (Some(rid),Some(sid),Some(ep),Some(_product),Some(pubn),Some(ver),Some(vol),Some(fid))=
 (token(&receipt["root_id"]),token(&receipt["session_id"]),receipt["selected_entry"].as_str().filter(|p|p.len()<=2048&&w::path(p)&&p.to_ascii_lowercase().ends_with(".exe")&&p.contains('/')),label(&m["product"]),label(&m["publisher"]),label(&m["version"]).filter(|s|version(s)),m["identity"]["volume_id"].as_str(),m["identity"]["file_id"].as_str())else{return Ok(false)};
 if receipt["source"]!="manual_pe_versions_v118"||receipt["explicit_user_confirmed_group"]!=true||receipt["publisher_authenticated"]!=false||m["path"]!=ep||item["publisher"]!=pubn||item["version"]!=ver||!w::physical(vol,fid){return Ok(false)}
 let (Some(root),Some(rootvol))=c.query_row("SELECT path,volume_id FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,Option<String>>(1)?))).optional()?.unwrap_or_default()else{return Ok(false)};
 if rootvol!=vol||!Path::new(&root).is_absolute(){return Ok(false)}
 let relative_dir=ep.rsplit_once('/').unwrap().0;
 let selected_abs=Path::new(&root).join(ep);let deployment_abs=Path::new(&root).join(relative_dir);
 let (Some(selected),Some(directory))=(selected_abs.to_str(),deployment_abs.to_str())else{return Ok(false)};
 let (cp,rp,dvol,dfid):(Option<String>,Option<String>,Option<String>,Option<String>)=c.query_row("SELECT canonical_path,root_path,volume_id,root_dir_file_id FROM deployments WHERE id=? AND asset_id=?",params![did,aid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
 let Some(dfid)=dfid.filter(|f|w::physical(vol,f)&&f!=fid)else{return Ok(false)};
 if dvol.as_deref()!=Some(vol)||!cp.as_ref().is_some_and(|p|norm(p)==norm(directory))||!rp.as_ref().is_some_and(|p|norm(p)==norm(directory)){return Ok(false)}
 let entries=c.prepare("SELECT id,program_path,target_file_id,created_by,role FROM entrypoints WHERE deployment_id=? LIMIT 101")?.query_map([did],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut selected_entries=entries.iter().filter(|(_,path,target,by,role)|norm(path)==norm(selected)&&target.as_deref()==Some(fid)&&by=="user"&&role=="primary");
 let Some((eid,..))=selected_entries.next()else{return Ok(false)};if entries.len()>100||selected_entries.next().is_some(){return Ok(false)}
 // Historical source must be exactly one session linked only to the declared
 // root, with a valid saved PE receipt and same-scan directory+file witnesses.
 let raw=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.scoped_pe_v117') AS BLOB))<=1048576 THEN json_extract(summary_json,'$.scoped_pe_v117') END,CASE WHEN length(CAST(json_extract(summary_json,'$.observation_witness_v53') AS BLOB))<=4202496 THEN json_extract(summary_json,'$.observation_witness_v53') END FROM scan_sessions WHERE id=?1 AND status='completed' AND json_extract(summary_json,'$.baseline_advanced')=1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2) AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND (root_id IS NULL OR root_id<>?2))",params![sid,rid],|r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,Option<String>>(1)?))).optional()?;
 let Some((a,b))=raw else{return Ok(false)};let (Some(pe),Some(wi))=(read(a),read(b))else{return Ok(false)};
 if !matches!(pe["state"].as_str(),Some("attempted"|"limited"))||pe["items"].as_array().filter(|a|a.len()<=128).is_none_or(|a|a.iter().filter(|x|x["path"]==ep&&*x==m).count()!=1||a.iter().filter(|x|x["path"]==ep).count()!=1)||wi["state"]!="complete"||wi["physical_coverage_complete"]!=true{return Ok(false)}
 let Some(nonce)=wi["nonce"].as_str().filter(|n|w::fixed_hex(n,32))else{return Ok(false)};
 let Some(rows)=wi["rows"].as_array().filter(|a|a.len()<=w::MAX_ITEMS)else{return Ok(false)};
 for(path,k,f)in[(relative_dir,"directory",dfid.as_str()),(ep,"file",fid)]{
  let pr=w::path_ref(nonce,path);let ir=w::physical_ref(nonce,vol,f);let mut hits=rows.iter().filter(|r|r[1]==pr);
  if !hits.next().is_some_and(|r|r[2]==ir&&r[3]==k)||hits.next().is_some(){return Ok(false)}
 }
 // The audited confirmation must exist for this actual asset, not merely a
 // boolean claimed by a standalone deployment JSON object.
 let audits=c.prepare("SELECT CASE WHEN length(CAST(undo_payload_json AS BLOB))<=1048576 THEN undo_payload_json END FROM review_batches WHERE is_undone=0 AND CASE WHEN json_valid(undo_payload_json) THEN json_extract(undo_payload_json,'$.operation')='manual_pe_versions_v118' AND json_extract(undo_payload_json,'$.asset_id')=? ELSE 0 END LIMIT 2")?.query_map([aid],|r|r.get::<_,Option<String>>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [raw]=audits.as_slice()else{return Ok(false)};let Some(audit)=read(raw.clone())else{return Ok(false)};
 let Some(rows)=audit["state"][1].as_array().filter(|r|r.len()<=64)else{return Ok(false)};
 let matches=rows.iter().filter_map(|r|read(r.as_str().map(str::to_owned))).filter(|r|r["id"]==did).collect::<Vec<_>>();
 let [row]=matches.as_slice()else{return Ok(false)};
 Ok(row["entry"]==*eid&&row["entry_file"]==fid&&row["vol"]==vol&&row["file"]==dfid&&row["program"].as_str().is_some_and(|p|norm(p)==norm(selected))&&row["canonical"].as_str().is_some_and(|p|norm(p)==norm(directory))&&read(row["source"].as_str().map(str::to_owned)).as_ref()==Some(receipt))
}
pub(crate) fn attach(c:&Connection,data:&Path,id:&str,mut asset:Value)->R<Value>{
 let total:i64=c.query_row("SELECT count(*) FROM deployments WHERE asset_id=?",[id],|row|row.get(0))?;
 let mut q=c.prepare("SELECT d.id,d.label,d.root_path,d.delivery_form,d.health_status,d.version,d.is_preferred,d.publisher,
   (SELECT count(*) FROM entrypoints e WHERE e.deployment_id=d.id),
   (SELECT count(*) FROM entrypoints e WHERE e.deployment_id=d.id AND e.requires_review=1)
   FROM deployments d WHERE d.asset_id=? ORDER BY d.is_preferred DESC,d.label,d.id LIMIT 100")?;
 let mut items=q.query_map([id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"label":r.get::<_,String>(1)?,"root_path":r.get::<_,Option<String>>(2)?,"delivery_form":r.get::<_,String>(3)?,"health_status":r.get::<_,String>(4)?,"version":r.get::<_,Option<String>>(5)?,"is_preferred":r.get::<_,bool>(6)?,"publisher":r.get::<_,Option<String>>(7)?,"entry_count":r.get::<_,i64>(8)?,"review_required_count":r.get::<_,i64>(9)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let group_audit:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM review_batches WHERE is_undone=0 AND CASE WHEN json_valid(undo_payload_json) THEN json_extract(undo_payload_json,'$.operation')='manual_pe_versions_v118' AND json_extract(undo_payload_json,'$.asset_id')=? ELSE 0 END)",[id],|r|r.get(0))?;
 for item in &mut items{
   let did=item["id"].as_str().ok_or_else(||err("ERR_DB_INCOMPATIBLE","部署编号缺失"))?.to_owned();
   let mut es=c.prepare("SELECT name,role,program_path,requires_review,is_preferred,target_file_id FROM entrypoints WHERE deployment_id=? ORDER BY CASE WHEN role='primary' THEN 0 WHEN role='maintenance' THEN 2 ELSE 1 END,name LIMIT 101")?;
   let entries=es.query_map([&did],|r|Ok(json!({"name":r.get::<_,String>(0)?,"role":r.get::<_,String>(1)?,"program_path":r.get::<_,Option<String>>(2)?,"requires_review":r.get::<_,bool>(3)?,"is_preferred":r.get::<_,bool>(4)?,"identity_recorded":r.get::<_,Option<String>>(5)?.is_some()})))?.collect::<rusqlite::Result<Vec<_>>>()?;
   let raw:String=c.query_row("SELECT source_origin_json FROM deployments WHERE id=?",[&did],|r|r.get(0))?;
   let receipt:Value=serde_json::from_str(&raw).unwrap_or(Value::Null);
   // This provenance is stored by the actual explicit grouping transaction.
   // Do not treat a local PE company field as an authenticated publisher.
   if group_audit||receipt["source"]=="manual_pe_versions_v118"{
      let confirmed=manual_pe_provenance(c,id,&did,&receipt,item).unwrap_or(false);
      item["version_provenance"]=json!({"basis":if confirmed{"user_confirmed_group_local_pe"}else{"manual_group_receipt_incomplete"},"publisher_authenticated":false,"actual_runtime_verified_by_group":false,"group_user_confirmed":confirmed});
   }
   let links=if receipt["source"]=="explicit_product_versions_v70"{receipt["claim"]["scoped_shortcuts"].as_array().into_iter().flatten().take(32).map(|l|json!({"path":l["path"],"target":l["target"],"role":l["role"]})).collect::<Vec<_>>()}else{Vec::new()};
   let git:Option<Value>=c.query_row("SELECT common_git_dir,is_worktree,current_branch,remote_url,sync_state,local_work_detail_json FROM git_repos WHERE deployment_id=?",[&did],|r|{
      let raw:String=r.get(5)?;let d:Value=serde_json::from_str(&raw).unwrap_or(Value::Null);
      Ok(json!({"common_git_dir":r.get::<_,String>(0)?,"is_worktree":r.get::<_,bool>(1)?,"branch":r.get::<_,Option<String>>(2)?,"remote_url":crate::git_ledger::safe_remote(r.get::<_,Option<String>>(3)?),"sync_state":r.get::<_,String>(4)?,"dirty":d["dirty"],"historical":true}))
   }).optional()?;if let Some(git)=git{item["git"]=git} item["entrypoints"]=json!(entries.iter().take(100).collect::<Vec<_>>());item["entrypoints_truncated"]=json!(entries.len()>100);item["scoped_shortcuts"]=json!(links);
 }
 asset["location_count"]=json!(total);asset["locations_truncated"]=json!(total>items.len() as i64);asset["locations"]=json!(items);crate::archive_ledger::attach(c,id,&mut asset)?;crate::component_ledger::attach(c,id,&mut asset)?;crate::suite_ledger::attach(c,id,&mut asset)?;crate::shared_dependency::attach(c,data,id,&mut asset)?;crate::jpackage_ledger::attach(c,id,&mut asset)?;Ok(asset)
}

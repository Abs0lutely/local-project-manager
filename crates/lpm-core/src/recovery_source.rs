//! Read-only local recovery-source evidence for one explicitly selected
//! ordinary file and one formal protected ZIP. Not a backup, cleanup plan,
//! restore authorization, or generalized cache classifier.
use super::*;
const MAX_CHOICES:usize=20;
fn bad()->CoreError{err("ERR_VALIDATION","请选择当前完整统计页的一个文件和它已登记的原始归档来源")}
fn stale()->CoreError{err("ERR_STALE_REVISION","归档、文件、范围或台账证据改变；未确认恢复来源")}
fn id(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn expected(p:&Value)->R<i64>{p["expected_revision"].as_i64().filter(|r|*r>0).ok_or_else(bad)}
pub fn choices(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","expected_revision"])?;let tid=scan_jobs::task_id(p)?;let rev=expected(p)?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let (d,_)=space_analysis::protection_context(&tx,tid,rev)?;
 let did=d["id"].as_str().ok_or_else(stale)?;
 let mut q=tx.prepare("SELECT s.id,s.name,s.canonical_path,a.archive_format,a.health_status,a.payload_verified,s.protection_level FROM archive_package_details a JOIN shared_resources s ON s.id=a.resource_id WHERE a.linked_deployment_id=? AND s.archive_status='active' ORDER BY s.id LIMIT 21")?;
 let rows=q.query_map([did],|r|Ok(json!({"resource_id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"format":r.get::<_,String>(3)?,"historical_health":r.get::<_,String>(4)?,"historical_payload_verified":r.get::<_,bool>(5)?,"protection_level":r.get::<_,String>(6)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>MAX_CHOICES||rows.iter().any(|r|r["path"].as_str().is_none_or(|s|s.len()>8192)){return Err(err("ERR_READ_BUDGET","归档来源超过完整查询预算"))}
 drop(q);tx.commit()?;let total=rows.len();Ok(json!({"items":rows,"count":total,"historical_only":true,"bytes_read":false,"revision":rev,"cleanup_authorized":false}))
}
fn scope(data:&Path,root:&Path,identity:&Value)->R<()>{
 let vol=identity["volume_id"].as_str().ok_or_else(stale)?;
 let exe=std::env::current_exe().map_err(|_|stale())?;let program=exe.parent().ok_or_else(stale)?;
 let a=pandian_scanner::simulation_scope(root,data,vol).map_err(|_|stale())?;
 let b=pandian_scanner::simulation_scope(root,program,vol).map_err(|_|stale())?;
 if a!=b||a.last()!=Some(identity){return Err(stale())}Ok(())
}
fn inside(a:&str,b:&str)->bool{
 let a=a.replace('\\',"/");let b=b.replace('\\',"/");
 #[cfg(windows)]let (a,b)=(a.to_lowercase(),b.to_lowercase());
 a==b||a.strip_prefix(b.trim_end_matches('/')).is_some_and(|tail|tail.starts_with('/'))
}
pub fn verify(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","expected_revision","inventory_digest","path","source_resource_id","confirm_read"])?;
 if p["confirm_read"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认只读取所选已登记ZIP容器及选定小文件做本地逐字节核对，不写入或运行"))}
 let task=scan_jobs::task_id(p)?;let rev=expected(p)?;let src=id(&p["source_resource_id"])?;
 let chosen=p["path"].as_str().filter(|s|!s.is_empty()&&s.len()<=255&&!s.contains(['/', '\\',':','\0'])&&*s!="."&&*s!="..").ok_or_else(bad)?;
 let _guard=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let (d,v)=space_analysis::protection_context(&tx,task,rev)?;
 if space_analysis::busy(&tx)?{return Err(crate::metadata_guard::busy_error())}
 let inv=&v["result"]["file_inventory"];if p["inventory_digest"]!=inv["inventory_digest"]{return Err(stale())}
 let row=inv["items"].as_array().ok_or_else(stale)?.iter().find(|r|r["relative_path"]==chosen).ok_or_else(bad)?;
 let target_file_id=row["file_index"].as_str().ok_or_else(stale)?.to_owned();
 let did=d["id"].as_str().ok_or_else(stale)?;
 let source=crate::archive_ledger::recovery_source(&tx,src,did)?;
 let source_root=Path::new(source["root"].as_str().ok_or_else(stale)?);
 let target_root=Path::new(d["path"].as_str().ok_or_else(stale)?);
 let expected_target=source_root.join(source["linked"]["target"].as_str().ok_or_else(stale)?).to_string_lossy().replace('\\',"/");
 if expected_target!=d["path"].as_str().ok_or_else(stale)?.replace('\\',"/")||inside(source["archive_path"].as_str().ok_or_else(stale)?,d["path"].as_str().ok_or_else(stale)?){return Err(stale())}
 let target_root_id=&source["linked"]["target_identity"];
 if target_root_id["volume_id"]!=d["volume"]||target_root_id["file_id"]!=d["identity"]||target_root_id["file_id"].is_null(){return Err(stale())}
 let linked_path=format!("{}/{}",source["linked"]["target"].as_str().ok_or_else(stale)?,chosen);
 let member=source["linked"]["members"].as_array().ok_or_else(stale)?.iter().find(|r|r["path"]==linked_path&&r["identity"]["file_id"]==target_file_id&&r["identity"]["volume_id"]==d["volume"]).ok_or_else(stale)?.clone();
 let protected=crate::output_protection::protected_keys(&tx,d["volume"].as_str().ok_or_else(stale)?)?.contains(&target_file_id);
 tx.commit()?;drop(c);
 // Selected target's entire metadata inventory must still be the observed
 // page; no content read here. Separately verify the exact source scope's
 // registered root, then read only the explicitly approved bounded pair.
 scope(data,source_root,&source["root_identity"])?;scope(data,target_root,target_root_id)?;
 let m=crate::output_protection::inventory_budget(data,&d,space_analysis::CAP,space_analysis::MS)?;
 if m["inventory_digest"]!=p["inventory_digest"]{return Err(stale())}
 let file=m["files"].as_array().ok_or_else(stale)?.iter().find(|r|r["relative_path"]==chosen).ok_or_else(stale)?;
 if file["physical"]["identity"]!=member["identity"]||file["physical"]["size_bytes"]!=member["size"]||member["size"].as_u64().is_none_or(|n|n>65536){return Err(stale())}
 let proof=pandian_scanner::verify_zip_recovery(source_root,&source["root_identity"],source["archive_relative"].as_str().ok_or_else(stale)?,&source["receipt"],target_root,target_root_id,chosen,file).ok_or_else(stale)?;
 if proof["member_sha256"]!=member["sha256"]||proof["target_identity"]!=member["identity"]{return Err(stale())}
 scope(data,source_root,&source["root_identity"])?;scope(data,target_root,target_root_id)?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let (again,_)=space_analysis::protection_context(&tx,task,rev)?;
 if again!=d||crate::archive_ledger::recovery_source(&tx,src,did)?!=source||space_analysis::busy(&tx)?{return Err(stale())}
 let same=source["volume"]==d["volume"];tx.commit()?;
 let result=json!({"status":"exact_bounded_local_member_match","task_id":task,"source_resource_id":src,"source_archive_path":source["archive_path"],"target_deployment_id":did,"target_relative_path":chosen,"proof":proof,"source_and_target_distinct_physical_objects":true,"same_volume":same,"off_volume_backup_verified":false,"target_historical_protection_key":protected,"retaining_source_required":true,"current_observation_only":true,"whole_deployment_recoverable_verified":false,"redownload_or_rebuild_verified":false,"actual_backup_created":false,"cleanup_authorized":false,"confirm_token":Value::Null,"disk_mutation":false,"catalog_mutation":false,"no_extraction":true,"revision":rev});
 Ok(result)
}

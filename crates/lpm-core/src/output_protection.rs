//! Explicit personal-output metadata protection. No cleanup, payload reads,
//! inferred file type, or ownership changes. Existing deployment_files only.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const FORMAT:&str="personal_output_protection_v105";
const MAX_ROWS:usize=20_000;
const MAX_ALIAS:usize=128;
const MAX_PLAN:usize=192*1024;
fn bad()->CoreError{err("ERR_VALIDATION","请选择当前完整统计页面上的明确普通文件；不会修改文件")}
fn stale()->CoreError{err("ERR_STALE_REVISION","位置、文件元数据或台账已经改变；未修改保护，请重新核验")}
fn budget()->CoreError{err("ERR_READ_BUDGET","文件保护记录或所选别名超过完整核验上限；未返回部分决定")}
fn rev(c:&Connection)->R<i64>{space_analysis::revision(c)}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn key(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn bump(c:&Connection,old:i64)->R<i64>{let next=old.checked_add(1).ok_or_else(stale)?;if c.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1 AND global_revision=?",params![next,old])?!=1{return Err(stale())}Ok(next)}
/// Cross-view conservative protection by a physical key. No traversal, no
/// claims of dependency or ownership, and no editing another deployment.
pub(super) fn protected_keys(c:&Connection,volume:&str)->R<BTreeSet<String>>{
 if volume.is_empty(){return Err(bad())}
 let mut q=c.prepare("SELECT DISTINCT file_index FROM deployment_files WHERE volume_id=? AND (is_user_protected<>0 OR category='user_output') ORDER BY file_index LIMIT 20001")?;
 let rows=q.query_map([volume],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>MAX_ROWS||rows.iter().any(|s|s.is_empty()||s.len()>256){return Err(budget())}Ok(rows.into_iter().collect())
}
pub(super) fn ident(f:&Value)->R<(&str,&str)>{
 let id=f["physical"]["identity"]["file_id"].as_str().filter(|s|!s.is_empty()&&s.len()<=256).ok_or_else(stale)?;
 let vol=f["physical"]["identity"]["volume_id"].as_str().filter(|s|!s.is_empty()&&s.len()<=256).ok_or_else(stale)?;Ok((vol,id))
}
pub(super) fn page(m:&Value,v:&Value,protected:&BTreeSet<String>)->R<Value>{
 let digest=m["inventory_digest"].as_str().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(stale)?;
 let files=m["files"].as_array().ok_or_else(stale)?;let members=m["members"].as_array().ok_or_else(stale)?;
 let by:BTreeMap<_,_>=members.iter().filter_map(|x|Some((x["file_index"].as_str()?,x))).collect();
 if by.len()!=members.len(){return Err(stale())}
 let query=v["file_query"].as_str().unwrap_or("");let needle=query.to_lowercase();
 let pg=v["file_page"].as_u64().unwrap_or(1).clamp(1,100_000);let size=v["file_page_size"].as_u64().unwrap_or(20).clamp(1,20);
 let skip=((pg-1)*size) as usize;let mut total=0usize;let mut items=vec![];let mut bytes=0usize;let mut withheld=false;
 for f in files{
   let p=f["relative_path"].as_str().ok_or_else(stale)?;if !p.to_lowercase().contains(&needle){continue}
   let ix=total;total+=1;if ix<skip||ix>=skip+size as usize{continue}
   let (_,id)=ident(f)?;let source=by.get(id).ok_or_else(stale)?;
   let r=json!({"relative_path":p,"file_index":id,"size_bytes":source["size_bytes"],"link_count":source["link_count"],"alias_count":source["alias_count"],"protection":if protected.contains(id){"protected_by_recorded_physical_identity"}else{"not_confirmed_unknown"}});
   bytes=bytes.saturating_add(r.to_string().len());if bytes>48*1024{withheld=true;continue}items.push(r)
 }
 if withheld{items.clear()}
 Ok(json!({"inventory_digest":digest,"query":query,"page":pg,"page_size":size,"total_matching_paths":total,"items":items,"page_withheld":withheld,"reason":if withheld{Some("请缩小筛选或每页条数")}else{None},"all_observed_files":files.len(),"read_payload":false,"only_explicit_selection":true}))
}
fn inventory(data:&Path,d:&Value)->R<Value>{
 inventory_budget(data,d,space_analysis::CAP,space_analysis::MS)
}
pub(super) fn inventory_budget(data:&Path,d:&Value,cap:usize,ms:u64)->R<Value>{
 let exe=std::env::current_exe().map_err(|_|stale())?;let prog=exe.parent().ok_or_else(stale)?;
 let r=pandian_scanner::size_measure::measure_inventory(Path::new(d["path"].as_str().ok_or_else(stale)?),data,prog,d["volume"].as_str().ok_or_else(stale)?,d["identity"].as_str().ok_or_else(stale)?,d["delivery_form"]=="single_file",cap,ms,&mut |_|false);
 if r["state"]!="complete"{return Err(err("ERR_STALE_REVISION","完整文件元数据重新核验失败；未修改任何保护记录"))}Ok(r)
}
const SELECT_ROWS:&str="SELECT id,deployment_id,volume_id,file_index,relative_path,size_bytes,category,is_user_protected,link_count,last_seen_scan_id FROM deployment_files";
fn row(r:&rusqlite::Row<'_>)->rusqlite::Result<Value>{Ok(json!({"id":r.get::<_,String>(0)?,"deployment_id":r.get::<_,String>(1)?,"volume_id":r.get::<_,String>(2)?,"file_index":r.get::<_,String>(3)?,"relative_path":r.get::<_,String>(4)?,"size_bytes":r.get::<_,u64>(5)?,"category":r.get::<_,String>(6)?,"is_user_protected":r.get::<_,i64>(7)?,"link_count":r.get::<_,u64>(8)?,"last_seen_scan_id":r.get::<_,Option<String>>(9)?}))}
fn dep_rows(c:&Connection,d:&str)->R<Vec<Value>>{
 let mut q=c.prepare(&format!("{SELECT_ROWS} WHERE deployment_id=? ORDER BY id LIMIT 20001"))?;
 let mut result=vec![];let mut bytes=0usize;let mut rs=q.query([d])?;
 while let Some(r)=rs.next()?{let v=row(r)?;bytes=bytes.saturating_add(v.to_string().len());if result.len()>=MAX_ROWS||bytes>16*1024*1024{return Err(budget())}result.push(v)}
 Ok(result)
}
fn row_id(c:&Connection,id:&str)->R<Option<Value>>{Ok(c.query_row(&format!("{SELECT_ROWS} WHERE id=?"),[id],row).optional()?)}
fn exact_changes(c:&Connection,plan:&Value)->R<()>{
 let d=plan["deployment"]["id"].as_str().ok_or_else(stale)?;let rows=dep_rows(c,d)?;
 for a in plan["changes"].as_array().ok_or_else(stale)?{
  let after=&a["after"];let current:Vec<_>=rows.iter().filter(|r|r["volume_id"]==after["volume_id"]&&r["file_index"]==after["file_index"]&&r["relative_path"]==after["relative_path"]).collect();
  if a["before"].is_null(){if !current.is_empty(){return Err(stale())}}else if current.len()!=1||current[0]!=&a["before"]{return Err(stale())}
 }
 Ok(())
}
fn plan(data:&Path,p:&Value)->R<Value>{
 let task=scan_jobs::task_id(p)?;let expected=p["expected_revision"].as_i64().filter(|v|*v>0&&*v<i64::MAX).ok_or_else(bad)?;
 let paths=p["paths"].as_array().filter(|v|!v.is_empty()&&v.len()<=10).ok_or_else(bad)?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let (d,v)=space_analysis::protection_context(&t,task,expected)?;
 if space_analysis::busy(&t)?{return Err(crate::metadata_guard::busy_error())}
 let selected_page=v["result"]["file_inventory"]["items"].as_array().ok_or_else(stale)?;
 let old_digest=v["result"]["file_inventory"]["inventory_digest"].as_str().ok_or_else(stale)?;
 if p["inventory_digest"]!=old_digest{return Err(stale())}
 let mut picked=BTreeSet::new();let mut ids=BTreeSet::new();let mut selected_identity=BTreeMap::new();
 for x in paths{
  let s=x.as_str().filter(|s|s.len()<=8192&&!s.is_empty()).ok_or_else(bad)?;if !picked.insert(s.to_owned()){return Err(bad())}
  let x=selected_page.iter().find(|x|x["relative_path"]==s).ok_or_else(bad)?;
  let id=x["file_index"].as_str().ok_or_else(stale)?;ids.insert(id.to_owned());selected_identity.insert(s.to_owned(),id.to_owned());
 }
 t.commit()?;drop(c);
 let m=inventory(data,&d)?;if m["inventory_digest"]!=old_digest{return Err(stale())}
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let (current,_)=space_analysis::protection_context(&tx,task,expected)?;
 if current!=d||space_analysis::busy(&tx)?{return Err(stale())}
 let did=d["id"].as_str().ok_or_else(stale)?;let volume=d["volume"].as_str().ok_or_else(stale)?;
 let existing=dep_rows(&tx,did)?;let protected=protected_keys(&tx,volume)?;
 let rows=m["files"].as_array().ok_or_else(stale)?;let mut groups=BTreeMap::<String,Vec<&Value>>::new();
 let mut proved=0usize;
 for f in rows{let (vol,id)=ident(f)?;if vol!=volume{return Err(stale())}
  let path=f["relative_path"].as_str().ok_or_else(stale)?;
  if let Some(wanted)=selected_identity.get(path){if wanted!=id{return Err(stale())}proved+=1;}
  if ids.contains(id){groups.entry(id.into()).or_default().push(f);}}
 if proved!=selected_identity.len(){return Err(stale())}
 if groups.len()!=ids.len()||groups.values().map(Vec::len).sum::<usize>()>MAX_ALIAS{return Err(budget())}
 let mut changes=vec![];let mut report=vec![];
 for (id,files) in groups{
  let first=files.first().ok_or_else(stale)?;let links=first["physical"]["link_count"].as_u64().ok_or_else(stale)?;
  let count=files.len();if links<count as u64{return Err(stale())}
  let mut list=vec![];
  for f in files{
   let path=f["relative_path"].as_str().ok_or_else(stale)?;list.push(path.to_owned());
   let same:Vec<_>=existing.iter().filter(|x|x["volume_id"]==volume&&x["file_index"]==id&&x["relative_path"]==path).collect();
   if same.len()>1{return Err(stale())}
   let before=same.first().map(|r|(**r).clone()).unwrap_or(Value::Null);
   if before["category"]=="user_output"&&before["is_user_protected"]==1{continue}
   let after=json!({"id":before["id"],"deployment_id":did,"volume_id":volume,"file_index":id,"relative_path":path,"size_bytes":f["physical"]["size_bytes"],"category":"user_output","is_user_protected":1,"link_count":links,"last_seen_scan_id":before["last_seen_scan_id"]});
   changes.push(json!({"before":before,"after":after}));
  }
  report.push(json!({"file_index":id,"volume_id":volume,"paths":list,"observed_alias_count":count,"link_count":links,"other_links_outside_scope":links>count as u64,"previously_known_protected":protected.contains(&id)}));
 }
 let mut result=json!({"format":FORMAT,"global_revision":expected,"task_id":task,"deployment":d,"inventory_digest":old_digest,"selected_paths":picked,"physical_groups":report,"changes":changes,"changed_path_rows":changes.len(),"files_modified":false,"outside_paths_read":false,"ownership_modified":false,"unconfirmed_files_remain_unknown":true});
 if result.to_string().len()>MAX_PLAN{return Err(budget())}let digest=hash(&result);result["digest"]=json!(digest);Ok(result)
}
fn fields(v:&Value)->R<(&str,&str,&str,&str,u64,&str,i64,u64,Option<&str>)>{
 Ok((v["deployment_id"].as_str().ok_or_else(stale)?,v["volume_id"].as_str().ok_or_else(stale)?,v["file_index"].as_str().ok_or_else(stale)?,v["relative_path"].as_str().ok_or_else(stale)?,v["size_bytes"].as_u64().ok_or_else(stale)?,v["category"].as_str().ok_or_else(stale)?,v["is_user_protected"].as_i64().filter(|n|*n==0||*n==1).ok_or_else(stale)?,v["link_count"].as_u64().filter(|n|*n>0).ok_or_else(stale)?,v["last_seen_scan_id"].as_str()))
}
fn insert(c:&Connection,v:&Value)->R<()>{
 let id=key(&v["id"])?;let (dep,vol,f,path,size,cat,p,links,scan)=fields(v)?;
 c.execute("INSERT INTO deployment_files(id,deployment_id,volume_id,file_index,relative_path,size_bytes,category,is_user_protected,link_count,last_seen_scan_id) VALUES(?,?,?,?,?,?,?,?,?,?)",params![id,dep,vol,f,path,size,cat,p,links,scan])?;Ok(())
}
fn update(c:&Connection,v:&Value)->R<()>{
 let id=key(&v["id"])?;let (dep,vol,f,path,size,cat,p,links,scan)=fields(v)?;
 if c.execute("UPDATE deployment_files SET size_bytes=?,category=?,is_user_protected=?,link_count=?,last_seen_scan_id=? WHERE id=? AND deployment_id=? AND volume_id=? AND file_index=? AND relative_path=?",params![size,cat,p,links,scan,id,dep,vol,f,path])?!=1{return Err(stale())}Ok(())
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","paths","inventory_digest","expected_revision"])?;let _guard=crate::metadata_guard::acquire(data)?;plan(data,p)
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["task_id","paths","inventory_digest","expected_revision","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认只标记本次已核验物理文件为个人成果"))}
 let _guard=crate::metadata_guard::acquire(data)?;let pre=plan(data,p)?;
 if p["digest"]!=pre["digest"]{return Err(stale())}
 let expected=pre["global_revision"].as_i64().ok_or_else(stale)?;
 if pre["changed_path_rows"]==0{return Ok(json!({"batch_id":null,"changed_path_rows":0,"global_revision":expected,"files_modified":false}))}
 let restore=catalog_snapshot(data,true)?;let fresh=plan(data,p)?;if fresh!=pre{return Err(stale())}
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let id=pre["task_id"].as_str().ok_or_else(stale)?;let (d,_)=space_analysis::protection_context(&tx,id,expected)?;if d!=pre["deployment"]{return Err(stale())}exact_changes(&tx,&pre)?;
 let exact:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,expected],|r|r.get(0))?;if !exact{return Err(stale())}
 let mut recorded=vec![];
 for item in pre["changes"].as_array().ok_or_else(stale)?{
  let mut after=item["after"].clone();let before=item["before"].clone();
  if before.is_null(){after["id"]=json!(scan_jobs::fresh_id()?);insert(&tx,&after)?;}else{update(&tx,&after)?;}
  recorded.push(json!({"before":before,"after":after}));
 }
 let next=bump(&tx,expected)?;let batch=scan_jobs::fresh_id()?;
 let undo=json!({"operation":FORMAT,"deployment":d,"inventory_digest":pre["inventory_digest"],"restore_point_id":restore,"changes":recorded,"physical_groups":pre["physical_groups"]});
 tx.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,expected,next,undo.to_string()])?;
 tx.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'space.protection_apply',?,1,'completed',?,datetime('now'),datetime('now'))",params![scan_jobs::fresh_id()?,restore,json!({"batch_id":batch,"changed_path_rows":recorded.len(),"files_modified":false,"preview_digest":pre["digest"],"undo_digest":hash(&undo)}).to_string()])?;
 tx.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"changed_path_rows":recorded.len(),"restore_point_id":restore,"files_modified":false,"catalog_backup_only":true}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["batch_id","expected_revision","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认只撤回本批个人成果保护记录"))}
 let id=key(&p["batch_id"])?;let expected=p["expected_revision"].as_i64().filter(|v|*v>0&&*v<i64::MAX).ok_or_else(bad)?;
 let _guard=crate::metadata_guard::acquire(data)?;
 let c=connection(data,false)?;if rev(&c)?!=expected||space_analysis::busy(&c)?{return Err(stale())}
 let raw:String=c.query_row("SELECT undo_payload_json FROM review_batches WHERE id=? AND after_global_revision=? AND is_undone=0 AND length(CAST(undo_payload_json AS BLOB))<=1048576",params![id,expected],|r|r.get(0)).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if v["operation"]!=FORMAT{return Err(stale())}
 let proof:Vec<String>={let mut q=c.prepare("SELECT detail_json FROM operation_journal WHERE operation_type='space.protection_apply' AND status='completed' AND restore_point_id=? AND json_extract(detail_json,'$.batch_id')=? LIMIT 2")?;let rows=q.query_map(params![v["restore_point_id"].as_str(),id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;rows};
 if proof.len()!=1||serde_json::from_str::<Value>(&proof[0]).ok().is_none_or(|x|x["undo_digest"]!=hash(&v)){return Err(stale())}
 let d=&v["deployment"];let did=d["id"].as_str().ok_or_else(stale)?;if space_analysis::dep(&c,did)?!=*d{return Err(stale())}drop(c);
 // Refuse withdrawal if the complete physical scope changed. The old
 // protection remains and new objects remain unknown, not silently unprotected.
 if inventory(data,d)?["inventory_digest"]!=v["inventory_digest"]{return Err(stale())}
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if rev(&tx)?!=expected||space_analysis::dep(&tx,did)?!=*d||space_analysis::busy(&tx)?{return Err(stale())}
 let current:String=tx.query_row("SELECT undo_payload_json FROM review_batches WHERE id=? AND after_global_revision=? AND is_undone=0",params![id,expected],|r|r.get(0)).optional()?.ok_or_else(stale)?;if current!=raw{return Err(stale())}
 let latest=tx.query_row("SELECT detail_json FROM operation_journal WHERE operation_type='space.protection_apply' AND status='completed' AND restore_point_id=? AND json_extract(detail_json,'$.batch_id')=?",params![v["restore_point_id"].as_str(),id],|r|r.get::<_,String>(0)).optional()?.ok_or_else(stale)?;
 if latest!=proof[0]{return Err(stale())}
 let changes=v["changes"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_ALIAS).ok_or_else(stale)?;
 let mut seen=BTreeSet::new();
 for x in changes{
  let after=&x["after"];let rid=key(&after["id"])?;if !seen.insert(rid)||after["deployment_id"]!=did||after["category"]!="user_output"||after["is_user_protected"]!=1||row_id(&tx,rid)?.as_ref()!=Some(after){return Err(stale())}
  let before=&x["before"];
  if before.is_null(){if tx.execute("DELETE FROM deployment_files WHERE id=?",[rid])?!=1{return Err(stale())}}
  else{
   if ["id","deployment_id","volume_id","file_index","relative_path"].iter().any(|k|before[*k]!=after[*k]){return Err(stale())}update(&tx,before)?;
  }
 }
 if tx.execute("UPDATE review_batches SET is_undone=1 WHERE id=? AND is_undone=0",[id])?!=1{return Err(stale())}
 let next=bump(&tx,expected)?;
 tx.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'space.protection_undo',1,'completed',?,datetime('now'),datetime('now'))",params![scan_jobs::fresh_id()?,json!({"batch_id":id,"restored_rows":changes.len(),"files_modified":false}).to_string()])?;
 tx.commit()?;Ok(json!({"undone_batch":id,"global_revision":next,"restored_rows":changes.len(),"files_modified":false,"unconfirmed_files_remain_unknown":true}))
}

/// Persistent history accessible after reopening the application. It is
/// historical metadata only; eligibility is not a physical proof.
pub fn history(data:&Path,p:&Value)->R<Value>{
 scan_jobs::object(p,&["deployment_id"])?;let did=key(&p["deployment_id"])?;
 let c=connection(data,false)?;let current=rev(&c)?;
 // Old row may be archived/offline; no disk probe just to view history.
 let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM deployments WHERE id=?)",[did],|r|r.get(0))?;if !exists{return Err(err("ERR_NOT_FOUND","登记位置不存在"))}
 let mut q=c.prepare("SELECT id,after_global_revision,is_undone,created_at,undo_payload_json FROM review_batches WHERE json_extract(undo_payload_json,'$.operation')=? AND json_extract(undo_payload_json,'$.deployment.id')=? ORDER BY created_at DESC,id DESC LIMIT 21")?;
 let rows=q.query_map(params![FORMAT,did],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,bool>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut items=vec![];let mut used=0usize;
 for (id,revision,undone,created,raw) in rows.iter().take(20){
  used=used.saturating_add(raw.len());if used>4*1024*1024{return Err(budget())}
  let v:Value=serde_json::from_str(raw).map_err(|_|stale())?;let groups=v["physical_groups"].as_array().ok_or_else(stale)?;
  let mut paths=vec![];for g in groups{for path in g["paths"].as_array().ok_or_else(stale)?{if paths.len()<5{paths.push(path.clone());}}}
  items.push(json!({"batch_id":id,"after_revision":revision,"undone":undone,"created_at":created,"changed_path_rows":v["changes"].as_array().map(Vec::len),"example_paths":paths,"can_attempt_undo":!*undone&&*revision==current,"physical_identity_not_rechecked":true}));
 }
 Ok(json!({"items":items,"more":rows.len()>20,"global_revision":current,"historical_only":true}))
}

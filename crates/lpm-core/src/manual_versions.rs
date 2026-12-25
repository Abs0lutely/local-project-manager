//! V118: explicit human grouping of 2..8 observed sibling version directories.
//! The weak PE claim is never sufficient by itself; no automatic selection,
//! ownership, launch, or physical merge. Existing ledger entries are immutable.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
use pandian_native_catalog_bridge::observation_witness as witness;
const FORMAT:&str="manual_pe_versions_v118";
fn bad()->CoreError{err("ERR_VALIDATION","只支持明确选择的2至8个不同版本位置及入口；不能重叠或代选")}
fn stale()->CoreError{err("ERR_STALE_REVISION","扫描、物理身份或台账变化；保留原记录，请重新核对")}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|bad())?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn tok(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn label(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=256&&s.trim()==*s&&!s.chars().any(char::is_control)).ok_or_else(bad)}
fn rel(p:&str)->bool{p.len()<=2048&&pandian_native_catalog_bridge::relation_evidence::relation_path(p)}
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|x|x.0)}
fn leaf(p:&str)->&str{p.rsplit('/').next().unwrap_or(p)}
fn norm(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn inside(a:&str,b:&str)->bool{let(a,b)=(norm(a),norm(b));a==b||a.strip_prefix(b.trim_end_matches('/')).is_some_and(|s|s.starts_with('/'))}
fn overlap(a:&str,b:&str)->bool{inside(a,b)||inside(b,a)}
fn version(s:&str)->Option<[u16;4]>{let mut v=[0;4];for(i,k)in s.split('.').enumerate(){if i>=4||k.is_empty()||!k.bytes().all(|b|b.is_ascii_digit()){return None}v[i]=k.parse().ok()?;}Some(v)}
fn full(root:&str,sub:&str)->R<String>{if sub=="."{return Ok(root.to_owned())}Path::new(root).join(sub).to_str().map(|p|p.replace('\\',"/")).ok_or_else(bad)}
fn ident(v:&Value,vol:&str)->bool{v["volume_id"]==vol&&v["file_id"].as_str().is_some_and(|f|witness::physical(vol,f))}
fn read_json(raw:Option<String>)->R<Value>{serde_json::from_str(&raw.ok_or_else(stale)?).map_err(|_|stale())}
fn check_shape(p:&Value,apply:bool)->R<()>{
 let keys=["root_id","session_id","expected_revision","display_name","entry_paths","preferred_path"];
 if p.as_object().is_none_or(|x|x.len()!=keys.len()+if apply{2}else{0}||x.keys().any(|k|!keys.contains(&k.as_str())&&!(apply&&["digest","confirm"].contains(&k.as_str())))){return Err(bad())}Ok(())
}
fn same_witness(w:&Value,p:&str,k:&str,id:&Value,vol:&str)->R<()>{
 if !ident(id,vol){return Err(stale())}let nonce=w["nonce"].as_str().filter(|n|witness::fixed_hex(n,32)).ok_or_else(stale)?;
 let (pr,ir)=(witness::path_ref(nonce,p),witness::physical_ref(nonce,vol,id["file_id"].as_str().unwrap()));
 let mut matches=w["rows"].as_array().filter(|a|a.len()<=witness::MAX_ITEMS).ok_or_else(stale)?.iter().filter(|r|r[1]==pr);
 if !matches.next().is_some_and(|r|r[2]==ir&&r[3]==k)||matches.next().is_some(){return Err(stale())}Ok(())
}
fn plan(data:&Path,c:&Connection,p:&Value,apply:bool)->R<Value>{
 check_shape(p,apply)?;let revision=rev(c)?;if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{return Err(stale())}
 let(rid,sid,name)=(tok(&p["root_id"])?,tok(&p["session_id"])?,label(&p["display_name"])?);
 let items=p["entry_paths"].as_array().filter(|v|(2..=8).contains(&v.len())).ok_or_else(bad)?;
 let paths=items.iter().map(|v|v.as_str().filter(|p|rel(p)&&p.to_ascii_lowercase().ends_with(".exe")&&parent(p)!=".").ok_or_else(bad)).collect::<R<BTreeSet<_>>>()?;
 if paths.len()!=items.len(){return Err(bad())}
 let pref=p["preferred_path"].as_str();if !p["preferred_path"].is_null()&&!pref.is_some_and(|x|paths.contains(x)){return Err(bad())}
 let (root,vol,baseline,enabled,ex):(String,String,Option<String>,bool,String)=c.query_row("SELECT path,volume_id,last_baseline_scan_id,is_enabled,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|q|Ok((q.get(0)?,q.get(1)?,q.get(2)?,q.get(3)?,q.get(4)?))).optional()?.ok_or_else(stale)?;
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage q WHERE q.root_id=? AND q.scan_id=s.id) ORDER BY s.rowid DESC LIMIT 1",[rid],|q|q.get(0)).optional()?;
 if !enabled||baseline.as_deref()!=Some(sid)||latest.as_deref()!=Some(sid)||ex!="[]"||!Path::new(&root).is_absolute(){return Err(stale())}
 let (raw_w,raw_pe,raw_manual,advanced):(Option<String>,Option<String>,Option<String>,bool)=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.observation_witness_v53') AS BLOB))<=4202496 THEN json_extract(summary_json,'$.observation_witness_v53') END,CASE WHEN length(CAST(json_extract(summary_json,'$.scoped_pe_v117') AS BLOB))<=1048576 THEN json_extract(summary_json,'$.scoped_pe_v117') END,CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END,json_extract(summary_json,'$.baseline_advanced')=1 FROM scan_sessions WHERE id=? AND status='completed'",[sid],|q|Ok((q.get(0)?,q.get(1)?,q.get(2)?,q.get(3)?))).optional()?.ok_or_else(stale)?;
 let(w,pe,manual)=(read_json(raw_w)?,read_json(raw_pe)?,read_json(raw_manual)?);
 if !advanced||w["state"]!="complete"||w["physical_coverage_complete"]!=true||manual["state"]!="complete"||!matches!(pe["state"].as_str(),Some("attempted"|"limited")){return Err(stale())}
 let old=c.prepare("SELECT canonical_path,volume_id,root_dir_file_id FROM deployments LIMIT 4097")?.query_map([],|q|Ok((q.get::<_,Option<String>>(0)?,q.get::<_,Option<String>>(1)?,q.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let entry_old=c.prepare("SELECT e.program_path,d.volume_id,e.target_file_id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id LIMIT 8193")?.query_map([],|q|Ok((q.get::<_,String>(0)?,q.get::<_,Option<String>>(1)?,q.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let pins=c.prepare("SELECT scope_value,json_extract(payload_json,'$.path') FROM user_overrides LIMIT 4097")?.query_map([],|q|Ok((q.get::<_,String>(0)?,q.get::<_,Option<String>>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if old.len()>4096||entry_old.len()>8192||pins.len()>4096{return Err(stale())}
 let pe_rows=pe["items"].as_array().filter(|v|v.len()<=128).ok_or_else(stale)?;
 let manual_rows=manual["items"].as_array().filter(|v|v.len()<=4096).ok_or_else(stale)?;
 let mut expected=BTreeMap::new();let mut seen_dirs=BTreeSet::new();let mut seen_dir_ids=BTreeSet::new();let mut seen_files=BTreeSet::new();let mut versions=BTreeSet::new();let mut rows=vec![];let mut family=None;let mut parent_dir=None;
 for path in &paths{
  let mut rs=pe_rows.iter().filter(|r|r["path"]==**path);let m=rs.next().ok_or_else(stale)?;if rs.next().is_some(){return Err(stale())}
  let f=(label(&m["product"])?,label(&m["publisher"])?,leaf(path).to_ascii_lowercase());if family.as_ref().is_some_and(|v|*v!=f){return Err(bad())}family=Some(f);
  let d=parent(path);let container=parent(d);if parent_dir.is_some_and(|x|x!=container){return Err(bad())}parent_dir=Some(container);
  let ver=version(label(&m["version"])?).ok_or_else(bad)?;
  if version(leaf(d))!=Some(ver)||!versions.insert(ver)||!seen_dirs.insert(norm(d)){return Err(bad())}
  let mut mm=manual_rows.iter().filter(|r|r["path"]==**path);let hit=mm.next().ok_or_else(stale)?;if mm.next().is_some()||hit["identity"]!=m["identity"]{return Err(stale())}
  let file=full(&root,path)?;let dp=full(&root,d)?;
  if overlap(&dp,data.to_str().ok_or_else(bad)?){return Err(bad())}
  let stamp=pandian_scanner::observe_regular_metadata_stamp(Path::new(&file)).ok_or_else(stale)?;
  if stamp["identity"]!=m["identity"]||!ident(&stamp["identity"],&vol)||!seen_files.insert(stamp["identity"]["file_id"].as_str().unwrap().to_owned()){return Err(stale())}
  same_witness(&w,path,"file",&stamp["identity"],&vol)?;
  expected.insert((*path).to_owned(),json!({"path":path,"kind":"file","identity":stamp["identity"],"size_bytes":stamp["size"]}));
  let mut ancestor=d;loop{
   let abs=full(&root,ancestor)?;let id=pandian_scanner::observe_item_identity(Path::new(&abs)).ok_or_else(stale)?;
   same_witness(&w,ancestor,"directory",&id,&vol)?;
   expected.insert(ancestor.to_owned(),json!({"path":ancestor,"kind":"directory","identity":id}));
   if ancestor=="."{break}ancestor=parent(ancestor);
  }
  let di=&expected[d]["identity"];let fid=di["file_id"].as_str().ok_or_else(stale)?;let efid=stamp["identity"]["file_id"].as_str().ok_or_else(stale)?;if !seen_dir_ids.insert(fid.to_owned()){return Err(stale())}
  if old.iter().any(|(p,v,f)|p.as_ref().is_some_and(|p|overlap(p,&dp))||v.as_deref()==Some(&vol)&&f.as_deref()==Some(fid))||
     entry_old.iter().any(|(p,v,f)|inside(p,&dp)||v.as_deref()==Some(&vol)&&f.as_deref()==Some(efid))||
     pins.iter().any(|(key,p)|*key==format!("{vol}:{fid}")||*key==format!("{vol}:{efid}")||p.as_ref().is_some_and(|p|overlap(p,&dp))){return Err(stale())}
  rows.push(json!({"directory":d,"directory_absolute":dp,"directory_identity":di,"entry_path":path,"entry_absolute":file,"entry_stamp":stamp,"metadata":m,"preferred":pref==Some(*path)}));
 }
 // Re-read only the picked, already witnessed EXEs. No system sources.
 let observed=json!({"run":{"status":"completed"},"observations":expected.values().collect::<Vec<_>>()});
 let fresh=pandian_scanner::scoped_pe::collect(Path::new(&root),&observed,&vol,&paths);
 if fresh["items"].as_array().is_none_or(|a|a.len()!=rows.len()||rows.iter().any(|r|!a.iter().any(|x|*x==r["metadata"]))){return Err(stale())}
 if rows.iter().any(|r|pandian_scanner::observe_regular_metadata_stamp(Path::new(r["entry_absolute"].as_str().unwrap())).as_ref()!=Some(&r["entry_stamp"])){return Err(stale())}
 Ok(json!({"format":FORMAT,"revision":revision,"root_id":rid,"session_id":sid,"display_name":name,"locations":rows,"physical_files_merged":false,"publisher_authenticated":false,"launch_locked":true,"new_assets":1,"disk_mutation":false}))
}
fn digest(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let v=plan(data,&t,p,false)?;
 let d=digest(&v);Ok(json!({"digest":d,"expected_revision":v["revision"],"display_name":v["display_name"],"locations":v["locations"].as_array().unwrap().iter().map(|r|json!({"directory":r["directory"],"entry_path":r["entry_path"],"product":r["metadata"]["product"],"publisher":r["metadata"]["publisher"],"version":r["metadata"]["version"],"preferred":r["preferred"],"launch_locked":true})).collect::<Vec<_>>(),"new_assets":1,"deployment_count":v["locations"].as_array().unwrap().len(),"physical_files_merged":false,"publisher_authenticated":false,"disk_mutation":false}))
}
fn rows_state(c:&Connection,aid:&str)->R<Value>{
 let a:String=c.query_row("SELECT json_object('name',display_name,'revision',revision,'kind',kind,'description',description,'quick_note',quick_note,'tags',tags_json,'archived',archive_status,'pinned',is_pinned,'favorite',is_favorite,'purpose',primary_purpose,'purpose_source',purpose_source,'icon',icon_attachment_id) FROM assets WHERE id=?",[aid],|r|r.get(0))?;
 let mut q=c.prepare("SELECT json_object('id',d.id,'revision',d.revision,'label',d.label,'canonical',d.canonical_path,'root',d.root_path,'vol',d.volume_id,'file',d.root_dir_file_id,'source',d.source_origin_json,'version',d.version,'publisher',d.publisher,'preferred',d.is_preferred,'health',d.health_status,'archived',d.is_archived,'delivery',d.delivery_form,'repack_author',d.repack_author,'verified',d.last_verified_run_at,'last_seen',d.last_seen_scan_id,'entry',e.id,'entry_review',e.requires_review,'role',e.role,'kind',e.kind,'entry_preferred',e.is_preferred,'entry_name',e.name,'program',e.program_path,'entry_file',e.target_file_id,'args',e.args_json,'working',e.working_dir,'env',e.env_id,'envs',e.env_vars_json,'secrets',e.env_secret_keys_json,'expected_port',e.expected_port,'pre_hook',e.pre_launch_hook,'post_hook',e.post_launch_hook,'probe',e.readiness_probe_json,'exit_policy',e.exit_policy,'entry_created_by',e.created_by,'entry_updated',e.updated_at) FROM deployments d LEFT JOIN entrypoints e ON e.deployment_id=d.id WHERE d.asset_id=? ORDER BY d.id,e.id LIMIT 65")?;
 let rows=q.query_map([aid],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>64{return Err(stale())}Ok(json!([a,rows]))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","须明确确认将所选版本登记为同一软件"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let pre=plan(data,&t,p,true)?;if p["digest"]!=digest(&pre){return Err(stale())}drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let v=plan(data,&t,p,true)?;if p["digest"]!=digest(&v){return Err(stale())}
 let old=v["revision"].as_i64().ok_or_else(stale)?;let new=old.checked_add(1).ok_or_else(stale)?;
 let restore_ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,old],|r|r.get(0))?;if !restore_ok{return Err(stale())}
 let aid=uid()?;let batch=uid()?;t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,'app',datetime('now'),datetime('now'))",params![aid,format!("app-{aid}"),v["display_name"].as_str()])?;
 for r in v["locations"].as_array().ok_or_else(stale)?{
  let d=uid()?;let version=r["metadata"]["version"].as_str().ok_or_else(stale)?;let dir=r["directory_absolute"].as_str().ok_or_else(stale)?;
  let origin=json!({"source":FORMAT,"root_id":v["root_id"],"session_id":v["session_id"],"explicit_user_confirmed_group":true,"publisher_authenticated":false,"metadata":r["metadata"],"selected_entry":r["entry_path"]});
  t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,version,publisher,source_origin_json,is_preferred,last_seen_scan_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'unknown',?,?,?,?,?,datetime('now'),datetime('now'))",params![d,aid,format!("{version} · {}",leaf(dir)),dir,dir,r["directory_identity"]["volume_id"].as_str(),r["directory_identity"]["file_id"].as_str(),version,r["metadata"]["publisher"].as_str(),origin.to_string(),r["preferred"]==true,v["session_id"].as_str()])?;
  t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,is_preferred,target_file_id,created_by,created_at,updated_at) VALUES(?,?,?,'primary','executable',?,1,0,?,'user',datetime('now'),datetime('now'))",params![uid()?,d,leaf(r["entry_path"].as_str().unwrap()),r["entry_absolute"].as_str(),r["entry_stamp"]["identity"]["file_id"].as_str()])?;
 }
 let state=rows_state(&t,&aid)?;let undo=json!({"operation":FORMAT,"asset_id":aid,"state":state});
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,old,new,undo.to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[new])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'product.manual_versions_confirm',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"asset_id":aid,"global_revision":new,"new_assets":1,"deployment_count":v["locations"].as_array().unwrap().len(),"disk_mutation":false,"restore_point_id":restore,"launch_locked":true}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","须确认只撤回登记记录"))}
 let batch=tok(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let revision=rev(&t)?;
 if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;let aid=tok(&v["asset_id"])?;
 if after!=revision||undone||v["operation"]!=FORMAT||rows_state(&t,aid)?!=v["state"]{return Err(stale())}
 let linked:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id=?1 OR target_asset_id=?1) OR EXISTS(SELECT 1 FROM discovery_candidates WHERE target_asset_id=?1)",[aid],|r|r.get(0))?;
 if linked||t.execute("DELETE FROM assets WHERE id=? AND revision=1",[aid])?!=1{return Err(stale())}
 let next=revision.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"undone_batch":batch,"global_revision":next,"disk_mutation":false}))
}

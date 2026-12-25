//! V102 personal relationship advice. Only a V101 saved draft and an explicit
//! activation receipt can be used. No executable rule, owner edge, candidate
//! classification, asset registration or runtime changes are performed here.
use super::*;
use super::personal_drafts::{self as draft,bad,unavailable,tok,hex,exact,id as valid_identity,rel,relative,parsed,rev_request,root,suggestion,manifest,stable_ref,lock_map};
use std::collections::{BTreeMap,BTreeSet};
use pandian_native_catalog_bridge::active_set;
const FORMAT:&str="personal_component_advice_v102";
const JOURNAL_MAX:usize=512*1024;
const MAX_ROWS:usize=4096;
const MAX_MATCHES:usize=64;
pub(crate) struct Active {pub id:String,pub manifest:Value,pub approval:Value,pub receipt:Value}
fn valid_binding(m:&Value,b:&Value)->bool{
 if !exact(b,&["batch_id","after_revision","batch_sha256","relation_id","receipt_ref","parent_ref","child_ref"])||
 !["batch_id","relation_id"].iter().all(|k|b[*k].as_str().is_some_and(tok))||
 !["batch_sha256","receipt_ref","parent_ref","child_ref"].iter().all(|k|b[*k].as_str().is_some_and(hex))||
 !b["after_revision"].as_i64().is_some_and(|v|v>0){return false}
 m["source"]["sample_refs"].as_array().is_some_and(|a|a.iter().any(|v|v["receipt_ref"]==b["receipt_ref"]&&v["parent_ref"]==b["parent_ref"]&&v["child_ref"]==b["child_ref"]))
}
fn valid_approval(c:&Connection,a:&Value,m:&Value)->R<()>{
 if !exact(a,&["format","draft_id","manifest_sha256","enabled","expected_revision","new_revision","preview_digest","root_id","source_session_id","root_identity","bindings","initial_witnesses","previous_active_sha256","after_active"])||
 !matches!(a["format"].as_str(),Some(active_set::PERSONAL_OLD|active_set::PERSONAL_NEW))||!a["draft_id"].as_str().is_some_and(tok)||a["manifest_sha256"]!=digest(m)||!a["enabled"].is_boolean()||
 !a["preview_digest"].as_str().is_some_and(hex)||a["expected_revision"].as_i64().is_none_or(|r|r<1)||a["expected_revision"].as_i64().and_then(|r|r.checked_add(1))!=a["new_revision"].as_i64()||
 a["new_revision"].as_i64().is_none_or(|r|r>rev(c).unwrap_or(0))||a["root_id"]!=m["source"]["root_id"]||a["source_session_id"]!=m["source"]["session_id"]||a["root_identity"]!=m["source"]["root_identity"]{return Err(unavailable())}
 if a["enabled"]==false{
  if !a["after_active"].is_null()||a["bindings"]!=json!([])||a["initial_witnesses"]!=json!([])||!a["previous_active_sha256"].as_str().is_some_and(hex){return Err(unavailable())}
  return Ok(())
 }
 if a["after_active"]!=a["draft_id"]||!a["previous_active_sha256"].is_null(){return Err(unavailable())}
 let bindings=a["bindings"].as_array().filter(|v|(2..=8).contains(&v.len())&&Some(v.len())==m["source"]["sample_refs"].as_array().map(Vec::len)).ok_or_else(unavailable)?;
 let mut refs=BTreeSet::new();let mut batches=BTreeSet::new();let mut rels=BTreeSet::new();
 for b in bindings{
  if !valid_binding(m,b)||!refs.insert(strv(b,"receipt_ref")?)||!batches.insert(strv(b,"batch_id")?)||!rels.insert(strv(b,"relation_id")?)||b["after_revision"].as_i64()>a["expected_revision"].as_i64(){return Err(unavailable())}
 }
 let ws=a["initial_witnesses"].as_array().filter(|a|(2..=MAX_MATCHES).contains(&a.len())).ok_or_else(unavailable)?;
 let mut paths=BTreeSet::new();let mut confirmed=0;
 for w in ws{
  if !exact(w,&["parent_path","child_path","parent_ref","child_ref","state","entry_refs"])||
   !w["parent_path"].as_str().is_some_and(rel)||!w["child_path"].as_str().is_some_and(|x|rel(x)&&x!=".")||
   !w["parent_ref"].as_str().is_some_and(hex)||!w["child_ref"].as_str().is_some_and(hex)||
   !matches!(w["state"].as_str(),Some("confirmed"|"proposed_unknown"|"existing_lock"|"conflict"|"different_structure"))||
   !paths.insert(strv(w,"child_path")?){return Err(unavailable())}
  let pr=strv(w,"parent_path")?;let expected=if pr=="."{strv(&m["condition"],"exact_relative_component_path")?.into()}else{format!("{pr}/{}",strv(&m["condition"],"exact_relative_component_path")?)};
  if w["child_path"]!=expected{return Err(unavailable())}
  let entries=w["entry_refs"].as_array().filter(|a|a.len()<=4).ok_or_else(unavailable)?;
  let mut paths=BTreeSet::new();
  for e in entries{
   if !exact(e,&["path","physical_ref"])||!e["path"].as_str().is_some_and(|x|rel(x)&&x!=".")||!e["physical_ref"].as_str().is_some_and(hex)||!paths.insert(strv(e,"path")?){return Err(unavailable())}
   let allowed=m["condition"]["parent_entry_structure"].as_array().ok_or_else(unavailable)?.iter().filter_map(|x|x.as_array().and_then(|a|a.get(1)).and_then(Value::as_str)).any(|p|{let q=if pr=="."{p.to_owned()}else{format!("{pr}/{p}")};e["path"]==q});
   if !allowed{return Err(unavailable())}
  }
  if matches!(w["state"].as_str(),Some("confirmed"|"proposed_unknown"))&&Some(entries.len())!=m["condition"]["parent_entry_structure"].as_array().map(Vec::len){return Err(unavailable())}
  if w["state"]=="confirmed"{
   confirmed+=1;if !bindings.iter().any(|b|b["parent_ref"]==w["parent_ref"]&&b["child_ref"]==w["child_ref"]){return Err(unavailable())}
  }
 }
 if confirmed!=bindings.len(){return Err(unavailable())}
 Ok(())
}
// Rule snapshot calls this without filesystem access. The latest valid
// toggle and actual enabled bit must agree; absent/tampered approval is not
// a usable active rule. A disabled latest approval stays historically visible.
pub(crate) fn active_from_set(c:&Connection,state:&active_set::State)->R<Vec<Active>>{
 let mut out=vec![];
 for receipt in state.personal_receipts(){
  let id=strv(&receipt,"id")?;let a=&state.personal.get(id).ok_or_else(unavailable)?["approval"];
  let(m,withdrawn,enabled)=draft::load_base(c,id)?;
  if withdrawn||!enabled||receipt["manifest_sha256"]!=digest(&m)||receipt["activation_sha256"]!=digest(a){return Err(unavailable())}
  valid_approval(c,a,&m)?;out.push(Active{id:id.into(),manifest:m,approval:a.clone(),receipt});
 }
 Ok(out)
}
pub(crate) fn active(c:&Connection)->R<Vec<Active>>{let s=active_set::checked(c,None).map_err(|_|unavailable())?;active_from_set(c,&s)}
pub(crate) fn active_receipt(c:&Connection)->R<Value>{Ok(json!(active(c)?.iter().map(|x|&x.receipt).collect::<Vec<_>>()))}
pub(crate) fn active_receipt_from_set(c:&Connection,s:&active_set::State)->R<Value>{Ok(json!(active_from_set(c,s)?.iter().map(|x|&x.receipt).collect::<Vec<_>>()))}
fn bindings(c:&Connection,m:&Value)->R<Vec<Value>>{
 let rid=strv(&m["source"],"root_id")?;let sid=strv(&m["source"],"session_id")?;
 let expected=m["source"]["sample_refs"].as_array().ok_or_else(unavailable)?;
 let mut q=c.prepare("SELECT id,after_global_revision,is_undone,CASE WHEN length(CAST(undo_payload_json AS BLOB))<=262144 THEN undo_payload_json END FROM review_batches ORDER BY after_global_revision DESC,id LIMIT 512")?;
 let mut out=BTreeMap::<String,Value>::new();let mut bytes=0usize;
 for row in q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,bool>(2)?,r.get::<_,Option<String>>(3)?)))?{
  let (bid,after,undone,raw)=row?;let raw=raw.ok_or_else(unavailable)?;
  bytes=bytes.saturating_add(raw.len());if bytes>16*1024*1024{return Err(unavailable())}
  let v:Value=serde_json::from_str(&raw).map_err(|_|unavailable())?;
  if v["operation"]!="component_relation_v76"||v["action"]!="mark_bundled"||undone{continue}
  let receipt_ref=stable_ref(rid,sid,&v["relation"]);
  let Some(sample)=expected.iter().find(|s|s["receipt_ref"]==receipt_ref)else{continue};
  let v=parsed(&raw)?;let e=learning::history_shape(&v)?;
  if e["scope"]["root_id"]!=rid||e["scope"]["root_identity"]!=m["source"]["root_identity"]||relation(c,strv(&v["relation"],"id")?)?!=v["relation"]||
   stable_ref(rid,sid,&e["parent"]["identity"])!=sample["parent_ref"]||stable_ref(rid,sid,&e["scope"]["identity"])!=sample["child_ref"]{return Err(unavailable())}
  let b=json!({"batch_id":bid,"after_revision":after,"batch_sha256":digest(&v),"relation_id":v["relation"]["id"],"receipt_ref":receipt_ref,"parent_ref":sample["parent_ref"],"child_ref":sample["child_ref"]});
  if out.insert(receipt_ref,b).is_some(){return Err(unavailable())}
 }
 if out.len()!=expected.len(){return Err(unavailable())}
 Ok(expected.iter().map(|x|out.remove(x["receipt_ref"].as_str().unwrap_or("")).ok_or_else(unavailable)).collect::<R<Vec<_>>>()?)
}
fn toggle_plan(data:&Path,c:&Connection,p:&Value)->R<(Value,Value)>{
 // rev_request already includes this guard; give both enable and disable a clear busy reason.
 if no_scan(c).is_err(){return Err(err("ERR_STALE_REVISION","正在扫描或等待扫描，请先完成或取消任务，再启停个人建议"))}
 let r=rev_request(p,c)?;let aid=strv(p,"id")?;
 let on=p["enabled"].as_bool().ok_or_else(bad)?;
 let(m,withdrawn,enabled)=draft::load_base(c,aid)?;
 if withdrawn||enabled==on||p["root_id"]!=m["source"]["root_id"]||p["session_id"]!=m["source"]["session_id"]{return Err(unavailable())}
 let set=active_set::checked(c,None).map_err(|_|unavailable())?;
 let previous=active_from_set(c,&set)?;
 let source=&m["source"];let rid=strv(source,"root_id")?;let sid=strv(source,"session_id")?;
 let (sim,bind,ws,old_sha)=if on{
  if previous.len()>=4{return Err(err("ERR_VALIDATION","最多同时启用4条个人配套待审建议"))}
  let _=rule_config::snapshot(c)?;
  let s=suggestion(data,c,rid,sid,r)?;
  let(path,identity)=root(c,rid,sid)?;
  if manifest(rid,sid,&identity,&s)?!=m{return Err(unavailable())}
  let sim=draft::simulation(data,c,&m,&s,&path)?;if sim["can_save_disabled"]!=true{return Err(unavailable())}
  let bindings=bindings(c,&m)?;
  let raw:String=c.query_row("SELECT json_extract(summary_json,'$.manual_observations_v52') FROM scan_sessions WHERE id=?",[sid],|q|q.get(0))?;
  let obs:Value=serde_json::from_str(&raw).map_err(|_|unavailable())?;
  let files=manual_map(&obs,&identity)?;
  let mut ws=vec![];
  for w in sim["items"].as_array().ok_or_else(unavailable)?{
   let pr=strv(w,"parent_path")?;
   let refs=if matches!(w["state"].as_str(),Some("confirmed"|"proposed_unknown")){entry_refs(&m,pr,&files,rid,sid)?}else{vec![]};
   ws.push(json!({"parent_path":w["parent_path"],"child_path":w["child_path"],"parent_ref":w["parent_ref"],"child_ref":w["child_ref"],"state":w["state"],"entry_refs":refs}));
  }
  (sim,json!(bindings),json!(ws),Value::Null)
 }else{
  let a=previous.into_iter().find(|a|a.id==aid).ok_or_else(unavailable)?;
  (Value::Null,json!([]),json!([]),json!(digest(&a.approval)))
 };
 let next=r.checked_add(1).ok_or_else(unavailable)?;
 let mut approval=json!({"format":active_set::PERSONAL_NEW,"draft_id":aid,"manifest_sha256":digest(&m),"enabled":on,"expected_revision":r,"new_revision":next,"root_id":rid,"source_session_id":sid,"root_identity":source["root_identity"],
 "bindings":bind,"initial_witnesses":ws,"previous_active_sha256":old_sha,"after_active":if on{json!(aid)}else{Value::Null}});
 let mut receipt=json!({"id":aid,"enabled":on,"expected_revision":r,"manifest_sha256":digest(&m),"scope":{"root_id":rid,"source_session_id":sid,"physical_root_ref":digest(&source["root_identity"])},"simulation":sim,
 "mode":"pending_relationship_advice_only","ordinary_single_root_only":true,"actual_t3_precedence_engine":false,"automatic_relation_write":false,"disk_mutation":false,"approval_ref":digest(&approval),"before_set":set.set(),"previous_set_sha256":set.marker});
 receipt["digest"]=json!(digest(&receipt));approval["preview_digest"]=receipt["digest"].clone();
 if approval.to_string().len()>JOURNAL_MAX{return Err(bad())}
 // Validity uses stored revision; temporarily use a revision check in the
 // apply transaction after bump. Here generated structure has already been
 // inspected by the manifest/binding/simulation gates.
 Ok((receipt,approval))
}
pub(crate) fn toggle_preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["id","root_id","session_id","expected_revision","enabled"])?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let (r,_)=toggle_plan(data,&t,p)?;Ok(r)
}
pub(crate) fn toggle(data:&Path,p:&Value)->R<Value>{
 keys(p,&["id","root_id","session_id","expected_revision","enabled","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先核对范围与影响，明确确认只启停待审归属建议"))}
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let (r,a)=toggle_plan(data,&t,p)?;
 if p["digest"]!=r["digest"]{return Err(unavailable())}
 let aid=strv(p,"id")?;let enabled=p["enabled"].as_bool().ok_or_else(bad)?;let next=rev(&t)?.checked_add(1).ok_or_else(unavailable)?;
 if t.execute("UPDATE recognition_rule_packs SET is_enabled=? WHERE id=? AND source_type='personal' AND is_enabled=?",params![enabled,aid,!enabled])?!=1{return Err(unavailable())}
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 active_set::append(&t,"rules.personal_advice_toggle",&uid()?,&uid()?,&a).map_err(|_|unavailable())?;
 let snapshot=rule_config::snapshot(&t)?.receipt;
 if enabled!=snapshot["personal_advice_v103"].as_array().is_some_and(|a|a.iter().any(|r|r["id"]==aid)){return Err(unavailable())}
 t.commit()?;Ok(json!({"id":aid,"is_enabled":enabled,"catalog_revision":next,"mode":"pending_relationship_advice_only","rule_snapshot":snapshot,"scanned":false,"automatic_relation_write":false}))
}

fn manual_map(obs:&Value,root_id:&Value)->R<BTreeMap<String,Value>>{
 if obs["state"]!="complete"||obs["withheld"]!=0{return Err(unavailable())}
 map_files(obs["items"].as_array().ok_or_else(unavailable)?,root_id)
}
fn map_files(rows:&[Value],root_id:&Value)->R<BTreeMap<String,Value>>{
 if rows.len()>MAX_ROWS{return Err(unavailable())}
 let mut files=BTreeMap::new();let mut bytes=0usize;
 for v in rows{
  bytes=bytes.saturating_add(v.to_string().len()+64);if bytes>1024*1024{return Err(unavailable())}
  let p=strv(v,"path")?;
  if !rel(p)||p=="."||!valid_identity(&v["identity"])||v["identity"]["volume_id"]!=root_id["volume_id"]||!v["decision_evidence_digest"].as_str().is_some_and(hex)||files.insert(p.into(),v.clone()).is_some(){return Err(unavailable())}
 }
 Ok(files)
}
fn entry_refs(m:&Value,pr:&str,files:&BTreeMap<String,Value>,rid:&str,sid:&str)->R<Vec<Value>>{
 let mut out=vec![];
 for e in m["condition"]["parent_entry_structure"].as_array().ok_or_else(unavailable)?{
  let path=e.as_array().and_then(|a|a.get(1)).and_then(Value::as_str).filter(|x|rel(x)&&*x!=".").ok_or_else(unavailable)?;
  let k=if pr=="."{path.into()}else{format!("{pr}/{path}")};
  let f=files.get(&k).ok_or_else(unavailable)?;
  out.push(json!({"path":k,"physical_ref":stable_ref(rid,sid,&f["identity"])}));
 }
 Ok(out)
}
fn history_receipt(c:&Connection,b:&Value,m:&Value,root_path:&str)->R<(Value,Value)>{
 if !valid_binding(m,b){return Err(unavailable())}
 let bid=strv(b,"batch_id")?;
 let (before,after,undone,raw):(i64,i64,bool,Option<String>)=c.query_row("SELECT before_global_revision,after_global_revision,is_undone,CASE WHEN length(CAST(undo_payload_json AS BLOB))<=262144 THEN undo_payload_json END FROM review_batches WHERE id=?",[bid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or_else(unavailable)?;
 let v=parsed(&raw.ok_or_else(unavailable)?)?;
 if undone||v["action"]!="mark_bundled"||b["after_revision"]!=after||before.checked_add(1)!=Some(after)||b["batch_sha256"]!=digest(&v)||v["relation"]["id"]!=b["relation_id"]{return Err(unavailable())}
 let e=learning::history_shape(&v)?;let s=&e["scope"];let p=&e["parent"];
 let rid=strv(&m["source"],"root_id")?;let sid=strv(&m["source"],"session_id")?;
 if s["root"]!=root_path||s["root_id"]!=rid||s["root_identity"]!=m["source"]["root_identity"]||stable_ref(rid,sid,&v["relation"])!=b["receipt_ref"]||
 stable_ref(rid,sid,&s["identity"])!=b["child_ref"]||stable_ref(rid,sid,&p["identity"])!=b["parent_ref"]||relation(c,strv(b,"relation_id")?)?!=v["relation"]{return Err(unavailable())}
 // Original completed explicit correction and its managed pre-change
 // snapshot must still agree. Merely being present in assets is not enough.
 let mut q=c.prepare("SELECT status,restore_point_id,CASE WHEN length(CAST(detail_json AS BLOB))<=16384 THEN detail_json END FROM operation_journal WHERE operation_type='assets.adjust_relation' AND json_extract(detail_json,'$.batch_id')=? LIMIT 2")?;
 let rows=q.query_map([bid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [(status,Some(restore),Some(raw))]=rows.as_slice()else{return Err(unavailable())};let j=parsed(raw)?;
 if status!="completed"||!exact(&j,&["batch_id","relation_id","disk_mutation"])||j["batch_id"]!=bid||j["relation_id"]!=b["relation_id"]||j["disk_mutation"]!=false{return Err(unavailable())}
 let ok:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=?1 AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?2)",params![restore,before],|r|r.get(0))?;if !ok{return Err(unavailable())}
 let parent=strv(p,"path")?;let child=strv(s,"file_path")?;
 let pr=relative(root_path,parent).ok_or_else(unavailable)?;let cr=relative(root_path,child).filter(|x|x!=".").ok_or_else(unavailable)?;
 let expected=if pr=="."{strv(&m["condition"],"exact_relative_component_path")?.to_owned()}else{format!("{pr}/{}",strv(&m["condition"],"exact_relative_component_path")?)};
 if cr!=expected||s["relative_path"]!=cr||!clean(parent)||!clean(child){return Err(unavailable())}
 let pa=strv(p,"asset_id")?;let pd=strv(p,"deployment_id")?;let ca=strv(&e,"child_asset_id")?;let cd=strv(&e,"child_deployment_id")?;
 let good:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM assets a JOIN deployments d ON d.asset_id=a.id WHERE a.id=?1 AND d.id=?2 AND a.kind='project' AND a.archive_status='active' AND d.is_archived=0 AND d.canonical_path=?3 AND d.root_path=?3 AND d.volume_id=?4 AND d.root_dir_file_id=?5) AND EXISTS(SELECT 1 FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints ep ON ep.deployment_id=d.id WHERE a.id=?6 AND d.id=?7 AND a.kind='cli_tool' AND a.archive_status='active' AND d.is_archived=0 AND d.canonical_path=?8 AND d.root_path=?8 AND d.volume_id=?9 AND d.root_dir_file_id=?10 AND d.delivery_form='single_file' AND json_extract(d.source_origin_json,'$.source')='explicit_component_v76' AND json_extract(d.source_origin_json,'$.file_identity.volume_id')=?9 AND json_extract(d.source_origin_json,'$.file_identity.file_id')=?10 AND json_extract(d.source_origin_json,'$.path')=?8 AND json_extract(d.source_origin_json,'$.runtime_verified')=0 AND ep.program_path=?8 AND ep.target_file_id=?10 AND ep.requires_review=1 AND ep.role='primary' AND ep.kind='executable' AND ep.created_by='user') AND (SELECT count(*) FROM deployments WHERE asset_id=?1)=1 AND (SELECT count(*) FROM deployments WHERE asset_id=?6)=1 AND (SELECT count(*) FROM entrypoints WHERE deployment_id=?7)=1 AND NOT EXISTS(SELECT 1 FROM asset_relations WHERE target_asset_id=?1 AND relation_type IN ('parent_child','bundled_component')) AND (SELECT count(*) FROM asset_relations WHERE source_asset_id=?6 OR target_asset_id=?6)=1",
 params![pa,pd,parent,strv(&p["identity"],"volume_id")?,strv(&p["identity"],"file_id")?,ca,cd,child,strv(&s["identity"],"volume_id")?,strv(&s["identity"],"file_id")?],|r|r.get(0))?;
 if !good{return Err(unavailable())}
 // Only known explicitly confirmed historical sample files are reopened for
 // the V76 bounded stamp/hash check. Never read candidate payload content.
 if pandian_scanner::observe_item_identity(Path::new(parent)).as_ref()!=Some(&p["identity"])||
 pandian_scanner::observe_component_stamp(Path::new(child)).as_ref()!=Some(&s["stamp"]){return Err(unavailable())}
 no_lock(c,child,&s["identity"],Some(ca))?;
 Ok((json!({"parent_path":pr,"child_path":cr,"parent_ref":b["parent_ref"],"child_ref":b["child_ref"],"receipt_ref":b["receipt_ref"]}),e))
}
fn live_samples(c:&Connection,a:&Active,path:&str,files:&BTreeMap<String,Value>)->R<Value>{
 let rid=strv(&a.manifest["source"],"root_id")?;let sid=strv(&a.manifest["source"],"session_id")?;
 let mut out=vec![];
 for b in a.approval["bindings"].as_array().ok_or_else(unavailable)?{
  let(s,e)=history_receipt(c,b,&a.manifest,path)?;let cr=strv(&s,"child_path")?;let pr=strv(&s,"parent_path")?;
  if files.get(cr).is_none_or(|f|f["identity"]!=e["scope"]["identity"]){return Err(unavailable())}
  let init=a.approval["initial_witnesses"].as_array().and_then(|x|x.iter().find(|w|w["parent_path"]==pr&&w["child_path"]==cr&&w["state"]=="confirmed")).ok_or_else(unavailable)?;
  let refs=entry_refs(&a.manifest,pr,files,rid,sid)?;
  if init["entry_refs"]!=json!(refs){return Err(unavailable())}
  for ent in refs{
   let k=strv(&ent,"path")?;let f=files.get(k).ok_or_else(unavailable)?;
   if pandian_scanner::observe_regular_identity(&Path::new(path).join(k)).as_ref()!=Some(&f["identity"]){return Err(unavailable())}
  }
  out.push(s)
 }
 if out.len()<2{return Err(unavailable())}
 Ok(json!({"samples":out}))
}
fn previous_files(c:&Connection,rid:&str,root_id:&Value)->R<BTreeMap<String,Value>>{
 let raw:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(s.summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(s.summary_json,'$.manual_observations_v52') END FROM scan_roots r JOIN scan_sessions s ON s.id=r.last_baseline_scan_id WHERE r.id=? AND s.status='completed'",[rid],|r|r.get(0)).optional()?.flatten();
 let v:Value=serde_json::from_str(&raw.ok_or_else(unavailable)?).map_err(|_|unavailable())?;
 manual_map(&v,root_id)
}
fn make_blank(rid:&str,sid:&str,state:&str,reason:&str)->Value{
 json!({"format":FORMAT,"root_id":rid,"session_id":sid,"state":state,"reason":reason,"items":[],"pending_count":0,"automatic_relation_write":false,"actual_t3_precedence_engine":false})
}
fn path_within(child:&str,parent:&str)->bool{if parent=="."{child!="."}else{child!=parent&&child.strip_prefix(parent).is_some_and(|x|x.starts_with('/'))}}
fn project_inner(c:&Connection,a:&Active,path:&str,rid:&str,sid:&str,expected_rev:i64,snapshot:&Value,recognition:&Value)->R<Value>{
 let m=&a.manifest;let root_id=&m["source"]["root_identity"];let source_sid=strv(&m["source"],"session_id")?;
 if !clean(path)||snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false||
 !snapshot["coverage"].as_array().is_some_and(|a|!a.is_empty()&&a.iter().all(|r|r["status"]=="completed"))||
 recognition["source_coverage"]["recognition_gate"]["blocks_staging"]!=false||recognition["relation_evidence_v1"]["state"]!="complete"{return Err(unavailable())}
 let rows=snapshot["observations"].as_array().filter(|a|a.len()<=20_001).ok_or_else(unavailable)?;
 let mut raw=BTreeMap::<String,&Value>::new();let mut counts=BTreeMap::<String,usize>::new();
 for o in rows{let p=strv(o,"path")?;if !rel(p)||raw.insert(p.to_owned(),o).is_some(){return Err(unavailable())}
  if o["kind"]=="file"&&valid_identity(&o["identity"]){*counts.entry(o["identity"].to_string()).or_default()+=1;}
 }
 if raw.get(".").is_none_or(|r|r["identity"]!=*root_id||r["kind"]!="directory")||pandian_scanner::observe_item_identity(Path::new(path)).as_ref()!=Some(root_id){return Err(unavailable())}
 // This comes from the actual scanner's staged observations and the same
 // manual observation digest producer used by V76, not an old catalogue.
 let files=map_files(recognition["manual_observations_v52"].as_array().ok_or_else(unavailable)?,root_id)?;
 let positives=live_samples(c,a,path,&files)?;
 let mut candidates=BTreeMap::<String,Value>::new();let mut bytes=0usize;
 for v in recognition["candidates"].as_array().filter(|v|v.len()<=5000).ok_or_else(unavailable)?{
  let p=strv(v,"path")?;bytes=bytes.saturating_add(v.to_string().len());
  if !rel(p)||bytes>48*1024*1024||candidates.insert(p.to_owned(),v.clone()).is_some(){return Err(unavailable())}
 }
 let locks=lock_map(c)?;
 let mut review=draft::classify_snapshot(c,m,&positives,path,&files,&counts,&candidates,&locks)?;
 let previous=previous_files(c,rid,root_id)?;
 let edges=recognition["relation_evidence_v1"]["edges"].as_array().filter(|x|x.len()<=10000).ok_or_else(unavailable)?;
 let mut result=vec![];let mut confirmed=0usize;let mut state_counts=BTreeMap::<String,usize>::new();
 for x in review["items"].as_array_mut().ok_or_else(unavailable)?{
  let p=strv(x,"parent_path")?.to_owned();let ch=strv(x,"child_path")?.to_owned();
  let prop=candidates.get(&p);let f=files.get(&ch).ok_or_else(unavailable)?;
  let current_state=strv(x,"state")?.to_owned();let mut state=current_state.clone();let mut reason=strv(x,"reason")?.to_owned();let mut proof=Value::Null;
  if matches!(current_state.as_str(),"confirmed"|"proposed_unknown"){
   let parent=prop.ok_or_else(unavailable)?;let parent_id=&parent["identity"];
   // For the positive and possible paths, current raw physical identities
   // must be the observation, not only a historical catalogue match.
   let child_row=raw.get(&ch).ok_or_else(unavailable)?;
   let good=raw.get(&p).is_some_and(|v|v["kind"]=="directory"&&v["identity"]==*parent_id)&&child_row["kind"]=="file"&&child_row["identity"]==f["identity"];
   let init=a.approval["initial_witnesses"].as_array().and_then(|all|all.iter().find(|i|i["child_path"]==ch));
   let entry=entry_refs(m,&p,&files,rid,source_sid)?;
   let initial_changed=init.is_some_and(|i|i["parent_path"]!=p||i["parent_ref"]!=x["parent_ref"]||i["child_ref"]!=x["child_ref"]||!matches!(i["state"].as_str(),Some("confirmed"|"proposed_unknown"))||i["entry_refs"]!=json!(entry));
   let previous_changed=previous.get(&ch).is_some_and(|old|old["identity"]!=f["identity"]);
   let pf=Path::new(path).join(&ch);
   let live=pandian_scanner::observe_resource_stamp(&pf);
   if !good||initial_changed||previous_changed||live.as_ref().is_none_or(|r|r["identity"]!=f["identity"]||r["size_bytes"]!=child_row["size_bytes"]){
    state="withheld".into();reason="current_or_prior_physical_identity_changed".into();
   }else if live.as_ref().is_some_and(|v|v["link_count"]!=1){
    state="conflict".into();reason="shared_or_unverified_link_count".into();
   }else if current_state=="proposed_unknown"{
    // Existing stronger facts and distinct entry/installation boundary are
    // not overwritten by an unrelated relationship-shaped suggestion.
    let independent=candidates.iter().any(|(k,v)|{
      let endpoint=k==&ch||v["identity"]==f["identity"]||(path_within(k,&p)&&path_within(&ch,k));
      endpoint&&(v["protected"]==true||v["override_retained"]==true||v["rule_conflict"]==true||v["reason"]=="rule_conflict"||!v["owner"].is_null()||v["delivery_form"]=="installed"||(v["kind"]!="unknown"&&v["kind"]!="component"&&!v["kind"].is_null()))
    });
    let competing=edges.iter().any(|r|r["from"]==ch||r["to"]==ch);
    if independent||competing{state="conflict".into();reason="existing_recognition_or_relationship_evidence".into()}
    else{
     state="pending_review".into();reason="personal_structure_match_ownership_unverified".into();
     let entry_ids=entry.iter().map(|e|{
      let k=strv(e,"path")?;let f=files.get(k).ok_or_else(unavailable)?;
      Ok(json!({"path":k,"identity":f["identity"]}))
     }).collect::<R<Vec<_>>>()?;
     let parent_digest=parent["decision_evidence_digest"].as_str().filter(|x|hex(x)).ok_or_else(unavailable)?;
     proof=json!({"parent_identity":parent_id,"child_identity":f["identity"],"parent_decision_digest":parent_digest,"child_observation_digest":f["decision_evidence_digest"],"entry_ids":entry_ids,"child_size":child_row["size_bytes"]});
    }
   }
  }
  if current_state=="confirmed"&&state!="confirmed"{return Err(unavailable())}
  if state=="confirmed"{confirmed+=1}
  *state_counts.entry(state.clone()).or_default()+=1;
  result.push(json!({"parent_path":p,"child_path":ch,"state":state,"reason":reason,"proof":proof,"source_type":"personal","ownership_inferred":false}));
 }
 if confirmed!=a.approval["bindings"].as_array().map_or(0,Vec::len){return Err(unavailable())}
 for k in ["confirmed","pending_review","existing_lock","conflict","withheld","different_structure"]{state_counts.entry(k.into()).or_default();}
 let count=state_counts["pending_review"];
 let mut out=json!({"format":FORMAT,"root_id":rid,"session_id":sid,"publication_revision":expected_rev.checked_add(1).ok_or_else(unavailable)?,
 "state":"complete","reason":"current_complete_personal_advice","active_receipt":a.receipt,"root_identity":root_id,"items":result,"counts":state_counts,"pending_count":count,"source_samples":confirmed,"registered_projects_considered":review["registered_projects_considered"],"automatic_relation_write":false,"actual_t3_precedence_engine":false});
 // Bound serialized sidecar to leave historical scan-session sizes finite.
 out["receipt_digest"]=json!(digest(&out));
 if out.to_string().len()>512*1024{return Err(unavailable())}Ok(out)
}
pub(crate) fn project(c:&Connection,path:&str,rid:&str,sid:&str,expected_rev:i64,snapshot:&Value,recognition:&Value,rule_state:&Value,status:&str)->Value{
 if !rule_config::personal_active(rule_state){return Value::Null}
 let all=match active(c){Ok(a)=>a,_=>return make_blank(rid,sid,"unavailable","active_approval_unavailable")};
 if json!(all.iter().map(|x|&x.receipt).collect::<Vec<_>>())!=rule_state["personal_advice_v103"]{return make_blank(rid,sid,"unavailable","active_approval_changed")}
 let mut projections=vec![];
 for a in all{
  let projected=if a.manifest["source"]["root_id"]!=rid{make_blank(rid,sid,"out_of_scope","different_selected_root")}
   else if status!="completed"{make_blank(rid,sid,"unavailable","incomplete_scope")}
   else{project_inner(c,&a,path,rid,sid,expected_rev,snapshot,recognition).unwrap_or_else(|_|make_blank(rid,sid,"unavailable","current_scope_or_source_evidence_unavailable"))};
  projections.push(json!({"rule":a.receipt,"projection":projected}));
 }
 pandian_native_catalog_bridge::personal_merge::merge(rid,sid,expected_rev.saturating_add(1),rule_state,projections)
}
// A queued cancellation can leave no scan_session and no revision bump. Do
// not present a historical baseline as the latest advice after such an attempt.
fn latest_root_attempt(c:&Connection,rid:&str,sid:&str)->R<bool>{
 let yes:Option<bool>=c.query_row("SELECT (SELECT id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND v.root_id=?1) ORDER BY s.rowid DESC LIMIT 1)=?2 AND NOT EXISTS(SELECT 1 FROM tasks n WHERE n.task_type='scan' AND n.rowid>st.rowid AND EXISTS(SELECT 1 FROM json_each(n.checkpoint_json,'$.selected') j WHERE json_extract(j.value,'$.id')=?1)) FROM scan_sessions cur JOIN tasks st ON st.id=cur.task_id WHERE cur.id=?2",params![rid,sid],|r|r.get(0)).optional()?;
 Ok(yes==Some(true))
}
fn validate_current_projection(c:&Connection,rid:&str,sid:&str,a:&Active,r:i64,path:&str,rootid:&Value,raw:&Value)->R<()> {
 let mut v=raw.clone();
 if v["state"]!="complete"||v["active_receipt"]!=a.receipt||&v["root_identity"]!=rootid||v["root_id"]!=rid||v["session_id"]!=sid||v["format"]!=FORMAT||v["publication_revision"]!=r{return Err(unavailable())}
 let saved=v.as_object_mut().and_then(|o|o.remove("receipt_digest")).ok_or_else(unavailable)?;
 if saved!=digest(&v){return Err(unavailable())}
 let manual:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(summary_json,'$.manual_observations_v52') END FROM scan_sessions WHERE id=?",[sid],|r|r.get(0))?;
 let obs:Value=serde_json::from_str(&manual.ok_or_else(unavailable)?).map_err(|_|unavailable())?;
 let files=manual_map(&obs,rootid)?;
 let verified=live_samples(c,a,path,&files)?;
 if v["source_samples"].as_u64()!=verified["samples"].as_array().map(|a|a.len() as u64){return Err(unavailable())}
 let mut n=0usize;
 for x in v["items"].as_array().filter(|a|a.len()<=MAX_MATCHES).ok_or_else(unavailable)?{
  let parent=strv(x,"parent_path")?;let child=strv(x,"child_path")?;
  if !rel(parent)||!rel(child)||child=="."{return Err(unavailable())}
  let state=strv(x,"state")?;
  if !matches!(state,"pending_review"|"confirmed"|"existing_lock"|"conflict"|"withheld"|"different_structure"){return Err(unavailable())}
  if state=="pending_review"{
   n+=1;let proof=&x["proof"];let file=files.get(child).ok_or_else(unavailable)?;
   if proof["child_identity"]!=file["identity"]||proof["child_observation_digest"]!=file["decision_evidence_digest"]||!valid_identity(&proof["parent_identity"]){return Err(unavailable())}
   let mut q=c.prepare("SELECT CASE WHEN length(CAST(proposed_asset_json AS BLOB))<=262144 THEN proposed_asset_json END FROM discovery_candidates WHERE scan_id=?1 AND json_extract(proposed_asset_json,'$.path')=?2 LIMIT 2")?;
   let rs=q.query_map(params![sid,parent],|r|r.get::<_,Option<String>>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
   let [Some(raw)]=rs.as_slice()else{return Err(unavailable())};let candidate:Value=serde_json::from_str(raw).map_err(|_|unavailable())?;
   if candidate["identity"]!=proof["parent_identity"]||candidate["decision_evidence_digest"]!=proof["parent_decision_digest"]||candidate["kind"]!="project"||!candidate["owner"].is_null()||candidate["root_id"]!=rid||candidate["scope_projection"]!="recognition_v1"{return Err(unavailable())}
   if pandian_scanner::observe_item_identity(&if parent=="."{Path::new(&path).to_owned()}else{Path::new(&path).join(parent)}).as_ref()!=Some(&proof["parent_identity"])||
     pandian_scanner::observe_resource_stamp(&Path::new(&path).join(child)).is_none_or(|r|r["identity"]!=proof["child_identity"]||r["size_bytes"]!=proof["child_size"]||r["link_count"]!=1){return Err(unavailable())}
   let entries=proof["entry_ids"].as_array().filter(|a|!a.is_empty()&&a.len()<=4).ok_or_else(unavailable)?;
   for e in entries{let k=strv(e,"path")?;
    if !rel(k)||k=="."||!path_within(k,parent)||files.get(k).is_none_or(|r|r["identity"]!=e["identity"])||
     pandian_scanner::observe_regular_identity(&Path::new(&path).join(k)).as_ref()!=Some(&e["identity"]){return Err(unavailable())}
   }
   no_lock(c,&Path::new(&path).join(child).to_str().ok_or_else(unavailable)?.replace('\\',"/"),&proof["child_identity"],None)?;
  }
 }
 if v["pending_count"]!=n||v["counts"]["pending_review"]!=n{return Err(unavailable())}
 Ok(())
}
fn current_receipt(c:&Connection,p:&Value,all:&[Active],r:i64)->R<Value>{
 let rid=strv(p,"root_id")?;let sid=strv(p,"session_id")?;
 if !all.iter().any(|a|a.manifest["source"]["root_id"]==rid){return Ok(make_blank(rid,sid,"out_of_scope","different_selected_root"))}
 if !latest_root_attempt(c,rid,sid)?{return Ok(make_blank(rid,sid,"needs_rescan","newer_root_scan_attempt"))}
 let(path,rootid)=root(c,rid,sid)?;
 let (raw,baseline,complete,rule):(Option<String>,Option<bool>,Option<bool>,Option<String>)=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.personal_relation_evidence_v102') AS BLOB))<=2097152 THEN json_extract(summary_json,'$.personal_relation_evidence_v102') END,json_extract(summary_json,'$.baseline_advanced'),json_extract(summary_json,'$.source_coverage.filesystem_coverage_complete'),CASE WHEN length(CAST(json_extract(summary_json,'$.rule_snapshot_v85') AS BLOB))<=65536 THEN json_extract(summary_json,'$.rule_snapshot_v85') END FROM scan_sessions WHERE id=? AND status='completed'",[sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or_else(unavailable)?;
 if baseline!=Some(true)||complete!=Some(true){return Err(unavailable())}
 let Some(raw)=raw else{return Ok(make_blank(rid,sid,"needs_rescan","no_current_personal_advice_receipt"))};
 let mut v=parsed(&raw)?;
 let rule:Value=serde_json::from_str(&rule.ok_or_else(unavailable)?).map_err(|_|unavailable())?;
 let state=active_set::checked(c,None).map_err(|_|unavailable())?;
 if rule!=active_set::snapshot_receipt(&state)||v["active_receipt"]!=rule["personal_advice_v103"]||v["rule_snapshot_hash"]!=rule["hash"]||v["approval_set_v103"]!=rule["approval_set_v103"]||v["publication_revision"]!=r||v["format"]!=pandian_native_catalog_bridge::personal_merge::FORMAT{
  return Ok(make_blank(rid,sid,"needs_rescan","catalog_or_activation_changed_since_scan"))
 }
 let projections=v["rule_projections"].as_array().filter(|a|a.len()==all.len()).ok_or_else(unavailable)?;
 let merged=pandian_native_catalog_bridge::personal_merge::merge(rid,sid,r,&rule,projections.clone());if merged!=v{return Err(unavailable())}
 if v["state"]=="complete"{
  let mut live=projections.clone();let mut invalid=false;
  for (a,rec) in all.iter().zip(&mut live){
   if rec["rule"]!=a.receipt{return Err(unavailable())}
   if a.manifest["source"]["root_id"]!=rid{continue}
   if a.manifest["source"]["root_identity"]!=rootid||validate_current_projection(c,rid,sid,a,r,&path,&rootid,&rec["projection"]).is_err(){rec["projection"]=make_blank(rid,sid,"unavailable","current_physical_evidence_unavailable");invalid=true;}
  }
  if invalid{v=pandian_native_catalog_bridge::personal_merge::merge(rid,sid,r,&rule,live);v["receipt_digest"]=Value::Null;v["live_revalidation_failed"]=json!(true)}
 }
 let show=p["include_local_labels"]==true;let mut items=vec![];
 for x in v["items"].as_array().ok_or_else(unavailable)?{
  let child=strv(x,"child_path")?;let parent=strv(x,"parent_path")?;let status=strv(x,"state")?;
  let mut sources=x["sources"].clone();if !show{for source in sources.as_array_mut().ok_or_else(unavailable)?{source["parent_path"]=Value::Null}}
  items.push(json!({"parent_path":if show{json!(parent)}else{Value::Null},"child_path":if show{json!(child)}else{Value::Null},"location_ref":digest(&json!([sid,rid,child])),"state":status,"reason":x["reason"],"sources":sources,"source_type":"personal","ownership_inferred":false,"can_review_manually":show&&status=="pending_review"}));
 }
 v.as_object_mut().ok_or_else(unavailable)?.remove("rule_projections");v["items"]=json!(items);v["revision"]=json!(r);v["manual_confirmation_required"]=json!(true);Ok(v)
}
pub(crate) fn read(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","expected_revision","include_local_labels"])?;
 if !p["root_id"].as_str().is_some_and(tok)||!p["session_id"].as_str().is_some_and(tok)||p.get("include_local_labels").is_some_and(|v|!v.is_boolean()){return Err(bad())}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let r=rev(&t)?;if p["expected_revision"]!=r{return Err(unavailable())}
 let rid=strv(p,"root_id")?;let sid=strv(p,"session_id")?;
 if no_scan(&t).is_err(){return Ok(make_blank(rid,sid,"needs_rescan","scan_in_progress"))}
 let a=match active(&t){Ok(a) if !a.is_empty()=>a,Ok(_)=>return Ok(make_blank(rid,sid,"not_enabled","no_active_personal_advice")),Err(_)=>return Ok(make_blank(rid,sid,"unavailable","active_approval_unavailable"))};
 let out=current_receipt(&t,p,&a,r).unwrap_or_else(|_|make_blank(rid,sid,"needs_rescan","current_physical_evidence_unavailable"));
 drop(t);drop(c);
 let c=connection(data,false)?;if rev(&c)?!=r||no_scan(&c).is_err(){return Err(unavailable())}if out["state"]=="complete"{if !latest_root_attempt(&c,rid,sid)?{return Ok(make_blank(rid,sid,"needs_rescan","newer_root_scan_attempt"))}let s=active_set::snapshot_receipt(&active_set::checked(&c,None).map_err(|_|unavailable())?);if out["rule_snapshot_hash"]!=s["hash"]||out["approval_set_v103"]!=s["approval_set_v103"]{return Err(unavailable())}}Ok(out)
}

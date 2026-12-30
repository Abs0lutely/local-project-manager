//! Private boundary: only typed local projected metadata enters a pre-initialized native catalog.
//! Writes discovery staging/covered roots only. Never creates assets or visits a scanned path.
mod provider_policy;
mod branch_coverage;
pub mod relation_evidence;
pub mod exclusion_evidence;
pub mod observation_witness;
pub mod observation_attribution;
mod pin_projection;
pub mod active_set;
pub mod personal_merge;
use rusqlite::{Connection,params,OptionalExtension,TransactionBehavior};
use serde_json::{json,Value as V};use sha2::{Digest,Sha256};
pub type R<T>=Result<T,String>;
/// Version-only compatibility range for the formal discovery publication and
/// read projection. Migrations 11–19 add ordinary provisional-library
/// tables/indexes (and backfill its launch table); they do not change the
/// discovery tables/columns/indexes used by either bridge. Core still checks
/// the native migration history; a future schema is not implicitly accepted.
pub fn supports_discovery_schema(version:i64)->bool{(2..=19).contains(&version)}
#[cfg(test)]
#[test]
fn discovery_schema_compatibility_is_bounded_to_known_versions(){
    for version in 2..=19{assert!(supports_discovery_schema(version));}
    for version in [-1,0,1,20,99]{assert!(!supports_discovery_schema(version));}
}
/// A bare version 20 is insufficient. Both read and publication require
/// the named migration and the corresponding relationship table and index.
pub fn supports_discovery_catalog(c:&Connection,version:i64)->bool{
    if !matches!(version,20|21|22|23|24|25){return supports_discovery_schema(version)}
    let shared=c.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=20 AND name='provisional_shared_resource_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='provisional_shared_resource_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='idx_provisional_shared_resource_pair' AND tbl_name='provisional_shared_resource_events')",
        [],|r|r.get::<_,bool>(0)).unwrap_or(false);
    let delivery=c.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=21 AND name='provisional_project_delivery_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='provisional_project_delivery_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='idx_provisional_project_delivery_pair' AND tbl_name='provisional_project_delivery_events')",
        [],|r|r.get::<_,bool>(0)).unwrap_or(false);
    let merge=c.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=22 AND name='provisional_same_software_merge_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='provisional_same_software_merge_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='idx_provisional_same_software_pair' AND tbl_name='provisional_same_software_merge_events')",
        [],|r|r.get::<_,bool>(0)).unwrap_or(false);
    let pin=c.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=23 AND name='provisional_independent_pin_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='provisional_independent_pin_events')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='idx_provisional_independent_pin_object' AND tbl_name='provisional_independent_pin_events')",
        [],|r|r.get::<_,bool>(0)).unwrap_or(false);
    let parent=version<24||c.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=24 AND name='assign_parent_tokens')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='assign_parent_tokens')",
        [],|r|r.get::<_,bool>(0)).unwrap_or(false);
    let removal=version<25||c.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=25 AND name='remove_catalog_tokens')
        AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='remove_catalog_tokens')",[],|r|r.get::<_,bool>(0)).unwrap_or(false);
    removal&&parent&&shared&&(version==20||delivery&&(version==21||merge&&(version==22||pin)))
}
#[cfg(test)]
#[test]
fn same_software_schema_requires_prior_migrations_and_rejects_future(){
    let c=Connection::open_in_memory().unwrap();c.execute_batch("CREATE TABLE schema_migrations(version INTEGER,name TEXT,applied_at TEXT)").unwrap();
    for sql in [include_str!("../../../../migrations/020.sql"),include_str!("../../../../migrations/021.sql")]{c.execute_batch(sql).unwrap();}
    assert!(!supports_discovery_catalog(&c,22));c.execute_batch(include_str!("../../../../migrations/022.sql")).unwrap();
    assert!(supports_discovery_catalog(&c,22));assert!(!supports_discovery_catalog(&c,23));
    c.execute_batch("DROP INDEX idx_provisional_same_software_pair").unwrap();assert!(!supports_discovery_catalog(&c,22));
}
#[cfg(test)]
#[test]
fn project_delivery_schema_requires_both_migrations_and_rejects_future(){
    let c=Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE schema_migrations(version INTEGER,name TEXT,applied_at TEXT)").unwrap();
    c.execute_batch(include_str!("../../../../migrations/020.sql")).unwrap();
    assert!(!supports_discovery_catalog(&c,21));
    c.execute_batch(include_str!("../../../../migrations/021.sql")).unwrap();
    assert!(supports_discovery_catalog(&c,21));
    assert!(!supports_discovery_catalog(&c,22));
    c.execute_batch("DROP INDEX idx_provisional_project_delivery_pair").unwrap();
    assert!(!supports_discovery_catalog(&c,21));
}
#[cfg(test)]
#[test]
fn shared_resource_schema_requires_migration(){
    let c=Connection::open_in_memory().unwrap();
    assert!(!supports_discovery_catalog(&c,20));
    c.execute_batch("CREATE TABLE schema_migrations(version INTEGER,name TEXT,applied_at TEXT)").unwrap();
    c.execute_batch(include_str!("../../../../migrations/020.sql")).unwrap();
    assert!(supports_discovery_catalog(&c,20));
    assert!(!supports_discovery_catalog(&c,21));
    c.execute_batch("DROP INDEX idx_provisional_shared_resource_pair").unwrap();
    assert!(!supports_discovery_catalog(&c,20));
}
fn bad<T>(_:T)->String{"invalid staging state or persistence failure".into()}
fn err(s:&str)->String{s.to_owned()}
fn hash(s:&str)->String{format!("{:x}",Sha256::digest(s.as_bytes()))}
fn word(s:&str)->bool{!s.is_empty()&&s.len()<=120&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b".:_-".contains(&b))}
fn rel(s:&str)->bool{s=="."||(!s.is_empty()&&s.len()<=32760&&s.split('/').all(|p|!p.is_empty()&&p!=".."&&p!="."&&!p.contains([':', '\\','<','>','*','?','|','"'])&&!p.chars().any(char::is_control)))}
fn abs(s:&str)->bool{
 if let Some(id)=s.strip_prefix("pandian-local-anonymous://"){return id.len()==64&&id.bytes().all(|b|b.is_ascii_hexdigit());}
 let has_drive=s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)&&s.as_bytes().get(1)==Some(&b':')&&s.as_bytes().get(2)==Some(&b'/');
 let body=if has_drive{&s[3..]}else if s.starts_with('/')&&!s.starts_with("//"){&s[1..]}else{return false};
 !s.is_empty()&&s.len()<=32760&&(body.is_empty()||rel(body)&&body!=".")
}
fn path(root:&str,sub:&str)->String{if sub=="."{root.to_owned()}else{format!("{}/{}",root.trim_end_matches('/'),sub)}}
fn field<'a>(v:&'a V,n:&str)->R<&'a str>{v[n].as_str().ok_or_else(||err("missing field"))}
// V123 R2: reject malformed receipt headers as unknown, and validate
// every row before deduplication. Identical valid duplicates collapse;
// conflicting valid duplicates cannot manufacture a usable claim.
fn sanitize_v123_pe(d:&V,manual_obs:&V)->V{
 use std::collections::{BTreeMap,BTreeSet};
 let parse=||->Option<V>{
  if d["schema"]!="v123_pe_diagnostics"{return None}
  let state=d["state"].as_str().filter(|s|matches!(*s,"attempted"|"limited"|"unavailable"))?;
  let attempted=d["attempted"].as_u64().filter(|a|*a<=128)?;
  let eligible=d["eligible"].as_u64().filter(|e|*e<=20_000&&*e>=attempted)?;
  let rows=d["rows"].as_array().filter(|r|r.len()<=128&&(r.len() as u64)<=attempted)?;
  let unavailable_reason=d["unavailable_reason"].as_str().filter(|s|matches!(*s,"scan_not_completed"|"observation_list_unavailable"|"root_observation_missing"|"root_volume_mismatch"|"root_chain_unavailable"|"root_identity_mismatch"));
  if (state=="unavailable"&&(attempted!=0||eligible!=0||!rows.is_empty()||unavailable_reason.is_none()))||
   (state!="unavailable"&&!d["unavailable_reason"].is_null())||
   (state=="attempted"&&attempted!=eligible)||(state=="limited"&&attempted>=eligible){return None}
  let known:BTreeSet<&str>=manual_obs["items"].as_array().into_iter().flatten().filter_map(|v|v["path"].as_str()).collect();
  let mut kept=BTreeMap::<&str,V>::new();let mut conflicted=BTreeSet::<&str>::new();
  let(mut invalid_rows,mut duplicate_rows)=(0usize,0usize);
  for v in rows{
   let valid=(||->Option<(&str,V)>{
    let p=v["path"].as_str().filter(|p|p.len()<=2048&&rel(p)&&p.to_ascii_lowercase().ends_with(".exe")&&known.contains(p))?;
    let code=v["code"].as_str().filter(|s|matches!(*s,"observation_missing"|"observation_not_local_file"|"size_outside_bound"|"unsafe_relative_path"|"ancestor_or_time_unavailable"|"pinned_read_unavailable"|"pre_read_stamp_unavailable"|"pre_read_identity_or_size_changed"|"post_read_stamp_changed"|"pe_version_unavailable"|"pe_version_malformed"|"pe_version_budget"|"pe_observed_size_changed"|"pe_version_conflict"|"claim_fields_unusable"|"claim_usable"))?;
    let missing=v["missing_mask"].as_u64().filter(|n|*n<=7)?;let invalid=v["invalid_mask"].as_u64().filter(|n|*n<=7)?;
    if (missing&invalid)!=0 || ((code=="claim_fields_unusable")!=((missing|invalid)!=0)){return None}
    Some((p,json!({"path":p,"code":code,"missing_mask":missing,"invalid_mask":invalid})))
   })();
   let Some((path,row))=valid else{invalid_rows+=1;continue};
   if conflicted.contains(path){duplicate_rows+=1;continue}
   if let Some(previous)=kept.get(path){
    duplicate_rows+=1;
    if previous!=&row{kept.remove(path);conflicted.insert(path);}
   }else{kept.insert(path,row);}
  }
  let conflicts=conflicted.len();let kept=kept.into_values().collect::<Vec<_>>();
  Some(json!({"schema":"v123_pe_diagnostics","state":state,"unavailable_reason":if state=="unavailable"{unavailable_reason}else{None},"attempted":attempted,"eligible":eligible,
   "rows_retained":kept.len(),"rows_withheld":attempted.saturating_sub(kept.len() as u64),"input_invalid_rows":invalid_rows,"input_valid_duplicate_rows":duplicate_rows,"conflicting_duplicate_paths":conflicts,"unreported_attempts":attempted.saturating_sub(rows.len() as u64),"rows":kept}))
 };
 parse().unwrap_or(V::Null)
}
// Reject contradictory root aggregate sidecars instead of letting damaged
// counters masquerade as a completed or negative result. A null sidecar
// means unknown, never a new reason or evidence for candidate generation.
fn sanitize_v123_root(d:&V)->V{
 let parse=||->Option<V>{
  const LIMIT:u64=20_000;
  if d["schema"]!="v123_root_diagnostics"||d["observation_count_limit"].as_u64()!=Some(LIMIT)||d["ownership_verified"]!=false||!d.get("selected_primary").is_some_and(V::is_null){return None}
  let truncated=d["observations_truncated"].as_bool()?;let complete=d["observation_scope_complete"].as_bool()?;
  if truncated&&complete{return None}
  let count=|key:&str|d[key].as_u64().filter(|n|*n<=LIMIT);
  let direct=count("direct_exe_names")?;let nested=count("nested_exe_names")?;
  let ordinary=count("direct_ordinary_exe")?;let maintenance=count("direct_maintenance_like_names")?;
  let dll=count("direct_dll_names")?;let eligible=count("direct_dll_eligible_metadata")?;
  let docs=count("direct_document_markers")?;let sides=count("direct_sidecar_names")?;
  if ordinary>direct||maintenance>direct||eligible>dll||direct+nested+dll+docs+sides>LIMIT{return None}
  let maybe=|key:&str|->Option<Option<u64>>{let v=d.get(key)?;if v.is_null(){Some(None)}else{v.as_u64().filter(|n|*n<=LIMIT+1).map(Some)}};
  let candidates=maybe("candidate_rows")?;let relations=maybe("relation_rows")?;let exclusions=maybe("exclusion_rows")?;let resources=maybe("resource_rows")?;
  let config=maybe("configuration_without_project_evidence_count_lower_bound")?;
  if !matches!((config,exclusions),(None,None)|(Some(_),Some(_)))||config.zip(exclusions).is_some_and(|(c,e)|c>e)||config.is_some_and(|c|c>LIMIT){return None}
  let state=d["dll_gate_state"].as_str().filter(|s|matches!(*s,"no_observed_direct_dll"|"observed_direct_dll_not_eligible"|"attempted_no_verified_direct_dll"|"verified_direct_dll_at_gate"|"not_evaluated_by_root_gate"))?;
  match state {
   "no_observed_direct_dll" if !complete||dll!=0||eligible!=0=>return None,
   "observed_direct_dll_not_eligible" if !complete||dll==0||eligible!=0=>return None,
   "attempted_no_verified_direct_dll"|"verified_direct_dll_at_gate" if !truncated&&(!complete||eligible==0)=>return None,
   _=>{}
  }
  Some(json!({"schema":"v123_root_diagnostics","observation_count_limit":LIMIT,"observations_truncated":truncated,"observation_scope_complete":complete,
   "direct_exe_names":direct,"nested_exe_names":nested,"direct_ordinary_exe":ordinary,"direct_maintenance_like_names":maintenance,
   "direct_dll_names":dll,"direct_dll_eligible_metadata":eligible,"direct_document_markers":docs,"direct_sidecar_names":sides,"dll_gate_state":state,
   "candidate_rows":candidates,"relation_rows":relations,"exclusion_rows":exclusions,"resource_rows":resources,"configuration_without_project_evidence_count_lower_bound":config,
   "ownership_verified":false,"selected_primary":null}))
 };
 parse().unwrap_or(V::Null)
}

#[cfg(test)]
mod diagnostic_sidecar_v123_r2_tests{
 use super::*;
 fn pe(rows:Vec<V>,attempted:u64,eligible:u64,state:&str)->V{json!({"schema":"v123_pe_diagnostics","state":state,"attempted":attempted,"eligible":eligible,"rows":rows})}
 fn row(p:&str,code:&str,missing:u64)->V{json!({"path":p,"code":code,"missing_mask":missing,"invalid_mask":0})}
 #[test]fn invalid_first_row_cannot_reserve_path_or_hide_later_valid(){
  let manual=json!({"items":[{"path":"A.exe"}]});
  let d=pe(vec![row("A.exe","not_a_fixed_code",0),row("A.exe","claim_usable",0)],2,2,"attempted");
  let x=sanitize_v123_pe(&d,&manual);assert_eq!(x["rows_retained"],1);assert_eq!(x["input_invalid_rows"],1);assert_eq!(x["rows_withheld"],1);
  assert_eq!(x["rows"][0]["code"],"claim_usable");
 }
 #[test]fn identical_valid_duplicate_collapses_conflict_is_withheld(){
  let manual=json!({"items":[{"path":"A.exe"},{"path":"B.exe"}]});
  let good=row("A.exe","claim_usable",0);
  let d=pe(vec![good.clone(),good.clone(),row("A.exe","claim_fields_unusable",1),row("B.exe","claim_usable",0)],4,4,"attempted");
  let x=sanitize_v123_pe(&d,&manual);assert_eq!(x["rows_retained"],1);assert_eq!(x["input_valid_duplicate_rows"],2);
  assert_eq!(x["conflicting_duplicate_paths"],1);assert_eq!(x["rows_withheld"],3);assert_eq!(x["rows"][0]["path"],"B.exe");
  let only_equal=pe(vec![good.clone(),good],2,2,"attempted");let x=sanitize_v123_pe(&only_equal,&manual);
  assert_eq!(x["rows_retained"],1);assert_eq!(x["input_valid_duplicate_rows"],1);assert_eq!(x["conflicting_duplicate_paths"],0);
 }
 #[test]fn bad_header_counts_never_present_as_complete(){
  let manual=json!({"items":[{"path":"A.exe"}]});let good=row("A.exe","claim_usable",0);
  for d in [pe(vec![good.clone()],0,1,"limited"),pe(vec![good.clone()],1,2,"attempted"),pe(vec![good.clone()],1,1,"limited"),pe(vec![],129,129,"attempted"),pe(vec![],0,20_001,"limited"),pe(vec![],0,0,"unavailable")]{
   assert!(sanitize_v123_pe(&d,&manual).is_null());
  }
  let partial=pe(vec![good],2,3,"limited");let x=sanitize_v123_pe(&partial,&manual);
  assert_eq!(x["unreported_attempts"],1);assert_eq!(x["rows_withheld"],1);
 }
 fn root()->V{json!({"schema":"v123_root_diagnostics","observation_count_limit":20_000,"observations_truncated":false,"observation_scope_complete":true,
  "direct_exe_names":1,"nested_exe_names":0,"direct_ordinary_exe":1,"direct_maintenance_like_names":0,"direct_dll_names":0,"direct_dll_eligible_metadata":0,
  "direct_document_markers":0,"direct_sidecar_names":0,"dll_gate_state":"no_observed_direct_dll","candidate_rows":0,"relation_rows":0,"exclusion_rows":1,"resource_rows":0,"configuration_without_project_evidence_count_lower_bound":1,"ownership_verified":false,"selected_primary":null})}
 #[test]fn contradictory_root_aggregates_are_unknown(){
  assert!(!sanitize_v123_root(&root()).is_null());
  for (k,v) in [("observations_truncated",json!(true)),("direct_ordinary_exe",json!(2)),("direct_maintenance_like_names",json!(2)),("direct_dll_eligible_metadata",json!(1)),("direct_dll_names",json!(1)),("direct_document_markers",json!(20_000)),("configuration_without_project_evidence_count_lower_bound",json!(2)),("observation_scope_complete",json!(false)),("ownership_verified",json!(true))]{
   let mut d=root();d[k]=v;assert!(sanitize_v123_root(&d).is_null(),"{k}");
  }
  let mut d=root();d["dll_gate_state"]=json!("verified_direct_dll_at_gate");assert!(sanitize_v123_root(&d).is_null());
  d["direct_dll_names"]=json!(1);d["direct_dll_eligible_metadata"]=json!(1);assert!(!sanitize_v123_root(&d).is_null());
 }
}

pub struct Scope<'a>{pub root_id:&'a str,pub canonical_root:&'a str,pub volume_id:&'a str,pub depth:u8,pub resource_tier:&'a str,pub rule_hash:&'a str}
pub fn publish(c:&mut Connection,a:Scope<'_>,session:&str,scan_status:&str,coverage:&[V],recognition:&V,revision:i64)->R<V>{
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(bad)?;
 let out=publish_tx(&t,a,session,scan_status,coverage,recognition,revision)?;
 t.commit().map_err(bad)?; Ok(out)
}
/// Re-check the explicit parent task cancel decision while holding the same transaction
/// used for staging. A cancel ordered before commit can never advance this root.
pub fn publish_cancellable(c:&mut Connection,a:Scope<'_>,session:&str,scan_status:&str,coverage:&[V],recognition:&V,revision:i64,batch_task:&str)->R<V>{
 let t=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(bad)?;
 let status:Option<(String,i64)>=t.query_row("SELECT status,cancel_requested FROM tasks WHERE id=? AND task_type='scan'",[batch_task],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(bad)?;
 let Some((state,cancel))=status else{return Err(err("scan batch not found"))};
 if !["running","canceling"].contains(&state.as_str()){return Err(err("scan batch is not active"))}
 let cancel=cancel!=0||state=="canceling";
 let (mut coverage_owned,empty);
 let (final_state,cov,rec)=if cancel{
   coverage_owned=coverage.to_vec();coverage_owned.push(json!({"path":".","status":"canceled","reason":"user_cancel_before_publish"}));
   empty=if recognition.get("relation_evidence_v1").is_some(){
       json!({"candidates":[],"relation_evidence_v1":relation_evidence::receipt("unavailable",0,vec![]),"exclusion_nonce_v1":recognition["exclusion_nonce_v1"],"observation_witness_input_v53":recognition["observation_witness_input_v53"]})
   }else{json!({"candidates":[],"exclusion_nonce_v1":recognition["exclusion_nonce_v1"],"observation_witness_input_v53":recognition["observation_witness_input_v53"]})};("canceled",coverage_owned.as_slice(),&empty)
 }else{(scan_status,coverage,recognition)};
 let mut canceled_rec;
 let rec=if cancel{canceled_rec=rec.clone();canceled_rec["rule_snapshot_v85"]=recognition["rule_snapshot_v85"].clone();&canceled_rec}else{rec};
 let mut out=publish_tx(&t,a,session,final_state,cov,rec,revision)?;
 out["status"]=json!(final_state);out["batch_cancel_observed"]=json!(cancel);
 t.commit().map_err(bad)?;Ok(out)
}
/// Revalidate exact active bytes under the publication transaction.
pub fn recheck_rules(t:&Connection,receipt:&V,scope_hash:&str)->R<()>{
 let state=active_set::checked(t,None)?;
 if receipt.is_null(){return if state.packs.is_empty()&&state.personal.is_empty(){Ok(())}else{Err(err("ERR_STALE_REVISION"))}}
 let actual=active_set::snapshot_receipt(&state);
 if receipt!=&actual||receipt["hash"]!=scope_hash{return Err(err("ERR_STALE_REVISION"))}Ok(())
}
// Optional advisory sidecar; invalid or partial evidence is not an
// actionable candidate. It never contributes to formal candidate ownership.
fn validate_personal_projection(t:&Connection,rec:&V,active:&V,approval:&V,a:&Scope<'_>,session:&str,rev:i64,manual_obs:&V)->V{
 let blank=|reason:&str|json!({"format":"personal_component_advice_v102","root_id":a.root_id,"session_id":session,"state":"unavailable","reason":reason,"items":[],"pending_count":0,"automatic_relation_write":false,"actual_t3_precedence_engine":false});
 if rec["format"]!="personal_component_advice_v102"||rec["root_id"]!=a.root_id||rec["session_id"]!=session||rec["automatic_relation_write"]!=false||rec["actual_t3_precedence_engine"]!=false{return blank("invalid_advisory_receipt")}
 if rec["state"]!="complete"{
  return if matches!(rec["state"].as_str(),Some("unavailable"|"out_of_scope"))&&rec["items"]==json!([])&&rec["pending_count"]==0{rec.clone()}else{blank("invalid_advisory_receipt")}
 }
 if active["root_id"]!=a.root_id||manual_obs["state"]!="complete"||manual_obs["withheld"]!=0||rec["active_receipt"]!=*active||rec["publication_revision"].as_i64()!=rev.checked_add(1)||rec.to_string().len()>512*1024{return blank("advisory_scope_not_complete")}
 // Active source bindings were physically rechecked by core, and the
 // approval bytes/global revision already matched this transaction. Verify
 // the exact source review rows and active relations once more in SQLite
 // so an externally changed historical row cannot publish stale advice.
 let stable=(||->R<bool>{
  if approval.to_string().len()>524288||hash(&approval.to_string())!=active["activation_sha256"]{return Ok(false)}
  let Some(bindings)=approval["bindings"].as_array().filter(|x|(2..=8).contains(&x.len()))else{return Ok(false)};
  for b in bindings{
   let Some(bid)=b["batch_id"].as_str().filter(|x|word(x))else{return Ok(false)};
   let row:Option<(i64,bool,Option<String>)>=t.query_row("SELECT after_global_revision,is_undone,CASE WHEN length(CAST(undo_payload_json AS BLOB))<=262144 THEN undo_payload_json END FROM review_batches WHERE id=?",[bid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(bad)?;
   let Some((after,false,Some(raw)))=row else{return Ok(false)};
   if b["after_revision"]!=after||b["batch_sha256"]!=hash(&raw){return Ok(false)}
   let event:V=serde_json::from_str(&raw).map_err(bad)?;let rel=&event["relation"];
   if event["operation"]!="component_relation_v76"||event["action"]!="mark_bundled"||rel["id"]!=b["relation_id"]{return Ok(false)}
   let (Some(id),Some(source),Some(target),Some(raw),Some(created))=(rel["id"].as_str(),rel["parent_asset_id"].as_str(),rel["child_asset_id"].as_str(),rel["raw"].as_str(),rel["created_at"].as_str())else{return Ok(false)};
   let yes:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE id=? AND source_asset_id=? AND target_asset_id=? AND relation_type='bundled_component' AND link_mechanism='explicit' AND created_by='user' AND evidence_json=? AND created_at=?)",params![id,source,target,raw,created],|r|r.get(0)).map_err(bad)?;
   if !yes{return Ok(false)}
  }
  Ok(true)
 })().unwrap_or(false);
 if !stable{return blank("source_review_changed_before_commit")}
 let mut check=rec.clone();let Some(saved)=check.as_object_mut().and_then(|m|m.remove("receipt_digest"))else{return blank("invalid_advisory_digest")};
 if saved!=hash(&check.to_string()){return blank("invalid_advisory_digest")}
 let Some(items)=rec["items"].as_array().filter(|v|v.len()<=64)else{return blank("invalid_advisory_items")};
 let pending=items.iter().filter(|v|v["state"]=="pending_review").count();
 if items.iter().any(|v|!v["parent_path"].as_str().is_some_and(rel)||!v["child_path"].as_str().is_some_and(|p|rel(p)&&p!=".")||v["source_type"]!="personal"||v["ownership_inferred"]!=false||
 !matches!(v["state"].as_str(),Some("pending_review"|"confirmed"|"existing_lock"|"conflict"|"withheld"|"different_structure"))||
 if v["state"]=="pending_review"{!v["proof"].is_object()}else{!v["proof"].is_null()})||rec["pending_count"]!=pending||rec["counts"]["pending_review"]!=pending{return blank("invalid_advisory_items")}
 rec.clone()
}
fn personal_sidecar(t:&Connection,recognition:&V,a:&Scope<'_>,session:&str,rev:i64,can_advance:bool,manual_obs:&V)->V{
 let rule=&recognition["rule_snapshot_v85"];let rec=&recognition["personal_relation_evidence_v102"];
 let Some(active)=rule["personal_advice_v103"].as_array().filter(|x|!x.is_empty()&&x.len()<=4)else{return V::Null};if !can_advance{return V::Null}
 let blank=||json!({"format":personal_merge::FORMAT,"root_id":a.root_id,"session_id":session,"state":"unavailable","reason":"invalid_advisory_set_receipt","items":[],"pending_count":0,"automatic_relation_write":false,"actual_t3_precedence_engine":false});
 let Ok(state)=active_set::checked(t,None)else{return blank()};
 let Some(projections)=rec["rule_projections"].as_array().filter(|x|x.len()==active.len())else{return blank()};
 let Some(next)=rev.checked_add(1)else{return blank()};
 if personal_merge::merge(a.root_id,session,next,rule,projections.clone())!=*rec{return blank()}
 let mut checked=vec![];
 for (r,proj)in active.iter().zip(projections){
  if proj["rule"]!=*r{return blank()}
  let Some(id)=r["id"].as_str()else{return blank()};let Some(approval)=state.personal.get(id).map(|v|&v["approval"])else{return blank()};
  let p=validate_personal_projection(t,&proj["projection"],r,approval,a,session,rev,manual_obs);
  checked.push(json!({"rule":r,"projection":p}));
 }
 personal_merge::merge(a.root_id,session,next,rule,checked)
}
fn publish_tx(t:&rusqlite::Transaction,a:Scope<'_>,session:&str,scan_status:&str,coverage:&[V],recognition:&V,revision:i64)->R<V>{
 if !word(a.root_id)||!word(a.volume_id)||a.depth>32||!abs(a.canonical_root)||!["low","balanced","turbo"].contains(&a.resource_tier)||a.rule_hash.len()!=64||!a.rule_hash.bytes().all(|b|b.is_ascii_hexdigit())||!word(session)||!["completed","failed","offline","limited","canceled"].contains(&scan_status){return Err(err("invalid scope"))}
 let mut raw=recognition["candidates"].as_array().ok_or_else(||err("missing typed output"))?.clone();if coverage.len()>200000||raw.len()>100000{return Err(err("staging budget exceeded"))}
 let foreign:i64=t.pragma_query_value(None,"foreign_keys",|r|r.get(0)).map_err(bad)?;let version:i64=t.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(bad)?;
 if foreign!=1||!supports_discovery_catalog(t,version){return Err(err("an initialized v2 through v20 catalog with foreign keys enabled is required"))}
 let rev:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0)).map_err(bad)?;if rev!=revision{return Err(err("ERR_STALE_REVISION"))}
 recheck_rules(t,&recognition["rule_snapshot_v85"],a.rule_hash)?;
 let prior:Option<(String,Option<String>,Option<String>)>=t.query_row("SELECT path,volume_id,last_baseline_scan_id FROM scan_roots WHERE id=?",[a.root_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(bad)?;
 if prior.as_ref().is_some_and(|(location,vid,_)|location!=a.canonical_root||vid.as_deref()!=Some(a.volume_id)){return Err(err("scope identity changed; baseline retained"))}
 let task=format!("scan-{session}");let blocked=coverage.iter().any(|v|matches!(v["status"].as_str(),Some("failed"|"offline"|"canceled"|"partial")));
 let local=branch_coverage::Index::new(coverage);
 let can_stage=scan_status=="completed"&&local.can_inspect_root();
 let scope_limited=blocked&&can_stage;
 let relation_receipt=relation_evidence::validate(recognition,&local,a.volume_id,can_stage);
 let (provider_complete,provider_policy)=provider_policy::assess(recognition)?;
 let pins=pin_projection::Pins::load(t)?;
 let manual_obs=pin_projection::observed(recognition,&local,session,a.volume_id,can_stage);
 let known:std::collections::BTreeSet<String>=raw.iter().filter_map(|v|v["path"].as_str().map(str::to_owned)).collect();
 for item in manual_obs["items"].as_array().into_iter().flatten(){let Some(p)=item["path"].as_str()else{continue};if known.contains(p)||!pins.relevant(&path(a.canonical_root,p),&item["identity"]){continue}
    raw.push(json!({"path":p,"kind":"unknown","delivery_form":"single_file","primary_purpose":"unknown","confidence":0.0,"tier":"pending_review","identity":item["identity"],"decision_evidence_digest":item["decision_evidence_digest"],"entries":[],"evidence":[]}));
 }
 if can_stage{
   let mut seen=known.clone();
   for x in recognition["embedded_manifest_dir_observations_v116"].as_array().into_iter().flatten(){
    let Some(p)=x["path"].as_str().filter(|p|rel(p)&&*p!="."&&local.safe_relation_endpoint(p)) else{continue};
    let id=&x["identity"];if id["volume_id"]!=a.volume_id||!id["file_id"].as_str().is_some_and(word)||!seen.insert(p.to_owned())||!pins.relevant(&path(a.canonical_root,p),id){continue}
    raw.push(json!({"path":p,"kind":"unknown","delivery_form":"unknown","primary_purpose":"unknown","confidence":0.0,"tier":"pending_review","identity":id,"entries":[],"evidence":[]}));
   }
 }
 let scoped_pe=if can_stage{
   let receipt=&recognition["scoped_pe_v117"];
   let scoped=manual_obs["items"].as_array().into_iter().flatten().filter_map(|v|Some((v["path"].as_str()?,&v["identity"]))).collect::<std::collections::BTreeMap<_,_>>();
   let rows=receipt["items"].as_array().filter(|v|v.len()<=128).into_iter().flatten().filter(|v|{
     let Some(p)=v["path"].as_str().filter(|p|p.len()<=2048&&rel(p)&&p.to_ascii_lowercase().ends_with(".exe"))else{return false};
     scoped.get(p).is_some_and(|id|**id==v["identity"])&&["product","publisher","version"].iter().all(|k|v[*k].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)))
   }).collect::<Vec<_>>();
   if matches!(receipt["state"].as_str(),Some("attempted"|"limited")){json!({"state":receipt["state"],"attempted":receipt["attempted"],"eligible":receipt["eligible"],"bytes_read":receipt["bytes_read"],"items":rows})}else{V::Null}
 }else{V::Null};
 // V123 private diagnostics do not participate in staging.
 let pe_diag=if can_stage{sanitize_v123_pe(&recognition["pe_diagnostics_v123"],&manual_obs)}else{V::Null};
 let root_diag=if can_stage{sanitize_v123_root(&recognition["root_review_diagnostics_v123"])}else{V::Null};
 let exclusion_receipt=exclusion_evidence::project(recognition,coverage,scan_status,can_stage);
 let (witness_receipt,witness_links)=observation_witness::project(recognition,scan_status,a.volume_id);
 let mut attribution=observation_attribution::Ledger::new(recognition,&witness_receipt,witness_links,&relation_receipt,&exclusion_receipt,can_stage);
 let can_advance=can_stage&&!blocked&&provider_complete&&exclusion_evidence::filesystem_baseline_complete(coverage)&&!coverage.iter().any(|v|matches!(v["status"].as_str(),Some("depth_limited"|"skipped")));
 // A V124 row must retain exact manual-file choices and complete scope.
 // Never persist a partially projected question or a row with an existing pin.
 let proof=&recognition["root_review_v124"];
 let programs=proof["programs"].as_array().filter(|a|!a.is_empty()&&a.len()<=16);
 let root_boundary_v124=if can_advance&&proof["policy"]=="v124_r2_manual_boundary_axes"&&proof["state"]=="manual_boundary_question"&&proof["selected_primary"].is_null()&&proof["ownership_verified"]==false&&proof["authenticated_publisher"]==false&&proof["root_identity"]["volume_id"]==a.volume_id&&proof.to_string().len()<=65536&&!pins.relevant(a.canonical_root,&proof["root_identity"])&&programs.is_some_and(|xs|xs.iter().all(|x|x["path"].as_str().filter(|p|p.len()<=255&&!p.contains(['/', '\\',':'])&&rel(p)).is_some_and(|p|!pins.relevant(&path(a.canonical_root,p),&x["identity"])&&manual_obs["items"].as_array().is_some_and(|ys|ys.iter().any(|y|y["path"]==p&&y["identity"]==x["identity"]))))){proof.clone()}else{V::Null};
 let status=match scan_status{"canceled"=>"canceled","completed"=>"completed",_=>"failed"};
 let personal_receipt=personal_sidecar(t,recognition,&a,session,rev,can_advance,&manual_obs);
 t.execute("INSERT INTO tasks(id,task_type,status,started_at,finished_at) VALUES(?,'scan',?,datetime('now'),datetime('now'))",params![task,status]).map_err(bad)?;
 t.execute("INSERT INTO scan_sessions(id,task_id,status,mode,resource_tier,rule_engine_hash,started_at,finished_at,summary_json) VALUES(?,?,?,'full',?,?,datetime('now'),datetime('now'),?)",params![session,task,status,a.resource_tier,a.rule_hash,json!({"rule_snapshot_v85":recognition["rule_snapshot_v85"],"suite_declaration_policy_v93":recognition["suite_declaration_policy_v93"],"scan_status":scan_status,"baseline_advanced":can_advance,"source_coverage":recognition["source_coverage"],"filesystem_budget":recognition["filesystem_budget_v53"],"provider_policy":provider_policy,"filesystem_staging_eligible":can_stage,"partial_filesystem_preview":scope_limited,"relation_evidence_v1":relation_receipt,"exclusion_evidence_v1":exclusion_receipt,"manual_observations_v52":manual_obs,"scoped_pe_v117":scoped_pe,"pe_diagnostics_v123":pe_diag,"root_review_diagnostics_v123":root_diag,"root_review_v124":root_boundary_v124,"root_review_v122":if can_advance||recognition["root_review_v122"]["state"]=="unknown"{recognition["root_review_v122"].clone()}else{json!({"state":"unknown","reason":"baseline_not_advanced","ownership_verified":false,"selected_primary":null})},"environment_evidence_v65":if can_advance{recognition["environment_evidence_v65"].clone()}else{V::Null},"resource_evidence_v68":if can_advance{recognition["resource_evidence_v68"].clone()}else{V::Null},"archive_evidence_v71":if can_advance{recognition["archive_evidence_v71"].clone()}else{V::Null},"product_evidence_v70":if can_advance{recognition["product_evidence_v70"].clone()}else{V::Null},"git_evidence_v69":if can_advance{recognition["git_evidence_v69"].clone()}else{V::Null},"jpackage_runtime_evidence_v92":if can_advance{recognition["jpackage_runtime_evidence_v92"].clone()}else{V::Null},"playwright_cache_evidence_v91":if can_advance{recognition["playwright_cache_evidence_v91"].clone()}else{V::Null},"personal_relation_evidence_v102":personal_receipt,"observation_witness_v53":witness_receipt}).to_string()]).map_err(bad)?;
 if prior.is_none(){t.execute("INSERT INTO scan_roots(id,path,volume_id,max_depth,created_at) VALUES(?,?,?,?,datetime('now'))",params![a.root_id,a.canonical_root,a.volume_id,a.depth]).map_err(bad)?;}
 for (i,o) in coverage.iter().enumerate(){let p=field(o,"path")?;let st=field(o,"status")?;let reason=field(o,"reason")?;
  if !rel(p)||!word(reason)||!["completed","excluded","depth_limited","failed","skipped","offline","canceled","partial"].contains(&st){return Err(err("bad coverage path or category"))}
  t.execute("INSERT INTO scan_coverage(id,scan_id,root_id,target_path,status,reason_code) VALUES(?,?,?,?,?,?)",params![format!("{session}-{i}"),session,a.root_id,path(a.canonical_root,p),if st=="partial"{"failed"}else{st},reason]).map_err(bad)?;
 }
 // Explicitly retain the nature of a suite claim independent of bounded
 // relation receipts. A dropped edge must not turn a suite into an ordinary
 // eligible package or leave its children hidden under an unproved owner.
 let suite_targets:std::collections::BTreeSet<&str>=recognition["relations"].as_array().into_iter().flatten().filter(|r|r["kind"]=="parent_child").filter_map(|r|r["to"].as_str()).collect();
 let suite_claim=|r:&V|{
   let facts=r["declared_evidence"].as_array();
   r["path"].as_str().is_some_and(|p|suite_targets.contains(p))||
   ((r["kind"]=="package"||r["reason"]=="suite_scope_incomplete")&&
   (r["reason"]=="verified_common_distribution_and_launcher"||r["reason"]=="suite_scope_incomplete"||
     facts.is_some_and(|f|f.iter().any(|x|x["fact"]=="suite_distribution"&&f.iter().any(|y|y["fact"]=="suite_launcher"&&x["path"]==y["path"])))))
 };
 let claimed:std::collections::BTreeSet<&str>=raw.iter().filter(|r|suite_claim(r)).filter_map(|r|r["path"].as_str()).chain(suite_targets.iter().copied()).collect();
 let parent_packages:std::collections::BTreeSet<&str>=raw.iter().filter(|r|r["kind"]=="package"&&suite_claim(r)).filter_map(|r|r["path"].as_str()).collect();
 let withheld_suites:std::collections::BTreeSet<String>=claimed.into_iter().filter(|p|{
   let n=relation_receipt["edges"].as_array().into_iter().flatten().filter(|r|r["kind"]=="parent_child"&&r["to"]==**p).count();
   !can_advance||relation_receipt["state"]!="complete"||!parent_packages.contains(p)||!(2..=32).contains(&n)
 }).map(str::to_owned).collect();
 let mut published=0usize;let mut deferred_unknown_coverage=0usize;let mut seen=std::collections::BTreeSet::new();
 if can_stage{for row in &raw{
 if (row["reason"]=="local_software_boundary_question_v122"&&!can_advance)||(row["reason"]=="local_software_boundary_question_v124"&&(root_boundary_v124.is_null()||row["root_review_v124"]!=root_boundary_v124||row["path"]!="."||row["kind"]!="unknown"||row["tier"]!="pending_review"||row["delivery_form"]!="unknown"||!row["entries"].as_array().is_some_and(Vec::is_empty)||!row["owner"].is_null()||row["identity"]!=root_boundary_v124["root_identity"])){attribution.deferred(row);deferred_unknown_coverage+=1;continue;}
 let sub=field(row,"path")?;let kind=if withheld_suites.contains(sub){"unknown"}else{field(row,"kind")?};let tier=if withheld_suites.contains(sub){"pending_review"}else{field(row,"tier")?};let delivery=field(row,"delivery_form")?;
 if !rel(sub)||!["app","project","package","learning_collection","cli_tool","script","archive","unknown","component","resource","environment"].contains(&kind)||!["auto_recommended","pending_review","excluded_log"].contains(&tier)||!word(delivery){return Err(err("bad candidate"))}
 // In a partial scope retain only rows in explicitly completed, distinct branches.
 // Do not infer an absent/unique product or a new ownership link from what we could not see.
 if scope_limited && (!local.safe_branch(sub)||row["identity"]["volume_id"]!=a.volume_id
    || !row["identity"]["file_id"].as_str().is_some_and(word)
    || row["entries"].as_array().into_iter().flatten().any(|ep|!ep["path"].as_str().is_some_and(|p|rel(p)&&local.safe_branch(p)))) {
     attribution.deferred(row);deferred_unknown_coverage+=1;continue;
 }
 let mut entries=Vec::new();for ep in row["entries"].as_array().into_iter().flatten(){
  let ep_path=field(ep,"path")?;let role=field(ep,"role")?;
  if !rel(ep_path)||!word(role){return Err(err("bad entry"))}
  let mut item=json!({"path":ep_path,"role":role,"requires_review":true});
  if let Some((v,f,basis))=ep["identity"]["volume_id"].as_str().zip(ep["identity"]["file_id"].as_str()).zip(ep["source_basis"].as_str()).map(|((v,f),b)|(v,f,b)).filter(|(v,f,b)|*v==a.volume_id&&word(v)&&word(f)&&((matches!(*b,"app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut")&&matches!(role,"primary"|"cli"))||(*b=="registry_pe_unique_under_complete_scope"&&matches!(role,"primary"|"cli")&&can_advance&&provider_policy["sources"]["registry"]["status"]=="complete"&&provider_policy["sources"]["pe_version"]["status"]=="complete")||(*b=="registry_pe_same_install_maintenance"&&role=="maintenance"&&can_advance&&provider_policy["sources"]["registry"]["status"]=="complete"&&provider_policy["sources"]["pe_version"]["status"]=="complete"))){
    item["identity"]=json!({"volume_id":v,"file_id":f});item["source_basis"]=json!(basis);
  }
  if ep["created_by"]=="rule_pack"&&row["reason"]=="imported_rule_proposal"{
    let (v,f)=ep["identity"]["volume_id"].as_str().zip(ep["identity"]["file_id"].as_str()).filter(|(v,f)|*v==a.volume_id&&word(v)&&word(f)).ok_or_else(||err("bad imported entry identity"))?;
    if sub!="."&&!ep_path.strip_prefix(sub).is_some_and(|x|x.starts_with('/')){return Err(err("imported entry outside candidate"))}
    item["identity"]=json!({"volume_id":v,"file_id":f});item["source_basis"]=json!("rule_pack_observed_identity");item["created_by"]=json!("rule_pack");
  }
  entries.push(item);
 }
 let primary=entries.iter().find(|v|v["role"]=="primary").and_then(|p|p["path"].as_str()).unwrap_or("");
 let canonical=path(a.canonical_root,sub);let ck=hash(&format!("path:{canonical}|{primary}"));if !seen.insert(ck.clone()){return Err(err("duplicate candidate key"))}
 let score=row["confidence"].as_f64().filter(|f|(0.0..=1.0).contains(f)).ok_or_else(||err("bad confidence"))?;
 let fid=row.get("identity").and_then(|i|i["volume_id"].as_str().zip(i["file_id"].as_str())).filter(|(v,f)|word(v)&&word(f)).map(|(v,f)|json!({"volume_id":v,"file_id":f}));
 let owner=row.get("owner").and_then(V::as_str).filter(|p|rel(p)&&*p!=sub&&!withheld_suites.contains(*p)&&(!scope_limited||local.safe_branch(p)));
 let mut next=json!({"scope_projection":recognition["native_projection"],"root_id":a.root_id,"owner":owner,"identity":fid,"path":sub,"kind":kind,"delivery_form":delivery,"entries":entries,"primary_purpose":row["primary_purpose"].as_str().filter(|v|word(v)).unwrap_or("unknown"),"decision_evidence_digest":row["decision_evidence_digest"].as_str().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))});
 if row["reason"]=="local_software_boundary_question_v122" && sub=="." && kind=="unknown" && delivery=="unknown" && tier=="pending_review" && can_advance &&
    row["entries"].as_array().is_some_and(Vec::is_empty) && row["owner"].is_null() && row["root_review_v122"]["state"]=="boundary_question" && row["root_review_v122"]["root_identity"]==row["identity"] &&
    row["root_review_v122"]==recognition["root_review_v122"] && row["root_review_v122"].to_string().len()<=65536 {
    next["root_review_v122"]=row["root_review_v122"].clone();
 }
 if row["reason"]=="local_software_boundary_question_v124"{next["root_review_v124"]=root_boundary_v124.clone();}
 if suite_claim(row){next["suite_claim_v93"]=json!(true);if withheld_suites.contains(sub){next["suite_evidence_incomplete"]=json!(true);}}
 if let Some(state)=row["source_declaration_state_v111"].as_str().filter(|s|matches!(*s,"ambiguous"|"unavailable"|"local_statement")){
   next["source_declaration_state_v111"]=json!(state);
   if state=="ambiguous" && row["withheld_source_context_v112"].is_object(){
    let raw=&row["withheld_source_context_v112"];
    let reason=raw["reason"].as_str().filter(|s|matches!(*s,"incomplete_observation"|"competing_statements"|"unverified_side_document"|"needs_review"));
    if let (Some(reason),Some(ds))=(reason,raw["documents"].as_array().filter(|a|!a.is_empty()&&a.len()<=16)){
     let permitted=|r:&str|matches!(r,"not_fully_read"|"portable_official"|"self_deployed"|"independent_cli"|"unresolved_source_wording"|"neutral_metadata"|"repack_statement"|"suite_statement"|"other_text_not_verified");
     let clean=ds.iter().filter_map(|x|{let p=x["path"].as_str().filter(|p|rel(p)&&p.rsplit_once('/').map_or(".",|(b,_)|b)==sub)?;
      Some(json!({"path":p,"role":x["role"].as_str().filter(|r|permitted(r))?}))}).collect::<Vec<_>>();
     if clean.len()==ds.len(){next["withheld_source_context_v112"]=json!({"reason":reason,"documents":clean});}
    }
   }
   if state=="local_statement"&&row["source_claim_v111"]["policy"]=="local_source_declaration_v111_r2"&&row["source_claim_v111"]["path"]==sub&&row["source_claim_v111"].to_string().len()<=65536{
     next["source_claim_v111"]=row["source_claim_v111"].clone();
   }
 }

 if matches!(row["reason"].as_str(),Some("verified_static_component_projection"|"verified_distribution_component_projection"))&&kind=="component"&&tier=="excluded_log"&&owner.is_some(){next["verified_component_projection"]=json!(true);}
 if let Some(target)=row["distribution_owner"].as_str().filter(|p|rel(p)&&*p!=sub&&(!scope_limited||local.safe_branch(p))){next["distribution_owner"]=json!(target);}
 if row["reason"]=="verified_distribution_record_member"&&kind=="component"&&tier=="excluded_log"&&next["distribution_owner"].is_string(){next["verified_distribution_member_projection"]=json!(true);}
 if row["reason"]=="verified_distribution_record_anchor"&&kind=="resource"&&tier=="excluded_log"{next["distribution_record_anchor"]=json!(true);}
 let previous:Option<String>=if let Some((_,_,Some(old)))=&prior{t.query_row("SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND candidate_key=?",params![old,ck],|r|r.get(0)).optional().map_err(bad)?}else{None};
 let imported=row["evidence"].as_array().is_some_and(|a|a.iter().any(|e|e["source"]=="pack"));
 let rule_conflict=imported&&row["reason"]=="rule_conflict";
 if imported&&matches!(row["reason"].as_str(),Some("imported_rule_proposal"|"rule_conflict")){next["rule_pack_proposal"]=json!(true);next["rule_snapshot_hash"]=json!(a.rule_hash);}
 if rule_conflict{next["rule_conflict"]=json!(true);}
 let conflict=rule_conflict||previous.as_ref().and_then(|v|serde_json::from_str::<V>(v).ok()).is_some_and(|old|old["identity"].is_null()||next["identity"].is_null()||old["identity"]!=next["identity"]);
 let has_direct=next["entries"].as_array().is_some_and(|eps|eps.iter().any(|e|matches!(e["source_basis"].as_str(),Some("app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut"))));
 let mut tier=if conflict||(scope_limited&&tier=="auto_recommended"&&!has_direct){"pending_review"}else{tier};
 let mut change=if conflict{"conflict"}else if previous.as_ref().is_some_and(|v|serde_json::from_str::<V>(v).ok().is_some_and(|a|a.get("suggested_kind").unwrap_or(&a["kind"])!=&next["kind"]||a["delivery_form"]!=next["delivery_form"])){"reclassified"}else if previous.is_some(){"updated"}else{"new"};
 pins.apply(&canonical,&mut next,&mut tier,&mut change);
 let mut ev=Vec::new();for e in row["evidence"].as_array().into_iter().flatten(){
   let rule=field(e,"rule")?;let src=field(e,"source")?;if !word(rule)||!word(src){return Err(err("bad provenance"))}
   let mut evidence=json!({"rule":rule,"source":src});
   if src=="pack"&&imported{
     let pack=field(e,"pack_id")?;let version=field(e,"pack_version")?;let digest=field(e,"manifest_sha256")?;
     let kind=field(e,"kind")?;let delivery=field(e,"delivery")?;
     let conf=e["confidence"].as_f64().filter(|f|(0.0..=1.0).contains(f)).ok_or_else(||err("bad pack confidence"))?;
     if !word(pack)||!word(version)||!word(kind)||!word(delivery)||!recognition["rule_snapshot_v85"]["packs"].as_array().is_some_and(|a|a.iter().any(|p|p["pack_id"]==pack&&p["version"]==version&&p["manifest_sha256"]==digest)){return Err(err("bad pack provenance"))}
     evidence=json!({"rule":rule,"source":src,"pack_id":pack,"pack_version":version,"manifest_sha256":digest,"kind":kind,"delivery":delivery,"confidence":conf});
   }
   ev.push(evidence);
 }
 let id=hash(&format!("stage:{session}|{ck}"));
 t.execute("INSERT INTO discovery_candidates(id,scan_id,candidate_key,change_type,proposed_asset_json,confidence,tier,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,datetime('now'))",params![id,session,ck,change,next.to_string(),score,tier,json!(ev).to_string()]).map_err(bad)?;
 attribution.published(&next,tier);published+=1;
 }if can_advance{t.execute("UPDATE scan_roots SET last_baseline_scan_id=? WHERE id=?",params![session,a.root_id]).map_err(bad)?;}}
 t.execute("UPDATE scan_sessions SET summary_json=json_set(summary_json,'$.deferred_unknown_coverage',?,'$.published_candidates',?,'$.observation_attribution_v55',json(?)) WHERE id=?",params![deferred_unknown_coverage,published,attribution.receipt(&witness_receipt).to_string(),session]).map_err(bad)?;
 let updated=t.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=datetime('now') WHERE id=1 AND global_revision=? AND global_revision<9223372036854775807",[rev]).map_err(bad)?;
 if updated!=1{return Err(err("ERR_STALE_REVISION"))}Ok(json!({"scan_id":session,"published_candidates":published,"deferred_unknown_coverage":deferred_unknown_coverage,"partial_filesystem_preview":scope_limited,"relation_evidence_state":relation_receipt["state"],"relation_evidence_withheld":relation_receipt["withheld"],"exclusion_evidence_state":exclusion_receipt["state"],"exclusion_evidence_withheld":exclusion_receipt["withheld"],"observation_witness_state":witness_receipt["state"],"observation_witness_withheld":witness_receipt["withheld"],"provider_baseline_eligible":provider_complete,"filesystem_staging_eligible":can_stage,"baseline_advanced":can_advance,"global_revision":rev+1,"assets_created":0}))
}
/// A separate, empty in-memory database for a scoped scanner to try the **actual**
/// catalog v2 DDL. An existing production catalog must be opened by lpm-core, not here.
pub fn synthetic_memory_catalog()->R<Connection>{
 let mut c=Connection::open_in_memory().map_err(bad)?;
 c.pragma_update(None,"foreign_keys",1).map_err(bad)?;
 let t=c.transaction().map_err(bad)?;
 t.execute_batch(include_str!("../schema/001.sql")).map_err(bad)?;
 t.execute_batch(include_str!("../schema/002.sql")).map_err(bad)?;
 t.commit().map_err(bad)?;Ok(c)
}
/// Read-only public model for a pending native discovery session. Page limit 100,
/// stable sort, no private evidence bodies / path in normal CLI display.
pub fn page(c:&Connection,session:&str,offset:usize,limit:usize)->R<V>{
 if !word(session)||limit==0||limit>100||offset>1000000{return Err(err("ERR_VALIDATION"))}
 let tx=c.unchecked_transaction().map_err(bad)?;
 let status:String=tx.query_row("SELECT status FROM scan_sessions WHERE id=?",[session],|r|r.get(0)).optional().map_err(bad)?.ok_or_else(||err("ERR_NOT_FOUND"))?;
 let count:usize=tx.query_row("SELECT count(*) FROM discovery_candidates WHERE scan_id=? AND review_state='unreviewed'",[session],|r|r.get(0)).map_err(bad)?;
 let mut objects=Vec::new();{
 let mut stmt=tx.prepare("SELECT id,tier,change_type,proposed_asset_json,evidence_json FROM discovery_candidates WHERE scan_id=? AND review_state='unreviewed' ORDER BY candidate_key,id LIMIT ? OFFSET ?").map_err(bad)?;
 let mut rows=stmt.query(params![session,limit,offset]).map_err(bad)?;
 while let Some(row)=rows.next().map_err(bad)?{let prop:V=serde_json::from_str(&row.get::<_,String>(3).map_err(bad)?).map_err(bad)?;
 objects.push(json!({"id":row.get::<_,String>(0).map_err(bad)?,"tier":row.get::<_,String>(1).map_err(bad)?,"change_type":row.get::<_,String>(2).map_err(bad)?,"kind":prop["kind"],"entry_count":prop["entries"].as_array().map_or(0,Vec::len),"source_rules":serde_json::from_str::<V>(&row.get::<_,String>(4).map_err(bad)?).map_err(bad)?}));}}
 tx.commit().map_err(bad)?;Ok(json!({"session":session,"status":status,"total_pending":count,"items":objects,"next_offset":if offset+limit<count{Some(offset+limit)}else{None}}))
}
/// For use only on a **fresh, explicitly isolated** test/private evidence database.
/// No implicit upgrade and no adding extra tables to the user's production catalog.
pub fn init_combined(c:&mut Connection)->R<()>{
 let n:i64=c.query_row("SELECT count(*) FROM sqlite_master",[],|r|r.get(0)).map_err(bad)?;if n!=0{return Err(err("this initializer only supports empty private evidence state"))}
 c.pragma_update(None,"foreign_keys",1).map_err(bad)?;pandian_history_lab::init_connection(c)?;
 let t=c.transaction().map_err(bad)?;t.execute_batch(include_str!("../schema/001.sql")).map_err(bad)?;t.execute_batch(include_str!("../schema/002.sql")).map_err(bad)?;t.commit().map_err(bad)
}
pub fn ingest_combined(c:&mut Connection,a:Scope<'_>,session:&str,scan:&V,recognition:&V,revision:i64)->R<V>{
 let k=a.root_id.to_owned();
 let status=field(&scan["run"],"status")?;let coverage=scan["coverage"].as_array().ok_or_else(||err("missing coverage"))?;
 let mut receipt=None;
 let (provider_baseline_eligible,_)=provider_policy::assess(recognition)?;
 let history=pandian_history_lab::ingest_with_coverage_policy(c,&k,scan,recognition,provider_baseline_eligible,|tx|{
  receipt=Some(publish_tx(tx,a,session,status,coverage,recognition,revision)?);Ok(())
 })?;
 Ok(json!({"history":history,"native":receipt}))
}

#[cfg(test)]
#[test]
fn independent_pin_schema_requires_prior_migrations_and_rejects_future(){
    let c=Connection::open_in_memory().unwrap();c.execute_batch("CREATE TABLE schema_migrations(version INTEGER,name TEXT,applied_at TEXT)").unwrap();
    for sql in [include_str!("../../../../migrations/020.sql"),include_str!("../../../../migrations/021.sql"),include_str!("../../../../migrations/022.sql")]{c.execute_batch(sql).unwrap();}
    assert!(!supports_discovery_catalog(&c,23));c.execute_batch(include_str!("../../../../migrations/023.sql")).unwrap();
    assert!(supports_discovery_catalog(&c,23));assert!(!supports_discovery_catalog(&c,24));c.execute_batch("DROP INDEX idx_provisional_independent_pin_object").unwrap();assert!(!supports_discovery_catalog(&c,23));
}

//! V99: read-only priority questions from the exact latest observed scan.
//! No inference of ownership, no new filesystem read or write, no rule creation.
use super::*;
const MAX_CANDIDATES:i64=5_000;
const MAX_CANDIDATE_BYTES:i64=48*1024*1024;
const MAX_OVERRIDES:i64=4096;
const MAX_OVERRIDE_BYTES:i64=8*1024*1024;
const MAX_RELATION_BYTES:i64=4*1024*1024;
const MAX_RELATED:usize=8;
const MAX_LINK_VISITS:usize=100_000;
const MAX_LINK_SERIALIZED_BYTES:usize=16*1024*1024;
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub(super) struct Query{
 session_id:String,root_id:String,expected_revision:i64,
 #[serde(default="default_page")]page:usize,#[serde(default="default_size")]page_size:usize,
 #[serde(default)]include_local_labels:bool,
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub(super) struct Validate{
 session_id:String,root_id:String,expected_revision:i64,question_id:String,receipt_digest:String,
 #[serde(default)]include_local_labels:bool,
}
fn digest(v:&Value)->String{hash(&v.to_string())}
fn hex(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
fn physical(v:&Value)->Option<(String,String)>{
 let a=v["volume_id"].as_str().filter(|s|token(s))?;
 let b=v["file_id"].as_str().filter(|s|token(s))?;
 if v.as_object()?.len()!=2{return None}
 Some((a.to_owned(),b.to_owned()))
}
#[derive(Default)]
struct Counts{considered_open:usize,answered_open:usize,unknown:usize,ordinary:usize,protected_stale:usize}
impl Counts{fn public(&self)->Value{json!({"considered_open":self.considered_open,"answered_or_locked":self.answered_open,"needs_more_evidence":self.unknown,"ordinary_recommended_not_asked":self.ordinary,"stale_manual_projection_needs_rescan":self.protected_stale})}}
struct Raw{id:String,path:String,value:Value,source_hash:String,score:f64,tier:String,change:String}
struct Collection{state:&'static str,reason:&'static str,relation_state:&'static str,counts:Counts,questions:Vec<Value>,candidate_count:i64}
impl Collection{
 fn blank(state:&'static str,reason:&'static str,n:i64)->Self{Self{state,reason,relation_state:"not_evaluated",counts:Counts::default(),questions:vec![],candidate_count:n}}
 fn response(&self,p:&Query,revision:i64)->Result<Value>{
  let offset=pages(p.page,p.page_size)?;
  Ok(json!({"session_id":p.session_id,"root_id":p.root_id,"revision":revision,"state":self.state,"reason":self.reason,"relation_state":self.relation_state,
  "page":p.page,"page_size":p.page_size,"total_questions":self.questions.len(),"has_more":offset.saturating_add(p.page_size)<self.questions.len(),
  "items":self.questions.iter().skip(offset).take(p.page_size).collect::<Vec<_>>(),"candidate_count":self.candidate_count,"counts":self.counts.public(),
  "budget":{"max_candidates_per_scope":MAX_CANDIDATES,"max_candidate_receipt_bytes":MAX_CANDIDATE_BYTES,"max_page":MAX_PAGE,"max_relation_link_visits":MAX_LINK_VISITS,"max_serialized_relation_receipt_bytes":MAX_LINK_SERIALIZED_BYTES},
  "ordering":"priority_band_then_distinct_evidence_linked_candidates_desc_then_candidate_id",
  "pure_read":true,"physical_evidence":"recorded_in_selected_scan_not_live_reopened","unknown_is_not_rejected":true,"auto_create_rule":false,"auto_enable_rule":false,"learning_suggestions":"separate_read_only_query"}))
 }
}
// This is the existing physical user override record, not a new decision.
fn valid_pin_payload(v:&Value)->bool{
 use std::path::{Path,Component};
 let safe=|s:&str|Path::new(s).is_absolute()&&!s.starts_with("//")&&!s.starts_with("\\\\")&&!s.chars().any(char::is_control)&&s.len()<=32760&&!Path::new(s).components().any(|x|matches!(x,Component::ParentDir|Component::CurDir));
 v.as_object().is_some_and(|o|o.len()==8)&&v["format"]=="manual_pin_v52"&&physical(&v["identity"]).is_some()&&v["kind"].as_str().is_some_and(|k|candidate_kind(k)==k)&&v["independent"].is_boolean()&&v["path"].as_str().is_some_and(safe)&&v["suggestion"].is_object()&&v["scan_id"].as_str().is_some_and(token)&&v["candidate_id"].as_str().is_some_and(token)
}
fn pinned(c:&Connection)->Result<BTreeSet<(String,String)>>{
 let(n,bytes):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(payload_json AS BLOB))),0) FROM user_overrides",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 if n>MAX_OVERRIDES||bytes>MAX_OVERRIDE_BYTES{return Err(err("ERR_READ_BUDGET"))}
 let mut q=c.prepare("SELECT scope_type,scope_value,override_kind,payload_json FROM user_overrides ORDER BY id").map_err(db)?;
 let mut rows=q.query([]).map_err(db)?;let mut out=BTreeSet::new();
 while let Some(r)=rows.next().map_err(db)?{
  let (scope,key,k,raw):(String,String,String,String)=(r.get(0).map_err(db)?,r.get(1).map_err(db)?,r.get(2).map_err(db)?,r.get(3).map_err(db)?);
  let v=object(&raw,256*1024)?;let id=physical(&v["identity"]).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
  if scope!="file_id"||k!="force_kind"||!valid_pin_payload(&v)||key!=format!("{}:{}",id.0,id.1)||!out.insert(id){return Err(err("ERR_READ_INCOMPATIBLE"))}
 }
 Ok(out)
}
// Active explicit V76 relation only; never infer from names or path prefixes.
fn bundled(c:&Connection)->Result<BTreeSet<(String,String)>>{
 let sql="FROM asset_relations r JOIN assets p ON p.id=r.source_asset_id JOIN assets a ON a.id=r.target_asset_id JOIN deployments d ON d.asset_id=a.id WHERE r.relation_type='bundled_component' AND r.link_mechanism='explicit' AND r.created_by='user' AND a.archive_status='active' AND p.archive_status='active' AND d.is_archived=0";
 let(n,bytes):(i64,i64)=c.query_row(&format!("SELECT count(*),COALESCE(sum(length(CAST(r.evidence_json AS BLOB))),0) {sql}"),[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 if n>MAX_OVERRIDES||bytes>MAX_OVERRIDE_BYTES{return Err(err("ERR_READ_BUDGET"))}
 let mut q=c.prepare(&format!("SELECT r.source_asset_id,r.target_asset_id,r.evidence_json,d.id,d.volume_id,d.root_dir_file_id {sql}")).map_err(db)?;
 let mut rows=q.query([]).map_err(db)?;let mut out=BTreeSet::new();
 while let Some(r)=rows.next().map_err(db)?{
  let(parent,child,raw,dep):(String,String,String,String)=(r.get(0).map_err(db)?,r.get(1).map_err(db)?,r.get(2).map_err(db)?,r.get(3).map_err(db)?);
  let (vol,fid):(Option<String>,Option<String>)=(r.get(4).map_err(db)?,r.get(5).map_err(db)?);
  let v=object(&raw,256*1024)?;
  if v["format"]=="explicit_component_v76"&&v["parent"]["asset_id"]==parent&&v["child_asset_id"]==child&&v["child_deployment_id"]==dep{
   if let Some(id)=physical(&v["scope"]["identity"]){if Some(id.0.as_str())==vol.as_deref()&&Some(id.1.as_str())==fid.as_deref(){out.insert(id);}}
  }
 }
 Ok(out)
}
type EdgeMap=BTreeMap<String,BTreeSet<(String,String,String)>>;
// Same-scan public relation source. No new relationship inference.
fn relations(c:&Connection,sid:&str)->Result<(&'static str,EdgeMap)>{
 let (present,raw):(Option<i64>,Option<String>)=c.query_row("SELECT length(CAST(x AS BLOB)),CASE WHEN length(CAST(x AS BLOB))<=?2 THEN x END FROM (SELECT json_extract(summary_json,'$.relation_evidence_v1') x FROM scan_sessions WHERE id=?1)",rusqlite::params![sid,MAX_RELATION_BYTES],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 if present.is_none(){return Ok(("not_recorded",EdgeMap::new()))}
 let v=object(raw.as_deref().ok_or_else(||err("ERR_READ_BUDGET"))?,MAX_RELATION_BYTES as usize)?;
 if v["version"]!=1||v["producer"]!="same_scan_observed"{return Err(err("ERR_READ_INCOMPATIBLE"))}
 let state=match text(&v,"state"){"complete"=>"complete","partial"=>"partial","unavailable"=>"unavailable",_=>return Err(err("ERR_READ_INCOMPATIBLE"))};
 let a=v["edges"].as_array().filter(|a|a.len()<=10000).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 if v["withheld"].as_u64().and_then(|n|n.checked_add(a.len() as u64))!=v["total_recognized"].as_u64(){return Err(err("ERR_READ_INCOMPATIBLE"))}
 let mut out=EdgeMap::new();
 for e in a{
  let x=inherit(e,"from").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;let y=inherit(e,"to").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;let k=text(e,"kind");
  if !matches!(k,"bundled_component"|"uses_resource"|"uses_environment"|"worktree_of"|"archive_of"|"workspace_member"|"parent_child"|"course_chapter"|"deployment_of"|"distribution_member")||x==y{return Err(err("ERR_READ_INCOMPATIBLE"))}
  out.entry(x.into()).or_default().insert((y.into(),k.into(),"from".into()));
  out.entry(y.into()).or_default().insert((x.into(),k.into(),"to".into()));
 }
 Ok((state,out))
}
fn collect(c:&Connection,p:&Query,revision:i64)->Result<Collection>{
 require_rev(Some(p.expected_revision),revision)?;
 pages(p.page,p.page_size)?;
 let (s,r,_)=context(c,&p.session_id,Some(&p.root_id))?;let r=r.ok_or_else(||err("ERR_SCOPE_UNAVAILABLE"))?;
 let (n,bytes):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(proposed_asset_json AS BLOB))+length(CAST(evidence_json AS BLOB))),0) FROM discovery_candidates WHERE scan_id=?",[&s.id],|row|Ok((row.get(0)?,row.get(1)?))).map_err(db)?;
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND v.root_id=?) ORDER BY s.rowid DESC LIMIT 1",[&r.id],|r|r.get(0)).optional().map_err(db)?;
 let busy:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN('queued','running','paused','canceling'))",[],|r|r.get(0)).map_err(db)?;
 let cov=coverage(c,&s,Some(&r.id))?;
 if busy{return Ok(Collection::blank("needs_rescan","scan_in_progress",n))}
 if r.anonymous||!r.enabled{return Ok(Collection::blank("needs_rescan","scope_not_local_or_disabled",n))}
 if latest.as_deref()!=Some(&s.id)||r.last.as_deref()!=Some(&s.id){return Ok(Collection::blank("needs_rescan","not_latest_complete_scope",n))}
 if s.status!="completed"||s.advanced!=Some(true)||s.filesystem_coverage_complete!=Some(true)||cov["segments_not_fully_covered"]!=0||cov["reported_records"].as_i64().unwrap_or(0)==0||s.recognition_gate["blocks_staging"]==true{
  return Ok(Collection::blank("needs_rescan","incomplete_or_unknown_scope",n))
 }
 if n>MAX_CANDIDATES||bytes>MAX_CANDIDATE_BYTES{return Ok(Collection::blank("budget_limited","choose_smaller_scope_for_complete_ranking",n))}
 let oversized:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM discovery_candidates WHERE scan_id=? AND (length(CAST(proposed_asset_json AS BLOB))>262144 OR length(CAST(evidence_json AS BLOB))>65536))",[&s.id],|r|r.get(0)).map_err(db)?;
 if oversized{return Ok(Collection::blank("budget_limited","candidate_receipt_over_budget",n))}
 let volume:Option<String>=c.query_row("SELECT volume_id FROM scan_roots WHERE id=?",[&r.id],|r|r.get(0)).map_err(db)?;
 let Some(volume)=volume.filter(|s|token(s))else{return Ok(Collection::blank("needs_rescan","missing_scope_physical_identity",n))};
 let pins=match pinned(c){Ok(v)=>v,Err(_)=>return Ok(Collection::blank("needs_rescan","manual_lock_evidence_unavailable",n))};
 let bundled=match bundled(c){Ok(v)=>v,Err(_)=>return Ok(Collection::blank("needs_rescan","formal_relation_evidence_unavailable",n))};
 let (relation_state,edges)=match relations(c,&s.id){Ok(v)=>v,Err(_)=>("unavailable",EdgeMap::new())};
 let show=p.include_local_labels;
 // Reuse existing sanitized DTO: same reviewability, evidence, roles and
 // privacy semantics, instead of a second independent recognition decision.
 let f=Filter{review_state:Some("open".into()),include_local_labels:show,..Default::default()};
 let public=query_rows(c,&s,Some(&r),&f,Some("id"),0,MAX_CANDIDATES as usize,&BTreeSet::new(),None,false,false,false,revision)?;
 let mut by_id:BTreeMap<String,Value>=public.rows.into_iter().map(|v|(text(&v,"id").to_owned(),v)).collect();
 let mut raw=BTreeMap::<String,Raw>::new();let mut by_path=BTreeMap::<String,String>::new();let mut by_physical=BTreeMap::<(String,String),Vec<String>>::new();
 {
 let mut q=c.prepare("SELECT id,proposed_asset_json,evidence_json,confidence,tier,change_type FROM discovery_candidates WHERE scan_id=? ORDER BY id").map_err(db)?;
 let mut a=q.query([&s.id]).map_err(db)?;
 while let Some(row)=a.next().map_err(db)?{
  let id:String=row.get(0).map_err(db)?;let props:String=row.get(1).map_err(db)?;let ev:String=row.get(2).map_err(db)?;
  let v=object(&props,256*1024)?;let path=inherit(&v,"path").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?.to_owned();
  if !token(&id){return Err(err("ERR_READ_INCOMPATIBLE"))}
  if v["scope_projection"]=="recognition_v1"&&v["root_id"]==r.id{if let Some(key)=physical(&v["identity"]){if key.0==volume{if by_path.insert(path.clone(),id.clone()).is_some(){return Err(err("ERR_READ_INCOMPATIBLE"))}by_physical.entry(key).or_default().push(id.clone());}}}
  raw.insert(id.clone(),Raw{id,path,value:v,source_hash:digest(&json!([props,ev])),score:row.get(3).map_err(db)?,tier:row.get(4).map_err(db)?,change:row.get(5).map_err(db)?});
 }
 }
 // Only current projection's explicitly recorded owner references. No
 // sibling/path-prefix/name/hash matching as a proxy for ownership.
 let mut declared=EdgeMap::new();
 for x in raw.values().filter(|x|by_path.get(&x.path)==Some(&x.id)){if let Some(y)=inherit(&x.value,"owner").filter(|v|*v!=x.path){
  declared.entry(x.path.clone()).or_default().insert((y.into(),"candidate_owner_hint".into(),"from".into()));
  declared.entry(y.into()).or_default().insert((x.path.clone(),"candidate_owner_hint".into(),"to".into()));
 }}
 let mut out=Collection{state:"complete",reason:"latest_complete_scope",relation_state,counts:Counts::default(),questions:vec![],candidate_count:n};
 let (mut visits,mut link_bytes)=(0usize,0usize);
 for (id,mut row) in std::mem::take(&mut by_id){
  out.counts.considered_open+=1;
  let x=raw.get(&id).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
  let physical=physical(&x.value["identity"]);
  // Respect live user overrides even when the current candidate projection
  // predates an explicit answer. An undone projected pin is stale, not a new answer.
  if physical.as_ref().is_some_and(|id|pins.contains(id)||bundled.contains(id))||row["manually_classified_for_scan"]==true{
   out.counts.answered_open+=1;continue
  }
  if x.value["manual_decision"]["state"]=="retained_same_identity"{out.counts.protected_stale+=1;continue}
  if row["reviewable"]!=true||x.value["distribution_record_anchor"]==true||x.value["suite_evidence_incomplete"]==true||x.value["scope_projection"]!="recognition_v1"||x.value["root_id"]!=r.id{
   out.counts.unknown+=1;continue
  }
  let Some(phys)=physical.filter(|id|id.0==volume)else{out.counts.unknown+=1;continue};
  let Some(receipt)=x.value["decision_evidence_digest"].as_str().filter(|s|hex(s))else{out.counts.unknown+=1;continue};
  if x.tier!="pending_review"&&x.change!="conflict"{out.counts.ordinary+=1;continue}
  let attempts=edges.get(&x.path).map_or(0,BTreeSet::len).saturating_add(declared.get(&x.path).map_or(0,BTreeSet::len)).saturating_add(by_physical.get(&phys).map_or(0,Vec::len));
  visits=visits.saturating_add(attempts);if visits>MAX_LINK_VISITS{return Ok(Collection::blank("budget_limited","relation_aggregation_over_budget",n))}
  let mut related=BTreeSet::<(String,String,String)>::new();
  for map in [&edges,&declared]{if let Some(a)=map.get(&x.path){for (path,kind,dir) in a{if let Some(other)=by_path.get(path).filter(|v|*v!=&id){related.insert((other.clone(),kind.clone(),dir.clone()));}}}}
  if let Some(same)=by_physical.get(&phys){for other in same.iter().filter(|a|*a!=&id){related.insert((other.clone(),"same_observed_physical_identity".into(),"alias".into()));}}
  link_bytes=link_bytes.saturating_add(serde_json::to_vec(&related).map_err(|_|err("ERR_READ_INCOMPATIBLE"))?.len());
  if link_bytes>MAX_LINK_SERIALIZED_BYTES{return Ok(Collection::blank("budget_limited","relation_aggregation_over_budget",n))}
  let impact=related.iter().map(|(id,_,_)|id).collect::<BTreeSet<_>>().len();
  let ownership_signal=related.iter().any(|(_,kind,_)|matches!(kind.as_str(),"candidate_owner_hint"|"parent_child"|"bundled_component"|"distribution_member"|"course_chapter"|"same_observed_physical_identity"));
  let entry_count=row["entries"].as_array().map(|es|es.iter().filter(|e|matches!(text(e,"role"),"primary"|"secondary")).count()).unwrap_or(0);
  let mut reasons=vec![];
  if x.value["manual_decision"]["state"]=="prior_path_identity_changed"{reasons.push("old_path_new_physical_object")}
  if x.value["rule_conflict"]==true{reasons.push("mutually_exclusive_rule_evidence")}
  if x.change=="conflict"&&reasons.is_empty(){reasons.push("catalog_suggestion_conflict")}
  let band=if !reasons.is_empty(){1}else if ownership_signal||entry_count>1{
   if ownership_signal{reasons.push("recorded_membership_or_identity_link")}
   if entry_count>1{reasons.push("multiple_entry_hints")}
   2
  }else{
   if x.value["root_review_v122"]["state"]=="boundary_question"{reasons.push("software_boundary_needs_user_confirmation")}
   if x.value["root_review_v124"]["state"]=="manual_boundary_question"{reasons.push("manual_software_boundary_requires_selection")}
   if row["kind"]=="unknown"{reasons.push("unknown_classification")}
   if row["delivery_form"]=="unknown"{reasons.push("unknown_delivery")}
   if x.score.is_finite()&&x.score<0.65{reasons.push("low_rule_confidence_not_probability")}
   if reasons.is_empty(){reasons.push("open_pending_review")}
   3
  };
  let links=related.iter().take(MAX_RELATED).filter_map(|(other,kind,direction)|raw.get(other).map(|o|json!({"candidate_id":o.id,"location_ref":hash(&format!("scope-location\0{}\0{}",s.id,o.path)),"label":safe_label(&o.path,show),"kind":kind,"direction":direction,"user_confirmed":false}))).collect::<Vec<_>>();
  let question_id=digest(&json!(["review-question-v99",&s.id,&r.id,&id,phys,receipt,x.source_hash]));
  let receipt_digest=digest(&json!(["review-question-receipt-v99",&question_id,revision,band,reasons,related]));
  row["relative_path"]=if show{json!(x.path)}else{Value::Null};
  if show && x.path=="." && x.value["root_review_v122"]["policy"]=="v122_r4_current_two_axes" {
   let root_path:String=c.query_row("SELECT path FROM scan_roots WHERE id=?",[&r.id],|v|v.get(0)).map_err(db)?;
   if let Some(label)=root_path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|v|!v.is_empty()&&v.len()<=256&&!v.chars().any(char::is_control)){row["display_name"]=json!(label);}
   let pe=x.value["root_review_v122"]["pe_claims"].as_array().filter(|a|a.len()<=8).into_iter().flatten().filter_map(|v|Some(json!({"label":v["path"].as_str().filter(|p|!p.contains(['/', '\\'])&&p.len()<=255&&!p.chars().any(char::is_control))?,"product":v["product"].as_str().filter(|p|p.len()<=256&&!p.chars().any(char::is_control))?,"version":v["version"].as_str().filter(|p|p.len()<=64&&!p.chars().any(char::is_control))?,"verified_role":false}))).collect::<Vec<_>>();
   row["local_boundary_pe_clues"]=json!(pe);
  }

  let v124=&x.value["root_review_v124"];
  let manual_question=x.path=="."&&v124["policy"]=="v124_r2_manual_boundary_axes"&&v124["state"]=="manual_boundary_question";
  if !v124.is_null()&&!manual_question{out.counts.protected_stale+=1;continue}
  if manual_question{
   let Some(programs)=v124["programs"].as_array().filter(|a|!a.is_empty()&&a.len()<=16)else{out.counts.unknown+=1;continue};
   if programs.iter().any(|p|self::physical(&p["identity"]).is_some_and(|id|pins.contains(&id)||bundled.contains(&id))){out.counts.answered_open+=1;continue}
   let mut targets=vec![];
   if show{
    let root_path:String=c.query_row("SELECT path FROM scan_roots WHERE id=?",[&r.id],|v|v.get(0)).map_err(db)?;
    if let Some(label)=root_path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|v|!v.is_empty()&&v.len()<=256&&!v.chars().any(char::is_control)){row["display_name"]=json!(label);}
    for p in programs{
     let Some(label)=p["path"].as_str().filter(|p|!p.is_empty()&&p.len()<=255&&!p.contains(['/', '\\',':'])&&!p.chars().any(char::is_control)&&p.to_ascii_lowercase().ends_with(".exe"))else{continue};
     let clean=|k:&str|p["claim"][k].as_str().filter(|s|!s.is_empty()&&s.len()<=64&&!s.chars().any(char::is_control)).map(str::to_owned);
     let id=format!("manual-{}",hash(&format!("manual-target:{}|{}",s.id,label)));
     targets.push(json!({"label":label,"manual_target_id":id,"product":clean("product"),"version":clean("version"),"claim_available":p["claim"].is_object(),"structural_pe_observed":true,"verified_role":false}));
    }
    if targets.len()!=programs.len(){out.counts.unknown+=1;continue}
   }
   row["manual_boundary_v124"]=json!({"targets":targets,"claim_labels_are_optional":true,"layout_basis":v124["layout_basis"].as_str().filter(|b|matches!(*b,"exact_distinct_root_product_entry_layout"|"independent_dll_structure"|"independent_dll_and_exact_sidecar_layout"|"independent_dll_and_release_layout"|"independent_exact_sidecar_and_release_layout"|"independent_exact_sidecar_with_local_claim"|"independent_release_marker_and_exact_product_entry_layout")),"program_count":programs.len(),"nested_exe_observed_count":v124["nested_exe_observed_count"].as_u64(),"ownership_verified":false,"selected_primary":null});
  }
  let component_option=show&&x.path.to_ascii_lowercase().ends_with(".exe")&&x.path!=".";
  let mut question=json!({"question_id":question_id,"receipt_digest":receipt_digest,"candidate_id":id,"candidate":row,"physical_ref":digest(&json!(["review-question-physical-v99",&s.id,&r.id,phys])),"decision_evidence_digest":receipt,
   "priority_band":band,"why_priority":reasons,"related_candidate_count":impact,"related_evidence_count":related.len(),"related":links,"related_truncated":related.len()>MAX_RELATED,
   "choices":{"classify_or_independent":if manual_question{"select_exact_observed_file_then_manual_pin"}else{"existing_manual_pin_preview_then_confirm"},"explicit_component_parent":component_option||show&&manual_question,"skip":"local_ui_session_only_no_write"},"ownership_confirmed":false});
  if manual_question && question.to_string().len()>6800{
   // Optional declaration strings do not compete with the complete exact file selector.
   let mut candidate=question["candidate"].clone();
   let boundary=&mut candidate["manual_boundary_v124"];
   if let Some(a)=boundary["targets"].as_array_mut(){for t in a{
    if let Some(m)=t.as_object_mut(){m.remove("product");m.remove("version");m.remove("claim_available");m.remove("structural_pe_observed");m.remove("verified_role");}
   }}
   boundary["claim_labels_withheld_for_budget"]=json!(true);
   boundary["all_targets_structural_pe_observed"]=json!(true);
   boundary["all_targets_verified_role"]=json!(false);
   question["candidate"]=json!({"display_name":candidate["display_name"].as_str().filter(|s|s.len()<=64),"root_display_label_may_be_withheld":true,"relative_path":candidate["relative_path"],"kind":candidate["kind"],"delivery_form":candidate["delivery_form"],"entries":candidate["entries"],"manual_boundary_v124":candidate["manual_boundary_v124"],"projection_compacted":true});
  }
  if manual_question&&question.to_string().len()>7200{return Ok(Collection::blank("budget_limited","manual_boundary_public_projection_over_budget",n))}
  out.questions.push(question);
 }
 out.questions.sort_by(|a,b|a["priority_band"].as_u64().cmp(&b["priority_band"].as_u64()).then_with(||b["related_candidate_count"].as_u64().cmp(&a["related_candidate_count"].as_u64())).then_with(||text(a,"candidate_id").cmp(text(b,"candidate_id"))));
 Ok(out)
}
pub(super)fn read(c:&Connection,p:Query,revision:i64)->Result<Value>{let q=collect(c,&p,revision)?;q.response(&p,revision)}
pub(super)fn validate(c:&Connection,p:Validate,revision:i64)->Result<Value>{
 if !hex(&p.question_id)||!hex(&p.receipt_digest){return Err(err("ERR_VALIDATION"))}
 let q=Query{session_id:p.session_id,root_id:p.root_id,expected_revision:p.expected_revision,page:1,page_size:100,include_local_labels:p.include_local_labels};
 let set=collect(c,&q,revision)?;
 if set.state!="complete"{return Err(err("ERR_SCOPE_UNAVAILABLE"))}
 let row=set.questions.iter().find(|v|v["question_id"]==p.question_id&&v["receipt_digest"]==p.receipt_digest).ok_or_else(||err("ERR_STALE_REVISION"))?;
 Ok(json!({"revision":revision,"root_id":q.root_id,"session_id":q.session_id,"question":row,"recorded_evidence_current":true,"actual_identity_rechecked_at_existing_apply":true,"will_write":false,"will_launch":false}))
}

//! One shared, read-only discovery DTO for GUI and CLI.
//! No API has authority to apply, launch, move, remove or register anything.
mod relations;
mod environments;
mod exclusions;
mod observations;
mod questions;
mod entry_leads;
mod catalog_hint;
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};

const MAX_PAGE:usize=100;
const MAX_SCAN_ROWS:usize=100_000;
#[derive(Debug,PartialEq,Eq)]
pub struct Error {pub code:&'static str}
type Result<T>=std::result::Result<T,Error>;
fn err(code:&'static str)->Error{Error{code}}
fn db(_:rusqlite::Error)->Error{err("ERR_READ_UNAVAILABLE")}
fn token(s:&str)->bool{
    !s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-:".contains(&b))
}
fn rel(s:&str)->bool{
    s=="." || !s.is_empty()&&s.len()<=4096&&s.split('/').all(|p|!p.is_empty()&&p!="."&&p!=".."&&
        p.len()<=1024&&!p.contains(['\\',':','<','>','|','"','*','?'])&&!p.chars().any(char::is_control))
}
fn code<'a>(v:&str,list:&'a [&'a str])->&'a str{list.iter().find(|x|**x==v).copied().unwrap_or("unknown")}
fn text<'a>(obj:&'a Value,name:&str)->&'a str{obj[name].as_str().unwrap_or("")}
fn object(s:&str,max:usize)->Result<Value>{
    if s.len()>max{return Err(err("ERR_READ_BUDGET"))}
    serde_json::from_str::<Value>(s).map_err(|_|err("ERR_READ_INCOMPATIBLE"))
}
fn inherit<'a>(value:&'a Value,field:&str)->Option<&'a str>{value[field].as_str().filter(|s|rel(s))}
fn hash(v:&str)->String{format!("{:x}",Sha256::digest(v.as_bytes()))}
fn status(s:&str)->&str{match s{"queued"|"running"|"paused"|"canceling"|"canceled"|"completed"|"failed"=>s,_=>"unknown"}}
fn review(s:&str)->&str{match s{"unreviewed"|"deferred"|"ignored_once"|"ignored_forever"|"accepted"|"rejected"=>s,_=>"unknown"}}
fn tier(s:&str)->&str{match s{"auto_recommended"|"pending_review"|"excluded_log"=>s,_=>"unknown"}}
fn candidate_kind(s:&str)->&str{match s{
    "app"|"project"|"package"|"learning_collection"|"cli_tool"|"script"|"archive"|"unknown"|"component"|"resource"|"environment"|"resource_pack"|"portable"=>s,_=>"unknown"
}}
fn change(s:&str)->&str{match s{"new"|"updated"|"moved_hint"|"conflict"|"reclassified"|"missing"|"offline"=>s,_=>"unknown"}}
fn default_page()->usize{1}
fn default_size()->usize{25}
#[derive(Default,Deserialize)] #[serde(deny_unknown_fields,default)]
struct Overview{root_id:Option<String>,session_id:Option<String>,page:Option<usize>,page_size:Option<usize>}
#[derive(Default,Clone,Deserialize)] #[serde(deny_unknown_fields,default)]
struct Filter {
    query:Option<String>, kind:Option<String>, tier:Option<String>, role:Option<String>,
    review_state:Option<String>, availability:Option<String>, relationship:Option<String>,
    include_local_labels:bool,
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct List {
    session_id:String, #[serde(default)]root_id:Option<String>, #[serde(default)]filter:Filter,
    #[serde(default="default_page")]page:usize, #[serde(default="default_size")]page_size:usize,
    #[serde(default)]sort:Option<String>, #[serde(default)]expected_revision:Option<i64>,
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Selection {
    session_id:String, #[serde(default)]root_id:Option<String>, #[serde(default)]filter:Filter,
    #[serde(default)]sort:Option<String>, expected_revision:i64, #[serde(default)]exclude_ids:Vec<String>, #[serde(default)]include_ids:Option<Vec<String>>, #[serde(default)]recommended_union:bool, #[serde(default)]manual_across_filter:bool,
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Call {method:String,#[serde(default="empty")]params:Value}
fn empty()->Value{json!({})}

fn scope_args(id:Option<&str>)->Result<()>{if id.is_some_and(|s|!token(s)){Err(err("ERR_VALIDATION"))}else{Ok(())}}
fn pages(page:usize,size:usize)->Result<usize>{
    if page==0||page>1_000_000||!(1..=MAX_PAGE).contains(&size){return Err(err("ERR_VALIDATION"))}
    (page-1).checked_mul(size).ok_or_else(||err("ERR_VALIDATION"))
}
fn rev(c:&Connection)->Result<i64>{
    let schema:i64=c.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(db)?;
    if !pandian_native_catalog_bridge::supports_discovery_catalog(c,schema){return Err(err("ERR_DB_INCOMPATIBLE"))}
    c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get::<_,i64>(0)).map_err(db)
}
fn require_rev(expected:Option<i64>,actual:i64)->Result<()>{
    if expected.is_some_and(|v|v!=actual){Err(err("ERR_STALE_REVISION"))}else{Ok(())}
}

#[derive(Clone)]
struct Root{id:String,anonymous:bool,depth:i64,enabled:bool,last:Option<String>}
fn root_by(c:&Connection,id:&str)->Result<Root>{
    c.query_row("SELECT id,path,max_depth,is_enabled,last_baseline_scan_id FROM scan_roots WHERE id=?1",[id],|r|{
        Ok(Root{id:r.get(0)?,anonymous:r.get::<_,String>(1)?.starts_with("pandian-local-anonymous://"),
            depth:r.get(2)?,enabled:r.get::<_,i64>(3)?!=0,last:r.get(4)?})
    }).optional().map_err(db)?.ok_or_else(||err("ERR_NOT_FOUND"))
}
#[derive(Debug)]
struct Session {id:String,status:String,start:String,end:Option<String>,reason:String,advanced:Option<bool>,provider_policy:Value,partial_preview:Option<bool>,deferred_unknown:Option<u64>,filesystem_budget:Value,filesystem_coverage_complete:Option<bool>,recognition_gate:Value}
fn recognition_gate_view(v:&Value)->Value{
    let Some(state)=v["state"].as_str().filter(|s|matches!(*s,
        "unavailable"|"limited"|"no_rule_limits_reported"|"not_evaluated_on_complete_filesystem")) else{return Value::Null};
    let Some(blocks)=v["blocks_staging"].as_bool()else{return Value::Null};
    let mut counts=serde_json::Map::new();
    for code in ["condition_budget_exceeded","rule_extraction_incomplete","recognition_projection_unavailable"]{
        if let Some(n)=v["reason_counts"][code].as_u64().filter(|n|(1..=100_000).contains(n)){
            counts.insert(code.to_owned(),json!(n));
        }
    }
    json!({"state":state,"blocks_staging":blocks,"reason_counts":counts,
        "count_unit":"returned_candidate_diagnostics_except_projection_unavailable_session_event",
        "returned_candidate_rows":v["returned_candidate_rows"].as_u64().filter(|n|*n<=100_000)})
}
fn session(c:&Connection,id:&str)->Result<Session>{
    let row=c.query_row("SELECT id,status,started_at,finished_at,json_remove(summary_json,'$.relation_evidence_v1','$.exclusion_evidence_v1','$.manual_observations_v52','$.scoped_pe_v117','$.pe_diagnostics_v123','$.root_review_diagnostics_v123','$.root_review_v124','$.observation_witness_v53','$.observation_attribution_v55','$.environment_evidence_v65','$.resource_evidence_v68','$.git_evidence_v69','$.product_evidence_v70','$.archive_evidence_v71','$.playwright_cache_evidence_v91','$.jpackage_runtime_evidence_v92','$.personal_relation_evidence_v102') FROM scan_sessions WHERE id=?1",[id],|r|
        Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?))
    ).optional().map_err(db)?.ok_or_else(||err("ERR_NOT_FOUND"))?;
    let v=object(&row.4,8192)?;
    let raw=text(&v,"scan_status");
    let reason=code(raw,&["completed","failed","offline","limited","canceled","queued","running","paused","canceling"]).to_owned();
    Ok(Session{id:row.0,status:row.1,start:row.2,end:row.3,reason,advanced:v["baseline_advanced"].as_bool(),provider_policy:v["provider_policy"].clone(),partial_preview:v["partial_filesystem_preview"].as_bool(),deferred_unknown:v["deferred_unknown_coverage"].as_u64(),filesystem_budget:v["filesystem_budget"].clone(),
        filesystem_coverage_complete:v["source_coverage"]["filesystem_coverage_complete"].as_bool(),
        recognition_gate:recognition_gate_view(&v["source_coverage"]["recognition_gate"])})
}
fn roots_for(c:&Connection,session:&str)->Result<Vec<Root>>{
    let mut q=c.prepare("SELECT id FROM scan_roots WHERE id IN (SELECT root_id FROM scan_coverage WHERE scan_id=?1 AND root_id IS NOT NULL) OR last_baseline_scan_id=?1 ORDER BY id LIMIT 101").map_err(db)?;
    let ids=q.query_map([session],|r|r.get::<_,String>(0)).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
    if ids.len()>100{return Err(err("ERR_READ_BUDGET"))}
    ids.iter().map(|i|root_by(c,i)).collect()
}
fn root_json(r:&Root)->Value{
    json!({"id":r.id,"location_is_anonymous":r.anonymous,"depth_limit":r.depth,"enabled":r.enabled,
        "retained_baseline_session_id":r.last})
}
fn coverage(c:&Connection,s:&Session,r:Option<&str>)->Result<Value>{
    let mut q=c.prepare("SELECT status,reason_code,count(*),sum(dir_count),sum(file_count) FROM scan_coverage WHERE scan_id=?1 AND (?2 IS NULL OR root_id=?2) GROUP BY status,reason_code LIMIT 257").map_err(db)?;
    let mut selected=q.query(rusqlite::params![s.id,r]).map_err(db)?;
    let mut by_category=BTreeMap::<String,i64>::new();
    let mut reasons=BTreeMap::<String,i64>::new();
    let (mut dirs,mut files,mut count,mut groups)=(0i64,0i64,0i64,0usize);
    while let Some(v)=selected.next().map_err(db)?{
        groups+=1;if groups>256{return Err(err("ERR_READ_BUDGET"))}
        let k=v.get::<_,String>(0).map_err(db)?;
        let reason=v.get::<_,String>(1).map_err(db)?;
        let n=v.get::<_,i64>(2).map_err(db)?;
        *by_category.entry(code(&k,&["completed","excluded","depth_limited","failed","skipped","offline","canceled"]).to_owned()).or_default()+=n;
        *reasons.entry(if token(&reason){reason}else{"unknown".into()}).or_default()+=n;
        dirs+=v.get::<_,i64>(3).map_err(db)?;files+=v.get::<_,i64>(4).map_err(db)?;count+=n;
    }
    let blocking: i64=by_category.iter().filter(|(k,_)|k.as_str()!="completed").map(|(_,n)|*n).sum();
    let observed=*by_category.get("completed").unwrap_or(&0);
    let interpretation=if count==0{"not_reported"}else if s.reason=="offline"||by_category.get("offline").is_some_and(|n|*n==count){"offline"}
        else if matches!(s.reason.as_str(),"failed"|"limited"|"canceled")||blocking>0 {"partly_observed"}else if s.status=="completed"&&observed>0{"reported_finished"}
        else{"not_reported"};
    Ok(json!({"reported_records":count,"observed_segments":observed,"segments_not_fully_covered":blocking,
        "by_status":by_category,"by_reason":reasons,"interpretation":interpretation,
        "file_count":(files!=0).then_some(files),"directory_count":(dirs!=0).then_some(dirs),
        "zero_file_directory_totals_not_inferred":true}))
}
fn overview(c:&Connection,p:Overview,revision:i64)->Result<Value>{
    scope_args(p.root_id.as_deref())?;scope_args(p.session_id.as_deref())?;
    let page=p.page.unwrap_or(1);let size=p.page_size.unwrap_or(25);let offset=pages(page,size)?;
    let root=p.root_id.as_deref().map(|r|root_by(c,r)).transpose()?;
    let selected=p.session_id.as_deref().map(|r|session(c,r)).transpose()?;
    let selected_roots=selected.as_ref().map(|s|roots_for(c,&s.id)).transpose()?;
    if let (Some(r),Some(s))=(&root,&selected_roots){
        if !s.iter().any(|x|x.id==r.id){return Err(err("ERR_SCOPE_UNAVAILABLE"));}
    }
    let rows_q="FROM scan_sessions s WHERE (?1 IS NULL OR EXISTS (SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND v.root_id=?1) OR EXISTS (SELECT 1 FROM scan_roots r WHERE r.id=?1 AND r.last_baseline_scan_id=s.id))";
    let total:i64=c.query_row(&format!("SELECT count(*) {rows_q}"),[p.root_id.as_deref()],|r|r.get(0)).map_err(db)?;
    let mut st=c.prepare(&format!("SELECT s.id,s.status,s.started_at,s.finished_at {rows_q} ORDER BY s.started_at DESC,s.id ASC LIMIT ?2 OFFSET ?3")).map_err(db)?;
    let mut q=st.query(rusqlite::params![p.root_id.as_deref(),size,offset]).map_err(db)?;
    let mut recent=Vec::new();
    while let Some(r)=q.next().map_err(db)?{
        let id=r.get::<_,String>(0).map_err(db)?;
        let links=roots_for(c,&id)?;
        recent.push(json!({"id":id,"status":status(&r.get::<_,String>(1).map_err(db)?),
            "started_at":r.get::<_,String>(2).map_err(db)?,"finished_at":r.get::<_,Option<String>>(3).map_err(db)?,
            "root_ids":links.iter().map(|r|&r.id).collect::<Vec<_>>(),"root_linked":!links.is_empty()}));
    }
    let mut q=c.prepare("SELECT id FROM scan_roots ORDER BY id LIMIT ?1 OFFSET ?2").map_err(db)?;
    let roots=q.query_map(rusqlite::params![size,offset],|r|r.get::<_,String>(0)).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?
        .iter().map(|p|root_by(c,p).map(|x|root_json(&x))).collect::<Result<Vec<_>>>()?;
    let root_total:i64=c.query_row("SELECT count(*) FROM scan_roots",[],|r|r.get(0)).map_err(db)?;
    let connected=if let (Some(s),Some(rs))=(selected,selected_roots) {
        let baseline=rs.iter().filter_map(|r|r.last.as_ref().map(|id|json!({"root_id":r.id,"session_id":id,"is_selected":id==&s.id}))).collect::<Vec<_>>();
        let current:i64=c.query_row("SELECT count(*) FROM discovery_candidates WHERE scan_id=?1",[&s.id],|r|r.get(0)).map_err(db)?;
        json!({"id":s.id,"status":status(&s.status),"scan_outcome":s.reason,"started_at":s.start,"finished_at":s.end,
            "baseline_advanced":s.advanced,"coverage":coverage(c,&s,root.as_ref().map(|r|r.id.as_str()))?,
            "staged_count":current,"associated_roots":rs.iter().map(root_json).collect::<Vec<_>>(),
            "retained_baselines_not_mixed_into_current":baseline,"provider_policy":s.provider_policy,"partial_filesystem_preview":s.partial_preview,"deferred_unknown_coverage":s.deferred_unknown,"filesystem_budget":s.filesystem_budget,
            "filesystem_coverage_complete":s.filesystem_coverage_complete,"recognition_gate":s.recognition_gate})
    }else{Value::Null};
    Ok(json!({"revision":revision,"page":page,"page_size":size,"roots":roots,"roots_total":root_total,
        "sessions":recent,"sessions_total":total,"selected_session":connected}))
}

struct Ownership {parent:Option<String>,state:&'static str,confidence_basis:&'static str}
#[derive(Default)]
struct Overlay{by_path:BTreeMap<String,Option<String>>, relations:BTreeMap<String,(String,String)>}
fn overlay(c:&Connection,s:&Session,r:Option<&Root>)->Result<Overlay>{
    let Some(r)=r else{return Ok(Overlay::default())};
    let mut stored=Overlay::default();
    {
      let mut st=c.prepare("SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id=?1 ORDER BY id LIMIT ?2").map_err(db)?;
      let mut rows=st.query(rusqlite::params![s.id,MAX_SCAN_ROWS+1]).map_err(db)?;let mut n=0;
      while let Some(row)=rows.next().map_err(db)? {
        n+=1;if n>MAX_SCAN_ROWS{return Err(err("ERR_READ_BUDGET"))}
        let v=object(&row.get::<_,String>(0).map_err(db)?,256*1024)?;
        if v["scope_projection"]=="recognition_v1" {let p=inherit(&v,"path").ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
          if stored.by_path.insert(p.to_owned(),inherit(&v,"owner").map(str::to_owned)).is_some(){return Err(err("ERR_READ_INCOMPATIBLE"))}
        }
      }
    }
    if !stored.by_path.is_empty(){return Ok(stored)}
    if r.last.as_deref()!=Some(s.id.as_str())||s.advanced!=Some(true){return Ok(Overlay::default())}
    let exists:i64=c.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('recognition_item','relation_observation') AND type='table'",[],|r|r.get(0)).map_err(db)?;
    if exists!=2{return Ok(Overlay::default())}
    let mut result=Overlay::default();
    let mut qp=c.prepare("SELECT metadata FROM recognition_item WHERE k=?1 AND bucket='candidates' ORDER BY idx LIMIT ?2").map_err(db)?;
    let mut rp=qp.query(rusqlite::params![r.id,MAX_SCAN_ROWS+1]).map_err(db)?;
    let mut n=0usize;
    while let Some(row)=rp.next().map_err(db)?{
        n+=1;if n>MAX_SCAN_ROWS{return Err(err("ERR_READ_BUDGET"))}
        let data=object(&row.get::<_,String>(0).map_err(db)?,256*1024)?;
        if let Some(path)=inherit(&data,"path"){
            if result.by_path.insert(path.to_owned(),inherit(&data,"owner").map(str::to_owned)).is_some(){return Err(err("ERR_READ_INCOMPATIBLE"))}
        }
    }
    let mut qr=c.prepare("SELECT source,target,strength FROM relation_observation WHERE k=?1 AND seq=(SELECT seq FROM root WHERE k=?1) ORDER BY source,target LIMIT ?2").map_err(db)?;
    let mut rows=qr.query(rusqlite::params![r.id,MAX_SCAN_ROWS+1]).map_err(db)?;
    let mut ambiguous=BTreeSet::new();let mut n=0usize;
    while let Some(row)=rows.next().map_err(db)?{
        n+=1;if n>MAX_SCAN_ROWS{return Err(err("ERR_READ_BUDGET"))}
        let (src,dst,strength)=(row.get::<_,String>(0).map_err(db)?,row.get::<_,String>(1).map_err(db)?,row.get::<_,String>(2).map_err(db)?);
        if rel(&src)&&rel(&dst)&&src!=dst&&strength=="declared_membership"{
            if result.relations.insert(src.clone(),(dst,strength)).is_some(){ambiguous.insert(src);}
        }
    }
    for p in ambiguous{result.relations.remove(&p);}
    Ok(result)
}
fn owner(p:&str,o:&Overlay)->Ownership{
    if let Some((parent,_))=o.relations.get(p){
        return Ownership{parent:Some(parent.clone()),state:"child",confidence_basis:"scoped_membership_evidence"}
    }
    let Some(v)=o.by_path.get(p)else{return Ownership{parent:None,state:"unknown",confidence_basis:"snapshot_not_available"}};
    if let Some(parent)=v.as_deref().filter(|x|*x!=p){
        Ownership{parent:Some(parent.into()),state:"child",confidence_basis:"rule_inferred_not_physical_ownership"}
    }else{
        Ownership{parent:None,state:"independent_candidate",confidence_basis:"current_projection_no_parent"}
    }
}
fn filter_ok(f:&Filter)->bool{
    f.query.as_ref().is_none_or(|q|q.len()<=256&&!q.chars().any(char::is_control))&&
        f.kind.as_ref().is_none_or(|x|candidate_kind(x)==x)&&f.tier.as_ref().is_none_or(|x|tier(x)==x)&&
        f.role.as_ref().is_none_or(|x|["primary","secondary","maintenance","uninstall","unknown","none"].contains(&x.as_str()))&&
        f.review_state.as_ref().is_none_or(|x|x=="open"||review(x)==x)&&f.availability.as_ref().is_none_or(|x|["observed","unavailable"].contains(&x.as_str()))&&
        f.relationship.as_ref().is_none_or(|x|["independent_candidate","child","unknown"].contains(&x.as_str()))
}
fn matched(expected:Option<&String>,v:&str)->bool{expected.is_none_or(|x|x==v)}
fn sort_sql(sort:Option<&str>)->Result<&'static str>{
    match sort.unwrap_or("priority"){
        "priority"=>Ok("CASE tier WHEN 'pending_review' THEN 0 WHEN 'auto_recommended' THEN 1 ELSE 2 END,confidence DESC,candidate_key ASC,id ASC"),
        "confidence"=>Ok("confidence DESC,candidate_key ASC,id ASC"),
        "id"=>Ok("candidate_key ASC,id ASC"),
        _=>Err(err("ERR_VALIDATION"))
    }
}
fn safe_label(p:&str,show:bool)->Option<&str>{
    if show&&p!="."{
        p.rsplit('/').next().filter(|s|!s.is_empty()&&s.len()<=128&&!s.chars().any(char::is_control))
    } else {None}
}
struct Accumulator {rows:Vec<Value>,selected_ids:Vec<String>,total:usize,reviewable:usize,recommended_reviewable:usize,excluded:usize,manual_selected:usize,manual_outside:usize,auto_selected:usize,state:BTreeMap<&'static str,usize>,hasher:Sha256}
fn query_rows(c:&Connection,s:&Session,r:Option<&Root>,f:&Filter,sort:Option<&str>,skip:usize,take:usize,
    excluded:&BTreeSet<String>,included:Option<&BTreeSet<String>>,recommended_union:bool,manual_across_filter:bool,only_reviewable:bool,revision:i64)->Result<Accumulator>{
    if !filter_ok(f){return Err(err("ERR_VALIDATION"))}
    let sort=sort_sql(sort)?;
    let mut a=Accumulator{rows:vec![],selected_ids:vec![],total:0,reviewable:0,recommended_reviewable:0,excluded:0,manual_selected:0,manual_outside:0,auto_selected:0,state:BTreeMap::new(),hasher:Sha256::new()};
    a.hasher.update(b"pandian.discovery.read-preview/v1\0");a.hasher.update(s.id.as_bytes());
    a.hasher.update(revision.to_le_bytes());a.hasher.update(sort.as_bytes());
    let o=overlay(c,s,r)?;
    let show=f.include_local_labels&&r.is_some_and(|v|!v.anonymous);
    let mut q=c.prepare(&format!("SELECT id,candidate_key,change_type,confidence,tier,review_state,proposed_asset_json,evidence_json FROM discovery_candidates WHERE scan_id=?1 ORDER BY {sort} LIMIT ?2")).map_err(db)?;
    let mut rows=q.query(rusqlite::params![s.id,MAX_SCAN_ROWS+1]).map_err(db)?;
    let mut n=0usize;
    while let Some(row)=rows.next().map_err(db)?{
        n+=1;if n>MAX_SCAN_ROWS{return Err(err("ERR_READ_BUDGET"))}
        let (id,key,changed,t,reviewed)=(row.get::<_,String>(0).map_err(db)?,row.get::<_,String>(1).map_err(db)?,
            row.get::<_,String>(2).map_err(db)?,row.get::<_,String>(4).map_err(db)?,row.get::<_,String>(5).map_err(db)?);
        if !token(&id)||!token(&key){return Err(err("ERR_READ_INCOMPATIBLE"))}
        let explicit=included.is_some_and(|ids|ids.contains(&id));
        // Manual IDs are explicit same-session selections, NOT additions inferred
        // from another filter. Only the new opt-in mode retains them outside filters.
        let kept=manual_across_filter&&only_reviewable&&explicit;
        let state_match=f.review_state.as_ref().is_none_or(|x|if x=="open"{matches!(reviewed.as_str(),"unreviewed"|"deferred")}else{x==&reviewed});
        let mut in_filter=matched(f.tier.as_ref(),&t)&&state_match;
        if !in_filter&&!kept{continue}
        let provenance=object(&row.get::<_,String>(7).map_err(db)?,64*1024)?;
        let v=object(&row.get::<_,String>(6).map_err(db)?,256*1024)?;
        let Some(path)=inherit(&v,"path")else{return Err(err("ERR_READ_INCOMPATIBLE"))};
        let recognized_kind=candidate_kind(text(&v,"kind"));
        let kind=v["manual_bulk_kind"].as_str().filter(|k|candidate_kind(k)==*k).unwrap_or(recognized_kind);
        let delivery=code(text(&v,"delivery_form"),&["installed","portable","repack","self_deployed","dev_repo","unknown"]);
        let boundary_question=v["root_review_v124"]["state"]=="manual_boundary_question"&&path==".";
        let role=if boundary_question{Ownership{parent:None,state:"unknown",confidence_basis:"manual_boundary_unconfirmed"}}else{owner(path,&o)};
        let avail=if matches!(changed.as_str(),"missing"|"offline"){"unavailable"}else{"observed"};
        in_filter &= matched(f.kind.as_ref(),kind)&&matched(f.availability.as_ref(),avail)&&matched(f.relationship.as_ref(),role.state);if !in_filter&&!kept{continue;}
        let label=safe_label(path,show);
        let evidence=provenance.as_array().into_iter().flatten().filter_map(|e|{
            let rule=text(e,"rule");let from=text(e,"source");
            if token(rule)&&["builtin","manual","personal","pack","imported","unknown"].contains(&from){
                let mut out=json!({"rule_code":rule,"source_kind":from});
                if from=="pack"&&token(text(e,"pack_id"))&&token(text(e,"pack_version"))&&e["manifest_sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())){
                    out["pack_id"]=e["pack_id"].clone();out["pack_version"]=e["pack_version"].clone();out["manifest_sha256"]=e["manifest_sha256"].clone();
                    out["suggested_kind"]=json!(candidate_kind(text(e,"kind")));out["suggested_delivery"]=e["delivery"].clone();out["confidence"]=e["confidence"].clone();
                }
                Some(out)
            }else{None}
        }).take(96).collect::<Vec<_>>();
        let query=f.query.as_deref().unwrap_or("").to_lowercase();
        if !query.is_empty() && ![kind,delivery,&id,label.unwrap_or("")].into_iter().any(|v|v.to_lowercase().contains(&query))
            && !evidence.iter().any(|v|text(v,"rule_code").to_lowercase().contains(&query)){in_filter=false;if !kept{continue}}
        let roles=v["entries"].as_array().into_iter().flatten().filter(|x|inherit(x,"path").is_some())
            .map(|e|(inherit(e,"path").unwrap(),code(text(e,"role"),&["primary","secondary","maintenance","uninstall","unknown"]))).collect::<Vec<_>>();
        if let Some(wanted)=&f.role{
            if !(wanted=="none"&&roles.is_empty()||roles.iter().any(|(_,role)|role==wanted)){in_filter=false;if !kept{continue;}}
        }
        let reviewable=s.status=="completed"&&s.advanced==Some(true)&&matches!(reviewed.as_str(),"unreviewed"|"deferred")
            &&avail=="observed"&&t!="excluded_log"&&v["suite_evidence_incomplete"]!=true;
        if in_filter{
            a.total+=1;
            if reviewable{a.reviewable+=1;if t=="auto_recommended"{a.recommended_reviewable+=1}}
            *a.state.entry(role.state).or_default()+=1;
            if avail=="unavailable"{*a.state.entry("unavailable").or_default()+=1;}
            if t=="pending_review"{*a.state.entry("pending_review").or_default()+=1;}
        }
        let wanted=if recommended_union{t=="auto_recommended"||included.is_some_and(|ids|ids.contains(&id))}else{included.is_none_or(|ids|ids.contains(&id))};
        if in_filter&&reviewable&&(excluded.contains(&id)||!wanted){a.excluded+=1;}
        let accepted=reviewable&&!excluded.contains(&id)&&(in_filter&&wanted||kept);
        if accepted{
            if only_reviewable{
                a.selected_ids.push(id.clone());
                if explicit{a.manual_selected+=1;if !in_filter{a.manual_outside+=1}}else{a.auto_selected+=1}
            }
            a.hasher.update((id.len() as u64).to_le_bytes());a.hasher.update(id.as_bytes());
        }
        let position=if only_reviewable{
            if !accepted{continue}a.selected_ids.len()-1
        }else{if !in_filter{continue}a.total-1};
        if position<skip||a.rows.len()>=take{continue}
        let entries=roles.iter().take(24).map(|(p,role)|json!({"id":hash(&format!("entry\0{}\0{}",s.id,p)),
            "role":role,"label":safe_label(p,show),"source_kind":"not_recorded_per_entry","requires_review":true})).collect::<Vec<_>>();
        let confidence=row.get::<_,f64>(3).map_err(db)?;
        let local_source=if v["source_declaration_state_v111"]=="local_statement"&&v["source_claim_v111"]["policy"]=="local_source_declaration_v111_r2"{
          let claim=&v["source_claim_v111"];
          Some(json!({"fact":claim["fact"].as_str().filter(|s|matches!(*s,"portable_official"|"self_deployed"|"independent_cli")),
            "document_label":claim["claim_document"].as_str().and_then(|p|safe_label(p,show)),
            "document_count":claim["documents"].as_array().filter(|a|a.len()<=16).map(Vec::len),
            "entry_labels":claim["members"].as_array().into_iter().flatten().filter(|m|m["role"]=="entry").filter_map(|m|m["path"].as_str().and_then(|p|safe_label(p,show))).take(8).collect::<Vec<_>>(),
            "publisher_authenticated":false,"execution_verified":false}))
        }else{None};
        a.rows.push(json!({"id":id,"display_name":label,"name_available":label.is_some(),
            "kind":kind,"recognized_kind":recognized_kind,"manually_classified_for_scan":v["manual_bulk_kind"].is_string(),"delivery_form":delivery,"tier":tier(&t),"review_state":review(&reviewed),"change_type":change(&changed),
            "availability":avail,"score":(confidence.is_finite()&&(0.0..=1.0).contains(&confidence)).then_some(confidence),
            "score_semantics":"proposed_rule_confidence_not_verified_probability","membership":if v["verified_distribution_member_projection"]==true&&v["manual_decision"]["independent"]!=true||v["distribution_record_anchor"]==true{"unknown"}else{role.state},
            "distribution_record_member":v["distribution_owner"].is_string(),"distribution_record_anchor":v["distribution_record_anchor"]==true,
            "membership_basis":role.confidence_basis,"membership_confidence":null,
            "parent_location_ref":role.parent.as_deref().map(|p|hash(&format!("scope-location\0{}\0{}",s.id,p))),
            "location_ref":hash(&format!("scope-location\0{}\0{}",s.id,path)),
            "entry_count":roles.len(),"entries":entries,"entries_truncated":roles.len()>24,
            "manual_decision":if matches!(text(&v["manual_decision"],"state"),"prior_path_identity_changed"|"retained_same_identity"){Some(json!({"state":v["manual_decision"]["state"],"kind":v["manual_decision"]["kind"].as_str().map(candidate_kind),"independent":v["manual_decision"]["independent"].as_bool(),"prior_identity_kept":v["manual_decision"]["retained_for_old_identity"]==true}))}else{None},
            "suggestion_diff":if v["suggestion_diff"].is_object(){Some(json!({"changed":v["suggestion_diff"]["changed"].as_bool(),"prior_kind":v["suggestion_diff"]["prior"]["kind"].as_str().map(candidate_kind),"suggested_kind":v["suggestion_diff"]["current"]["kind"].as_str().map(candidate_kind),"path_changed":v["suggestion_diff"]["path_changed"].as_bool(),"prior_decision_not_inherited":v["suggestion_diff"]["prior_decision_not_inherited"]==true,"requires_review":v["suggestion_diff"]["requires_review"]==true}))}else{None},
            "withheld_source_context":if v["source_declaration_state_v111"]=="ambiguous"&&v["withheld_source_context_v112"].is_object(){
                let ctx=&v["withheld_source_context_v112"];
                Some(json!({"reason":ctx["reason"].as_str(),"documents":ctx["documents"].as_array().into_iter().flatten().take(16).map(|d|json!({"document_label":d["path"].as_str().and_then(|p|safe_label(p,show)),"role":d["role"].as_str()})).collect::<Vec<_>>()}))
            }else{None},"source_declaration_evidence":local_source,"source_declaration_state":v["source_declaration_state_v111"].as_str().filter(|s|matches!(*s,"ambiguous"|"unavailable"|"local_statement")),"suite_evidence_incomplete":v["suite_evidence_incomplete"]==true,"rule_conflict":v["rule_conflict"]==true,"requires_review":boundary_question||matches!(v["source_declaration_state_v111"].as_str(),Some("ambiguous"|"unavailable"))||v["suite_evidence_incomplete"]==true||changed=="conflict"||changed=="reclassified"||v["suggestion_diff"]["requires_review"]==true,
            "candidate_evidence":evidence,"reviewable":reviewable}));
    }
    Ok(a)
}
fn validate_selection(p:&Selection)->Result<()>{
    if p.exclude_ids.len()>250||p.exclude_ids.iter().any(|i|!token(i)){return Err(err("ERR_VALIDATION"))}
    if p.include_ids.as_ref().is_some_and(|ids|(!p.recommended_union&&!p.exclude_ids.is_empty())||(!p.recommended_union&&ids.is_empty())||ids.len()>250||ids.iter().any(|id|!token(id))){return Err(err("ERR_VALIDATION"))}
    if p.manual_across_filter{
        let Some(ids)=p.include_ids.as_ref()else{return Err(err("ERR_VALIDATION"))};
        let unique:BTreeSet<_>=ids.iter().collect();let ex:BTreeSet<_>=p.exclude_ids.iter().collect();
        if unique.len()!=ids.len()||ex.len()!=p.exclude_ids.len()||!unique.is_disjoint(&ex){return Err(err("ERR_VALIDATION"))}
    }
    Ok(())
}
fn exact_included(rows:&Accumulator,included:Option<&BTreeSet<String>>,union:bool)->bool{
    if let Some(ids)=included{
        if !union{return ids.len()==rows.selected_ids.len()}
        let selected:BTreeSet<_>=rows.selected_ids.iter().collect();
        return ids.iter().all(|id|selected.contains(id))
    }
    true
}
fn context(c:&Connection,id:&str,root:Option<&str>)->Result<(Session,Option<Root>,Vec<Root>)>{
    scope_args(Some(id))?;scope_args(root)?;
    let s=session(c,id)?;let links=roots_for(c,id)?;
    if let Some(root)=root{
        if links.len()!=1||links[0].id!=root{return Err(err("ERR_SCOPE_UNAVAILABLE"))}
    }
    let unique=(links.len()==1).then(||links[0].clone());
    Ok((s,unique,links))
}
fn in_snapshot(c:&Connection,query:Call)->Result<Value>{
    let revision=rev(c)?;
    match query.method.as_str(){
        "discovery.entry_leads"=>entry_leads::read(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.review_questions"=>questions::read(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.question_validate"=>questions::validate(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.observations"=>observations::read(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.environments"=>environments::read(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.relations"=>relations::read(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.overview"=>overview(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.list"=>{
            let p:List=serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?;
            require_rev(p.expected_revision,revision)?;
            let offset=pages(p.page,p.page_size)?;
            let(s,root,links)=context(c,&p.session_id,p.root_id.as_deref())?;
            let mut rows=query_rows(c,&s,root.as_ref(),&p.filter,p.sort.as_deref(),offset,p.page_size,&BTreeSet::new(),None,false,false,false,revision)?;
            catalog_hint::attach(c,&s,root.as_ref(),&mut rows.rows)?;
            Ok(json!({"revision":revision,"session_id":s.id,"scope_link_count":links.len(),"scope_identified":root.is_some(),
                "page":p.page,"page_size":p.page_size,"total_matches":rows.total,"reviewable_matches":rows.reviewable,"recommended_reviewable":rows.recommended_reviewable,
                "summary":rows.state,"coverage":coverage(c,&s,root.as_ref().map(|r|r.id.as_str()))?,
                "previous_baseline_not_substituted":true,"items":rows.rows}))
        },
        "discovery.exclusions"=>exclusions::read(c,serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?,revision),
        "discovery.selection_preview"=>{
            let p:Selection=serde_json::from_value(query.params).map_err(|_|err("ERR_VALIDATION"))?;
            require_rev(Some(p.expected_revision),revision)?;
            validate_selection(&p)?;
            let included=p.include_ids.map(|v|v.into_iter().collect::<BTreeSet<_>>());
            let excluded=p.exclude_ids.into_iter().collect::<BTreeSet<_>>();
            let(s,root,_)=context(c,&p.session_id,p.root_id.as_deref())?;
            let rows=query_rows(c,&s,root.as_ref(),&p.filter,p.sort.as_deref(),0,25,&excluded,included.as_ref(),p.recommended_union,p.manual_across_filter,true,revision)?;
            let selected=rows.selected_ids.len();
            if !exact_included(&rows,included.as_ref(),p.recommended_union){return Err(err("ERR_SELECTION_UNAVAILABLE"))}
            Ok(json!({"revision":revision,"session_id":s.id,"all_filtered_pages":p.recommended_union||included.is_none(),"selection_mode":if p.recommended_union{"recommended_union"}else if included.is_some(){"explicit_ids"}else{"all_filter_except"},"total_matching_rows":rows.total,
                "non_reviewable_not_selected":rows.total-rows.reviewable,"excluded_matching_reviewable":if included.is_some(){0}else{rows.excluded},
                "selected_count":selected,"manual_selected_count":rows.manual_selected,"manual_outside_filter":rows.manual_outside,"automatic_selected_count":rows.auto_selected,"sample":rows.rows,"digest":format!("{:x}",rows.hasher.finalize()),
                "digest_is_not_a_confirmation_token":true,"changed_rows":0,"can_apply":false}))
        },
        _=>Err(err("ERR_METHOD_NOT_ALLOWED")),
    }
}

pub fn query(c:&Connection,request:Value)->Result<Value>{
    let call:Call=serde_json::from_value(request).map_err(|_|err("ERR_VALIDATION"))?;
    let tx=c.unchecked_transaction().map_err(db)?;
    let view=in_snapshot(&tx,call)?;
    tx.commit().map_err(db)?;
    Ok(json!({"schema":"pandian-discovery-read/1","data":view}))
}

/// Private review core boundary: reconstruct the exact complete selection, never
/// derive it from a visible page or the first-25 sample. Same query/filter and
/// catalog revision as selection_preview; invalid/partial selection is rejected.
pub fn exact_selection(c:&Connection,params:Value)->Result<(String,Vec<String>,i64)>{
    let p:Selection=serde_json::from_value(params).map_err(|_|err("ERR_VALIDATION"))?;
    let t=c.unchecked_transaction().map_err(db)?;
    let revision=rev(&t)?;require_rev(Some(p.expected_revision),revision)?;
    validate_selection(&p)?;
    let included=p.include_ids.map(|ids|ids.into_iter().collect::<BTreeSet<_>>());
    let excluded=p.exclude_ids.into_iter().collect::<BTreeSet<_>>();
    let(s,root,_)=context(&t,&p.session_id,p.root_id.as_deref())?;
    if root.is_none(){return Err(err("ERR_SCOPE_UNAVAILABLE"))}
    let rows=query_rows(&t,&s,root.as_ref(),&p.filter,p.sort.as_deref(),0,0,&excluded,included.as_ref(),p.recommended_union,p.manual_across_filter,true,revision)?;
    let count=rows.selected_ids.len();
    if count==0||!exact_included(&rows,included.as_ref(),p.recommended_union){return Err(err("ERR_SELECTION_UNAVAILABLE"))}
    t.commit().map_err(db)?;
    Ok((p.session_id,rows.selected_ids,revision))
}

/// A CLI-only local bridge owns the raw target inputs; do not expose this
/// through the generic discovery query allowlist or desktop IPC.
pub fn join_observations_local(c:&Connection,raw:&Value)->Result<Value>{
    let p=serde_json::from_value(raw.clone()).map_err(|_|err("ERR_VALIDATION"))?;
    let tx=c.unchecked_transaction().map_err(db)?;
    let value=observations::join(&tx,p,rev(&tx)?)?;
    tx.commit().map_err(db)?;
    Ok(value)
}

#[cfg(test)]
mod recognition_gate_view_tests{
 use super::*;
 #[test]fn historical_rules_receipt_whitelists_fields_and_legacy_stays_unknown(){
    assert_eq!(recognition_gate_view(&json!({})),Value::Null);
    let r=recognition_gate_view(&json!({"state":"limited","blocks_staging":true,"reason_counts":{"condition_budget_exceeded":2,
       "rule_extraction_incomplete":1,"ignored_text":"PLANTED_DETAIL"},"returned_candidate_rows":3,"extra":"PLANTED_DETAIL"}));
    assert_eq!(r["reason_counts"],json!({"condition_budget_exceeded":2,"rule_extraction_incomplete":1}));
    assert_eq!(r["returned_candidate_rows"],3);
    assert!(!r.to_string().contains("PLANTED_DETAIL"));
 }
}

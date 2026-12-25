//! Positive observations are not inferred from candidates, baseline, or a
//! current disk stat. Queries do not open any scanned path.
use super::*;
use pandian_native_catalog_bridge::observation_witness as keys;
use pandian_native_catalog_bridge::observation_attribution as attribution;

const STORED_BYTES:usize=keys::MAX_BYTES+4096;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query{
    session_id:String,root_id:String,
    #[serde(default="default_page")]page:usize,
    #[serde(default="default_size")]page_size:usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Join{session_id:String,root_id:String,targets:Vec<Target>,#[serde(default)]include_attribution:bool}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target{relative_path:String,volume_id:Option<String>,file_id:Option<String>}

fn load(c:&Connection,s:&Session)->Result<Option<Value>>{
 let (n,raw):(Option<i64>,Option<String>)=c.query_row("SELECT length(CAST(v AS BLOB)),CASE WHEN length(CAST(v AS BLOB))<=?2 THEN v END FROM (SELECT json_extract(summary_json,'$.observation_witness_v53') v FROM scan_sessions WHERE id=?1)",rusqlite::params![s.id,STORED_BYTES],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 let Some(_)=n else{return Ok(None)};
 let v=super::object(&raw.ok_or_else(||err("ERR_READ_BUDGET"))?,STORED_BYTES)?;
 let rows=v["rows"].as_array().filter(|r|r.len()<=keys::MAX_ITEMS).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 if v["version"]!=1||!v["nonce"].as_str().is_some_and(|x|keys::fixed_hex(x,32))
    ||!matches!(text(&v,"state"),"complete"|"partial"|"unavailable")
    ||!v["physical_coverage_complete"].is_boolean()
    ||!matches!((v["observed_total"].as_u64(),v["withheld"].as_u64()),(Some(t),Some(m)) if m.checked_add(rows.len() as u64)==Some(t))
      && !(v["observed_total"].is_null()&&v["withheld"].is_null()&&rows.is_empty()&&v["state"]=="unavailable"){
     return Err(err("ERR_READ_INCOMPATIBLE"))
 }
 let mut prev:Option<&str>=None;
 for r in rows {
    if r.as_array().is_none_or(|r|r.len()!=5)
       ||!r[0].as_str().is_some_and(|x|keys::fixed_hex(x,64))
       ||!r[1].as_str().is_some_and(|x|keys::fixed_hex(x,64))
       ||!(r[2].is_null()||r[2].as_str().is_some_and(|x|keys::fixed_hex(x,64)))
       ||!r[3].as_str().is_some_and(|x|keys::kind(x).is_some())
       ||!matches!(r[4].as_str(),Some("none"|"executable_name_only"|"script_name_only"|"shortcut_name_only")){
        return Err(err("ERR_READ_INCOMPATIBLE"))
    }
    let path=r[1].as_str().unwrap_or("");
    if prev.is_some_and(|old|old>=path){return Err(err("ERR_READ_INCOMPATIBLE"))} prev=Some(path);
 }
 Ok(Some(v))
}
fn rows(v:&Value)->&[Value]{v["rows"].as_array().map(Vec::as_slice).unwrap_or(&[])}
fn export_row(v:&Value)->Value{
 json!({"object_ref":v[0],"path_ref":v[1],"physical_ref":v[2],"kind":v[3],
    "identity_state":if v[2].is_null(){"unverified"}else{"verified_same_volume"},"entry_hint":v[4]})
}
fn result(s:&Session,root:&str,v:Option<&Value>,revision:i64)->Value{
 let empty=Value::Null;let v=v.unwrap_or(&empty);
 json!({"session_id":s.id,"root_id":root,"revision":revision,
    "state":v["state"].as_str().unwrap_or("historical_not_recorded"),"scan_outcome":s.reason,
    "physical_coverage_complete":v["physical_coverage_complete"],"observed_total":v["observed_total"],
    "recorded_count":(!v.is_null()).then(||rows(v).len()),"withheld":v["withheld"],
    "candidate_or_baseline_not_substituted":true,"live_filesystem_not_read":true})
}
pub(super) fn read(c:&Connection,p:Query,revision:i64)->Result<Value>{
 let offset=pages(p.page,p.page_size)?;
 let (s,_,_)=context(c,&p.session_id,Some(&p.root_id))?;
 let v=load(c,&s)?;
 let mut r=result(&s,&p.root_id,v.as_ref(),revision);
 let actual=v.as_ref().map(rows).unwrap_or(&[]);
 r["items"]=json!(actual.iter().skip(offset).take(p.page_size).map(export_row).collect::<Vec<_>>());
 r["page"]=json!(p.page);r["page_size"]=json!(p.page_size);
 r["next_page"]=json!((offset.saturating_add(p.page_size)<actual.len()).then_some(p.page+1));
 Ok(r)
}

// Read only exact ancestor coverage statuses for a missing target; never echo
// the target path, and never blame a specific root cause without a real row.
fn coverage_marks(c:&Connection,s:&Session,rid:&str,targets:&[Target])->Result<(String,BTreeMap<String,Vec<(String,String)>>)>{
 let base:String=c.query_row("SELECT path FROM scan_roots WHERE id=?1",[rid],|r|r.get(0)).map_err(db)?;
 let wanted=targets.iter().flat_map(|t|{
    let mut ancestors=vec![full(&base,&t.relative_path)];
    let mut rel=t.relative_path.as_str();
    while let Some((prefix,_))=rel.rsplit_once('/'){ancestors.push(full(&base,prefix));rel=prefix;}
    ancestors.push(base.clone());ancestors
 }).collect::<BTreeSet<_>>();
 let mut actual=BTreeMap::<String,Vec<(String,String)>>::new();
 let mut q=c.prepare("SELECT target_path,status,reason_code FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 LIMIT 200001").map_err(db)?;
 let mut scan=q.query(rusqlite::params![s.id,rid]).map_err(db)?;
 let mut checked=0;
 while let Some(row)=scan.next().map_err(db)?{
   checked+=1;if checked>200000{return Err(err("ERR_READ_BUDGET"));}
   let p:String=row.get(0).map_err(db)?;
   if wanted.contains(&p) {
     let v=actual.entry(p).or_default();if v.len()<16{v.push((row.get(1).map_err(db)?,row.get(2).map_err(db)?));}
   }
 }
 Ok((base,actual))
}
fn full(base:&str,rel:&str)->String{if rel=="."{base.to_owned()}else{format!("{}/{}",base.trim_end_matches('/'),rel)}}
fn get_hint(base:&str,p:&str,actual:&BTreeMap<String,Vec<(String,String)>>)->&'static str{
 let parent=p.rsplit_once('/').map_or(".",|(r,_)|r);
 let enumerated=actual.get(&full(base,parent)).is_some_and(|r|r.iter().any(|(s,_)|s=="completed"));
 let mut rel=p;
 loop{
   if let Some(status)=actual.get(&full(base,rel)){
      for (status,reason) in status{
       match (status.as_str(),reason.as_str()){
          ("excluded","explicit_user_exclusion")=>return "explicit_exclusion_in_this_branch",
          ("excluded",_)=>return "policy_exclusion_in_this_branch",
          ("offline",_)=>return "offline_root_or_branch",
          ("failed","permission_denied")=>return "permission_denied_in_this_branch",
          ("failed"|"partial",_)=>return "unread_root_or_branch",
          ("depth_limited",_)=>return "depth_limit_in_this_branch",
          ("skipped","symlink_or_reparse")=>return "link_not_followed_in_this_branch",
          ("canceled",_) if rel=="."&&enumerated=>continue,
          ("canceled",_)=>return "scan_session_canceled",
          ("skipped","observation_limit"|"observation_control_stopped"|"scan_budget_exhausted"|"root_scan_budget_exhausted"|"batch_scan_budget_exhausted"|"root_entry_budget_reached"|"batch_entry_budget_reached"|"root_time_budget_reached")=>{
             if rel=="."&&enumerated{continue;}
             return if rel=="."{"session_limited_no_path_local_boundary"}else{"recorded_budget_boundary"};
          },
          ("skipped",_)=>return "recorded_skip_in_this_branch",
          _=>{}
       }
      }
   }
   if rel=="."{break}
   rel=rel.rsplit_once('/').map_or(".",|(r,_)|r);
 }
 if enumerated{"parent_directory_reported_enumerated"}
 else{"no_path_local_coverage_reason_recorded"}
}

struct AttributionIndex{default:u64,sparse:BTreeMap<usize,u64>}
fn load_attribution(c:&Connection,s:&Session,witness:&Value)->Result<Option<AttributionIndex>>{
 let (n,raw):(Option<i64>,Option<String>)=c.query_row("SELECT length(CAST(v AS BLOB)),CASE WHEN length(CAST(v AS BLOB))<=?2 THEN v END FROM (SELECT json_extract(summary_json,'$.observation_attribution_v55') v FROM scan_sessions WHERE id=?1)",rusqlite::params![s.id,attribution::MAX_BYTES],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 let Some(_)=n else{return Ok(None)};
 let v=super::object(&raw.ok_or_else(||err("ERR_READ_BUDGET"))?,attribution::MAX_BYTES)?;
 // An explicitly older attribution format cannot validate against new ordinal semantics.
 if v["version"]==1{return Ok(None);}
 if v["version"]!=2{return Err(err("ERR_READ_INCOMPATIBLE"));}
 let kept=rows(witness);
 let covered=|r:&Value|r[3]=="file"&&r[2].as_str().is_some_and(|x|keys::fixed_hex(x,64));
 if v["witness_count"].as_u64()!=Some(kept.len() as u64)
    ||v["covered_files"].as_u64()!=Some(kept.iter().filter(|r|covered(r)).count() as u64)
    ||v["witness_layout"]!=attribution::witness_layout(kept){return Err(err("ERR_READ_INCOMPATIBLE"));}
 let default=v["default_mask"].as_u64().filter(|m|attribution::valid_default(*m)).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 let delta=v["sparse"].as_array().filter(|r|r.len()<=kept.len()).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 let mut sparse=BTreeMap::new();
 let mut last=None;
 for row in delta{
    if row.as_array().is_none_or(|r|r.len()!=2){return Err(err("ERR_READ_INCOMPATIBLE"));}
    let index=row[0].as_u64().and_then(|n|usize::try_from(n).ok()).filter(|i|kept.get(*i).is_some_and(covered))
      .ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
    let bits=row[1].as_u64().filter(|n|attribution::valid_bits(*n)&&*n!=default).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
    if last.is_some_and(|i|i>=index){return Err(err("ERR_READ_INCOMPATIBLE"));}
    sparse.insert(index,bits);last=Some(index);
 }
 Ok(Some(AttributionIndex{default,sparse}))
}
fn attribution_for(requested:bool,recorded:Option<&AttributionIndex>,status:&str,row:Option<(usize,&Value)>)->Option<Value>{
 if !requested{return None;}
 if status!="exact_identity_observed"{return Some(json!({"state":"unknown_requires_exact_same_scan_identity"}));}
 let Some(index)=recorded else{return Some(json!({"state":"historical_attribution_not_recorded"}));};
 let Some((i,row))=row.filter(|(_,r)|r[3]=="file"&&r[2].is_string())else{return Some(json!({"state":"unknown_object_attribution_not_recorded"}));};
 let _=row;
 Some(attribution::public(index.sparse.get(&i).copied().unwrap_or(index.default)))
}
pub(super) fn join(c:&Connection,p:Join,revision:i64)->Result<Value>{
 if p.targets.is_empty()||p.targets.len()>100||p.targets.iter().any(|t|
     !keys::path(&t.relative_path)||match (t.volume_id.as_deref(),t.file_id.as_deref()){
        (None,None)=>false,(Some(v),Some(f))=>!keys::physical(v,f),_=>true
     }){
   return Err(err("ERR_VALIDATION"))
 }
 let(s,_,_)=context(c,&p.session_id,Some(&p.root_id))?;
 let v=load(c,&s)?;
 let (base,coverage)=if v.is_some(){coverage_marks(c,&s,&p.root_id,&p.targets)?}else{(String::new(),BTreeMap::new())};
 let mut out=result(&s,&p.root_id,v.as_ref(),revision);
 let fact_rows=if p.include_attribution{v.as_ref().map(|w|load_attribution(c,&s,w)).transpose()?.flatten()}else{None};
 let mut items=Vec::with_capacity(p.targets.len());
 for (index,t) in p.targets.iter().enumerate(){
  let Some(w)=v.as_ref()else{
     let mut row=json!({"index":index,"status":"historical_not_recorded"});
     if p.include_attribution{row["attribution"]=json!({"state":"historical_attribution_not_recorded"});}
     items.push(row);continue
  };
  let nonce=w["nonce"].as_str().ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
  let key=keys::path_ref(nonce,&t.relative_path);
  let known=rows(w);
  let h=get_hint(&base,&t.relative_path,&coverage);
  if let Ok(n)=known.binary_search_by(|o|o[1].as_str().unwrap_or("").cmp(&key)){
    let o=&known[n];
    let status=match (o[2].as_str(),t.volume_id.as_deref().zip(t.file_id.as_deref())){
       (None,_)=>"path_observed_without_verified_identity",
       (Some(_),None)=>"path_observed_identity_not_requested",
       (Some(a),Some((v,f))) if a==keys::physical_ref(nonce,v,f)=>"exact_identity_observed",
       _=>"path_observed_identity_differs",
    };
    let mut item=export_row(o);item["index"]=json!(index);item["status"]=json!(status);item["coverage_hint"]=json!(h);
    if let Some(info)=attribution_for(p.include_attribution,fact_rows.as_ref(),status,Some((n,o))){item["attribution"]=info;}
    items.push(item);
  }else{
     // Never conflate a name not in recorded rows with live absence. Even a
     // complete witness is only a statement about this historical snapshot.
     let not_observed=w["withheld"]==0&&h=="parent_directory_reported_enumerated";
     let mut row=json!({"index":index,"status":if not_observed{"not_observed_in_snapshot"}else{"unknown_in_incomplete_witness"},
       "coverage_hint":h});
     if p.include_attribution{row["attribution"]=json!({"state":"unknown_requires_exact_same_scan_identity"});}
     items.push(row);
  }
 }
 out["items"]=json!(items);Ok(out)
}

#[cfg(test)]
mod attribution_join_tests{
 use super::*;
 #[test]fn only_exact_identity_unlocks_extra_anonymous_facts(){
    let facts=AttributionIndex{default:1,sparse:BTreeMap::new()};
    let witness=json!(["key","path","physical","file","none"]);
    assert!(attribution_for(false,Some(&facts),"exact_identity_observed",Some((0,&witness))).is_none());
    let hidden=attribution_for(true,Some(&facts),"path_observed_identity_differs",Some((0,&witness))).unwrap();
    assert_eq!(hidden["state"],"unknown_requires_exact_same_scan_identity");
    assert!(hidden["file_signals"].is_null());
    let old=attribution_for(true,None,"exact_identity_observed",Some((0,&witness))).unwrap();
    assert_eq!(old["state"],"historical_attribution_not_recorded");
    let yes=attribution_for(true,Some(&facts),"exact_identity_observed",Some((0,&witness))).unwrap();
    assert_eq!(yes["file_signals"],json!(["same_scan_regular_file"]));
 }
}

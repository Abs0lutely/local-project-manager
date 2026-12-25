//! Shared bounded rule-approval journal. The same canonical set is replayed
//! before scanning, at publication, and under review/activation transactions.
//! This verifies local database consistency, not a cryptographic signature.
use super::*;
use std::collections::BTreeMap;
const CAP:usize=512;
const MAX_BYTES:usize=24*1024*1024;
const MAX_ROW:usize=640*1024;
pub const PROTOCOL:&str="active_set_v103";
pub const PERSONAL_OLD:&str="personal_component_advice_v102";
pub const PERSONAL_NEW:&str="personal_component_advice_v103";
fn stale()->String{err("ERR_STALE_REVISION")}
fn hx(v:&V)->bool{v.as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))}
fn token(v:&V)->bool{v.as_str().is_some_and(word)}
fn canonical(raw:&str)->R<V>{let v:V=serde_json::from_str(raw).map_err(|_|stale())?;if !v.is_object()||v.to_string()!=raw{return Err(stale())}Ok(v)}
fn keys(v:&V,n:&[&str])->bool{v.as_object().is_some_and(|o|o.len()==n.len()&&n.iter().all(|k|o.contains_key(*k)))}
fn record_order(a:&V,b:&V)->std::cmp::Ordering{(&a["pack_id"].as_str(),&a["version"].as_str(),&a["id"].as_str()).cmp(&(&b["pack_id"].as_str(),&b["version"].as_str(),&b["id"].as_str()))}
fn sorted_records(mut v:Vec<V>)->Vec<V>{v.sort_by(record_order);v}
fn pack_list(v:&V)->R<Vec<V>>{
 let a=v.as_array().filter(|x|x.len()<=4).ok_or_else(stale)?;
 let mut ids=std::collections::BTreeSet::new();let mut packs=std::collections::BTreeSet::new();
 for x in a{if !keys(x,&["id","pack_id","version","manifest_sha256"])||!token(&x["id"])||!token(&x["pack_id"])||!token(&x["version"])||!hx(&x["manifest_sha256"])||!ids.insert(x["id"].as_str())||!packs.insert(x["pack_id"].as_str()){return Err(stale())}}
 if sorted_records(a.clone())!=*a{return Err(stale())}Ok(a.clone())
}
#[derive(Clone,Default)]pub struct State{
 pub packs:Vec<V>,pub personal:BTreeMap<String,V>,pub marker:Option<String>,last_revision:i64,
}
impl State{
 pub fn personal_receipts(&self)->Vec<V>{sorted_records(self.personal.values().map(|a|a["receipt"].clone()).collect())}
 pub fn set(&self)->V{json!({"packs":self.packs,"personal":self.personal_receipts()})}
}
fn is_new(op:&str,v:&V)->bool{if op=="rules.set_enabled"{v["approval_protocol"]==PROTOCOL}else{v["format"]==PERSONAL_NEW}}
fn transition(c:&Connection,s:&mut State,op:&str,v:&V,raw:&str)->R<()> {
 let expected=v["expected_revision"].as_i64().filter(|n|*n>=s.last_revision&&*n>0).ok_or_else(stale)?;
 let next=expected.checked_add(1).ok_or_else(stale)?;
 if op=="rules.set_enabled"{
  let mut check=v.clone();let d=check.as_object_mut().and_then(|m|m.remove("digest")).ok_or_else(stale)?;
  if d!=hash(&check.to_string())||v["changed"]!=true||v["scanned"]!=false||!token(&v["id"])||!hx(&v["manifest_sha256"]){return Err(stale())}
  if v.get("approval_protocol").is_some()&&(v["approval_protocol"]!=PROTOCOL||v["before_set"]!=s.set()||v["previous_set_sha256"]!=json!(s.marker)){return Err(stale())}
  let id=v["id"].as_str().ok_or_else(stale)?;let on=v["enabled"].as_bool().ok_or_else(stale)?;
  let old=s.packs.iter().find(|p|p["id"]==id);if old.is_some()==on{return Err(stale())}
  let remaining=|x:&[V]|x.iter().filter(|p|p["id"]!=id).cloned().collect::<Vec<_>>();
  if v["before"].is_null(){if on{return Err(stale())}}else{
   let before=pack_list(&v["before"]["packs"])?;
   // Historical disable may deliberately remove one now-damaged package;
   // no other package or classification state may be changed by that escape.
   if (on&&before!=s.packs)||(!on&&remaining(&before)!=remaining(&s.packs)){return Err(stale())}
  }
  let after=pack_list(&v["after"]["packs"])?;
  if remaining(&after)!=remaining(&s.packs)||after.iter().any(|x|s.personal.contains_key(x["id"].as_str().unwrap_or(""))){return Err(stale())}
  let selected=after.iter().find(|p|p["id"]==id);
  if on {if selected.is_none_or(|r|r["manifest_sha256"]!=v["manifest_sha256"]){return Err(stale())}}else if selected.is_some(){return Err(stale())}
  s.packs=after;
 }else if op=="rules.personal_advice_toggle"{
  if !matches!(v["format"].as_str(),Some(PERSONAL_OLD|PERSONAL_NEW))||v["new_revision"]!=next||!token(&v["draft_id"])||!token(&v["root_id"])||!token(&v["source_session_id"])||!hx(&v["manifest_sha256"])||!hx(&v["preview_digest"]){return Err(stale())}
  let id=v["draft_id"].as_str().ok_or_else(stale)?;let on=v["enabled"].as_bool().ok_or_else(stale)?;
  if s.personal.contains_key(id)==on||s.packs.iter().any(|x|x["id"]==id){return Err(stale())}
  // Preserved original drafts stay in the catalog even after withdrawal.
  let (p,ver,src,raw_m):(String,String,String,Option<String>)=c.query_row("SELECT pack_id,version,source_type,CASE WHEN length(CAST(manifest_yaml AS BLOB))<=65536 THEN manifest_yaml END FROM recognition_rule_packs WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(bad)?.ok_or_else(stale)?;
  let raw_m=raw_m.ok_or_else(stale)?;let m=canonical(&raw_m)?;
  if src!="personal"||m["format"]!="personal_component_draft_v101"||m["pack_id"]!=p||m["version"]!=ver||!p.starts_with("personal.draft.")||m["activation_supported"]!=false||m["automatic_relation_write"]!=false||v["manifest_sha256"]!=hash(&raw_m)||v["root_id"]!=m["source"]["root_id"]||v["source_session_id"]!=m["source"]["session_id"]||v["root_identity"]!=m["source"]["root_identity"]{return Err(stale())}
  if on{
   if s.personal.len()>=4||v["after_active"]!=id||!v["previous_active_sha256"].is_null()||!v["bindings"].as_array().is_some_and(|a|(2..=8).contains(&a.len()))||!v["initial_witnesses"].is_array(){return Err(stale())}
   let receipt=json!({"id":id,"pack_id":p,"version":ver,"manifest_sha256":hash(&raw_m),"activation_sha256":hash(raw),"root_id":v["root_id"],"mode":"pending_relationship_advice_only"});
   s.personal.insert(id.to_owned(),json!({"receipt":receipt,"approval":v}));
  }else{
   let prior=s.personal.get(id).ok_or_else(stale)?;
   if !v["after_active"].is_null()||v["bindings"]!=json!([])||v["initial_witnesses"]!=json!([])||v["previous_active_sha256"]!=prior["receipt"]["activation_sha256"]||v["manifest_sha256"]!=prior["receipt"]["manifest_sha256"]{return Err(stale())}
   s.personal.remove(id);
  }
 }else{return Err(stale())}
 s.last_revision=next;
 Ok(())
}
fn marker(before:&State,after:&State,op:&str,id:&str,v:&V,raw:&str)->V{
 json!({"format":PROTOCOL,"base_operation":op,"base_event_id":id,"base_event_sha256":hash(raw),"previous_set_sha256":before.marker,"before":before.set(),"after":after.set(),"expected_revision":v["expected_revision"],"new_revision":after.last_revision})
}
/// Replay legacy exact single-personal approvals and V85 imported history
/// without rewriting them. From the first V103 event every base event must
/// be followed by its exact canonical set receipt; no silent fallback.
pub fn history(c:&Connection)->R<State>{
 let mut q=c.prepare("SELECT id,operation_type,status,CASE WHEN length(CAST(detail_json AS BLOB))<=655360 THEN detail_json END FROM operation_journal WHERE operation_type IN ('rules.set_enabled','rules.personal_advice_toggle','rules.active_set_v103') ORDER BY rowid LIMIT 513").map_err(bad)?;
 let mut rows=q.query([]).map_err(bad)?;let mut bytes=0usize;let mut s=State::default();let mut count=0usize;
 while let Some(row)=rows.next().map_err(bad)?{
  count+=1;if count>CAP{return Err(stale())}
  let (id,op,status,raw):(String,String,String,Option<String>)=(row.get(0).map_err(bad)?,row.get(1).map_err(bad)?,row.get(2).map_err(bad)?,row.get(3).map_err(bad)?);
  let raw=raw.ok_or_else(stale)?;bytes=bytes.saturating_add(raw.len());
  if bytes>MAX_BYTES||raw.len()>MAX_ROW||status!="completed"||!word(&id)||op=="rules.active_set_v103"{return Err(stale())}
  let v=canonical(&raw)?;let new=is_new(&op,&v);if s.marker.is_some()&&!new{return Err(stale())}
  let before=s.clone();transition(c,&mut s,&op,&v,&raw)?;
  if new{
   count+=1;if count>CAP{return Err(stale())}
   let row=rows.next().map_err(bad)?.ok_or_else(stale)?;
   let (mid,mt,status,mraw):(String,String,String,Option<String>)=(row.get(0).map_err(bad)?,row.get(1).map_err(bad)?,row.get(2).map_err(bad)?,row.get(3).map_err(bad)?);
   let mraw=mraw.ok_or_else(stale)?;bytes=bytes.saturating_add(mraw.len());
   if bytes>MAX_BYTES||status!="completed"||mt!="rules.active_set_v103"||!word(&mid)||canonical(&mraw)?!=marker(&before,&s,&op,&id,&v,&raw){return Err(stale())}
   s.marker=Some(hash(&mraw));
  }else if s.personal.len()>1||(!s.packs.is_empty()&&!s.personal.is_empty()){return Err(stale())}
 }
 drop(rows);drop(q);
 let r:i64=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0)).map_err(bad)?;if s.last_revision>r{return Err(stale())}Ok(s)
}
/// Compare replayed receipts against ALL enabled rows. Omit only an explicitly
/// disabled imported target, so corruption can be isolated without activating it.
pub fn checked(c:&Connection,omit_imported:Option<&str>)->R<State>{
 let s=history(c)?;
 let mut q=c.prepare("SELECT id,pack_id,version,source_type,CASE WHEN length(CAST(manifest_yaml AS BLOB))<=524288 THEN manifest_yaml END FROM recognition_rule_packs WHERE is_enabled=1 ORDER BY pack_id,version,id LIMIT 10").map_err(bad)?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?))).map_err(bad)?.collect::<rusqlite::Result<Vec<_>>>().map_err(bad)?;
 if rows.len()>9{return Err(stale())}let mut packs=vec![];let mut personals=vec![];
 for(id,p,v,src,raw)in rows{
  if omit_imported==Some(id.as_str())&&src=="imported"{continue}
  let raw=raw.ok_or_else(stale)?;
  if src=="imported"{packs.push(json!({"id":id,"pack_id":p,"version":v,"manifest_sha256":hash(&raw)}));}
  else if src=="personal"{let a=s.personal.get(&id).ok_or_else(stale)?;let receipt=&a["receipt"];if receipt["pack_id"]!=p||receipt["version"]!=v||receipt["manifest_sha256"]!=hash(&raw){return Err(stale())}personals.push(receipt.clone())}
  else{return Err(stale())}
 }
 let expected=s.packs.iter().filter(|p|omit_imported.is_none_or(|id|p["id"]!=id)).cloned().collect::<Vec<_>>();
 if expected!=packs||s.personal_receipts()!=personals||packs.len()>4||personals.len()>4{return Err(stale())}Ok(s)
}
/// Called inside the same write transaction as the enabled bit and global rev.
/// Record two consecutive journal rows or roll everything back.
pub fn append(c:&Connection,op:&str,id:&str,mid:&str,v:&V)->R<()> {
 let raw=v.to_string();if !is_new(op,v)||raw.len()>MAX_ROW||!word(id)||!word(mid){return Err(stale())}
 let before=history(c)?;let mut after=before.clone();transition(c,&mut after,op,v,&raw)?;
 let m=marker(&before,&after,op,id,v,&raw).to_string();
 c.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,?,1,'completed',?,datetime('now'),datetime('now'))",params![id,op,raw]).map_err(bad)?;
 c.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'rules.active_set_v103',1,'completed',?,datetime('now'),datetime('now'))",params![mid,m]).map_err(bad)?;
 checked(c,None)?;Ok(())
}
pub fn snapshot_receipt(s:&State)->V{
 let builtin=hash(std::str::from_utf8(include_bytes!("../../../lpm-rules/src/rules.json")).expect("static utf8"));
 let semantic=s.packs.iter().map(|r|json!([r["pack_id"],r["version"],r["manifest_sha256"]])).collect::<Vec<_>>();
 let ext=if s.packs.is_empty(){builtin.clone()}else{hash(&json!(["active-overlay-v85",builtin,hash(std::str::from_utf8(include_bytes!("../../../lpm-rules/src/lib.rs")).expect("static utf8")),semantic]).to_string())};
 let personal=s.personal_receipts();let h=if personal.is_empty(){ext}else{hash(&json!(["personal-advice-v103",ext,personal]).to_string())};
 let mut r=json!({"hash":h,"builtin_hash":builtin,"packs":s.packs,"ordinary_only":true});
 if !personal.is_empty(){r["personal_advice_v103"]=json!(personal)}
 if let Some(marker)=&s.marker{r["approval_set_v103"]=json!(marker)}
 r
}

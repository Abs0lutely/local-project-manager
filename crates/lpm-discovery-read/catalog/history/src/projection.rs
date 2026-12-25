//! Bounded, field-positive projection of recognizer results. No raw scan input, README or argv.
use super::*;
fn slot(k:&str)->u8{ match k{
 "path"|"from"|"to"|"owner"|"representative"=>1,
 "kind"|"delivery_form"|"primary_purpose"|"tier"|"reason"|"rule"|"source"|"delivery"|"role"|"fact"|"basis"|"status_basis"|"upstream"|"git_source"|"archive_state"=>2,
 "protected"|"override_retained"|"requires_review"|"invokes_local_runtime"|"independent"|"count_once"=>3,
 "confidence"=>4,"physical_bytes"=>5,"paths"|"aliases"=>6,"branch"=>7,"dirty"=>8,_=>0}}
fn record(v:&V,keys:&[&str])->R<V>{
 let mut m=serde_json::Map::new();
 for k in keys {let Some(x)=v.get(k) else{continue};let valid=match slot(k){
  1=>x.as_str().is_some_and(rel),2=>x.as_str().is_some_and(key),3=>x.is_boolean(),4=>x.as_f64().is_some_and(|q|(0.0..=1.0).contains(&q)),5=>x.is_u64(),
  6=>x.as_array().is_some_and(|a|a.iter().all(|y|y.as_str().is_some_and(rel))),
  7=>x.is_null()||x.as_str().is_some_and(|n|n.len()<=256&&n.split('/').all(key)),
  8=>x.is_boolean()||x=="unknown",_=>false};
  if valid{m.insert((*k).to_owned(),x.clone());}
 } Ok(V::Object(m))
}
const TOP:[(&str,&[&str]);7]=[
 ("candidates",&["path","kind","delivery_form","primary_purpose","tier","confidence","reason","owner","protected","override_retained","requires_review","invokes_local_runtime","archive_state"]),
 ("relations",&["from","to","kind"]),("exclusions",&["path","reason"]),("resources",&["path","kind","protected"]),
 ("deployments",&["path","branch","dirty","status_basis","upstream","independent","git_source"]),
 ("deployment_groups",&["paths","representative","basis"]),("resource_identities",&["aliases","count_once","physical_bytes"])];
const NEST:[(&str,&[&str]);3]=[("evidence",&["rule","source","confidence","kind","delivery"]),("entries",&["path","role","requires_review"]),("declared_evidence",&["fact","path"])];
pub fn replace(tx:&Connection,k:&str,rec:&V)->R<()>{
 tx.execute("DELETE FROM recognition_item WHERE k=?",[k]).map_err(e)?;
 let mut st=tx.prepare("INSERT INTO recognition_item VALUES(?,?,?,?)").map_err(e)?;
 for (table,fields) in TOP{
  let Some(input)=rec.get(table)else{continue};let list=input.as_array().ok_or_else(||e(0))?;
  for (i,v) in list.iter().enumerate(){
   let mut item=record(v,fields)?;
   if table=="candidates" {for (n,fields) in NEST{if let Some(rows)=v.get(n){
    item[n]=V::Array(rows.as_array().ok_or_else(||e(0))?.iter().map(|r|record(r,fields)).collect::<R<Vec<_>>>()?);
   }}}
   st.execute(params![k,table,i as i64,item.to_string()]).map_err(e)?;
  }
 }
 Ok(())
}
pub fn read(c:&Connection,k:&str)->R<V>{
 let mut out=json!({"schema_version":"1.0"});
 for (a,_) in TOP{out[a]=json!([]);}
 let mut s=c.prepare("SELECT bucket,metadata FROM recognition_item WHERE k=? ORDER BY bucket,idx").map_err(e)?;let mut r=s.query([k]).map_err(e)?;
 while let Some(row)=r.next().map_err(e)?{
  let bucket:String=row.get(0).map_err(e)?;let text:String=row.get(1).map_err(e)?;
  out[&bucket].as_array_mut().ok_or_else(||e(0))?.push(serde_json::from_str(&text).map_err(e)?);
 } Ok(out)
}

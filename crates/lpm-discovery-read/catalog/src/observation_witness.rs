//! Legitimate same-round positive witnesses, independent of recognition and
//! publication of candidate rows. Stores no plain path, hardware identity, or body.
//! Private per-session secret is never returned by a read API.
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::collections::BTreeSet;
pub const MAX_ITEMS:usize=20_000;
pub const MAX_BYTES:usize=4*1024*1024;
pub fn fixed_hex(s:&str,n:usize)->bool{s.len()==n&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
pub fn path(s:&str)->bool{crate::rel(s)&&s.len()<=4096&&s.split('/').take(65).count()<=64}
pub fn physical(volume:&str,file:&str)->bool{
 crate::word(volume)&&crate::word(file)&&!file.bytes().all(|b|b==b'0')
}
pub fn kind(s:&str)->Option<&'static str>{match s{"file"=>Some("file"),"directory"=>Some("directory"),_=>None}}
pub fn entry_hint(p:&str,k:&str)->&'static str{
 if k!="file"{return "none"}
 let ext=p.rsplit('/').next().and_then(|p|p.rsplit_once('.')).map(|(_,e)|e.to_ascii_lowercase());
 match ext.as_deref(){Some("exe")=>"executable_name_only",Some("bat"|"cmd"|"ps1"|"sh"|"py"|"js")=>"script_name_only",
    Some("lnk")=>"shortcut_name_only",_=>"none"}
}
fn scoped_ref(nonce:&str,domain:&[u8],values:&[&str])->String{
 let mut h=Sha256::new();h.update(b"pandian.observation_witness.v53\0");h.update(domain);
 for x in values{h.update((x.len() as u64).to_be_bytes());h.update(x.as_bytes());}
 h.update(nonce.as_bytes());format!("{:x}",h.finalize())
}
pub fn path_ref(nonce:&str,p:&str)->String{scoped_ref(nonce,b"path",&[p])}
pub fn physical_ref(nonce:&str,volume:&str,file:&str)->String{scoped_ref(nonce,b"physical",&[volume,file])}
fn object_ref(nonce:&str,p:&str,raw_identity:&str,k:&str)->String{scoped_ref(nonce,b"observation",&[p,raw_identity,k])}

pub fn build(snapshot:&Value,nonce:&str)->Value{
 let status=match snapshot["run"]["status"].as_str(){Some("completed")=>"completed",Some("limited")=>"limited",
   Some("canceled")=>"canceled",Some("failed")=>"failed",Some("offline")=>"offline",_=>"unknown"};
 let (rows,total)=if status=="completed" {
   let rows=snapshot["observations"].as_array();(rows,rows.map(|rows|rows.len() as u64))
 }else{
   let partial=&snapshot["partial_observation_footprint_v53"];
   (partial["items"].as_array(),partial["observed_total"].as_u64())
 };
 let mut items=Vec::new();
 let mut bytes=0usize;
 for row in rows.into_iter().flatten(){
    if items.len()>=MAX_ITEMS{break;}
    let (Some(p),Some(k))=(row["path"].as_str().filter(|p|path(p)),row["kind"].as_str().and_then(kind))else{continue};
    let id=row["identity"]["volume_id"].as_str().zip(row["identity"]["file_id"].as_str()).filter(|(v,f)|physical(v,f))
      .map(|(v,f)|json!({"volume_id":v,"file_id":f}));
    let mut r=json!({"path":p,"kind":k,"identity":id});
    if k=="file"&&row["signals"].as_array().is_some_and(|a|a.iter().any(|s|s=="invokes_local_runtime")){
       r["static_local_runtime"]=json!(true);
    }
    if k=="file"&&row["details"]["manifest"].is_object(){r["static_manifest_observed"]=json!(true);}
    let n=r.to_string().len().saturating_add(1);if bytes.saturating_add(n)>MAX_BYTES{continue;}bytes+=n;items.push(r);
 }
 json!({"version":1,"nonce":nonce,"observed_total":total,"items":items,"snapshot_state":status,
      "snapshot_coverage_complete":status=="completed"&&snapshot["run"]["incomplete"]==false})
}
// Borrowed transaction-only index. The V53 persisted record and byte cap stay unchanged.
pub(super) struct Link<'a>{pub path:&'a str,pub volume:&'a str,pub file:&'a str,pub index:usize,pub local_runtime:bool,pub manifest:bool}
pub(super) fn project<'a>(input:&'a Value,scan_outcome:&str,expected_volume:&str)->(Value,Vec<Link<'a>>){
 let Some(w)=input.get("observation_witness_input_v53")else{return (Value::Null,vec![])};
 let Some(nonce)=w["nonce"].as_str().filter(|n|fixed_hex(n,32))else{return (Value::Null,vec![])};
 if w["version"]!=1{return (Value::Null,vec![])}
 let raw=w["items"].as_array();
 let total=w["observed_total"].as_u64().filter(|n|*n<=250_000&&raw.is_some_and(|r|*n>=r.len() as u64));
 let snapshot_state=match w["snapshot_state"].as_str(){Some("completed")=>"completed",Some("limited")=>"limited",
    Some("canceled")=>"canceled",Some("failed")=>"failed",Some("offline")=>"offline",_=>"unknown"};
 let mut rows=Vec::new();let mut seen=BTreeSet::new();let mut bytes=0usize;
 if total.is_some() && raw.is_some_and(|r|r.len()<=MAX_ITEMS){
   for r in raw.into_iter().flatten(){
     let (Some(p),Some(k))=(r["path"].as_str().filter(|s|path(s)),r["kind"].as_str().and_then(kind))else{continue};
     if seen.contains(p){continue}
     let physical=r["identity"]["volume_id"].as_str().zip(r["identity"]["file_id"].as_str())
         .filter(|(v,f)|*v==expected_volume&&self::physical(v,f));
     let observed_id=physical.map(|(v,f)|physical_ref(nonce,v,f));
     let y=json!([object_ref(nonce,p,observed_id.as_deref().unwrap_or(""),k),path_ref(nonce,p),observed_id,k,entry_hint(p,k)]);
     let n=y.to_string().len().saturating_add(1);if rows.len()>=MAX_ITEMS||bytes.saturating_add(n)>MAX_BYTES{continue;}
     let meta=physical.filter(|_|k=="file").map(|(volume,file)|Link{path:p,volume,file,index:0,
         local_runtime:r["static_local_runtime"]==true,manifest:r["static_manifest_observed"]==true});
     rows.push((y,meta));bytes+=n;seen.insert(p);
   }
 }
 // Sorted by opaque path key; no paths, path order or raw identities persisted.
 rows.sort_unstable_by(|a,b|a.0[1].as_str().cmp(&b.0[1].as_str()));
 let (mut manifest,mut links)=(Vec::with_capacity(rows.len()),Vec::new());
 for (index,(row,meta)) in rows.into_iter().enumerate(){
    if let Some(mut link)=meta{link.index=index;links.push(link);}
    manifest.push(row);
 }
 let withheld=total.map(|n|n.saturating_sub(manifest.len() as u64));
 let physical_complete=total.is_some()&&snapshot_state=="completed"&&w["snapshot_coverage_complete"]==true&&scan_outcome!="canceled";
 let state=if total.is_none(){"unavailable"}else if physical_complete&&withheld==Some(0){"complete"}else{"partial"};
 (json!({"version":1,"nonce":nonce,"state":state,"observed_total":total,"withheld":withheld,"snapshot_state":snapshot_state,
   "physical_coverage_complete":physical_complete,"rows":manifest}),links)
}

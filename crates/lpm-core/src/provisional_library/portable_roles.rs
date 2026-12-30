//! Ordinary-mode R07 portable projection on an existing software-name group.
//! Source agreement is a local statement, not publisher/entry execution proof.
use super::{digest,invalid_report,observed_groups,Group,R};
use crate::volume_project_preview::{ScanCancellation,scan_requested};
use pandian_recognize_m1_dev::source_declaration as source;
use pandian_scanner::{shallow_inventory::{InventoryEvent,EntryKind},shallow_portable_statement as scanner};
use serde_json::{Value,json};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
const POLICY:&str="ordinary_portable_local_statement_v1";
#[derive(Default)]
pub(crate) struct ObservedDocuments(BTreeMap<String,BTreeMap<String,u64>>);
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|(a,_)|a)}
fn leaf(p:&str)->&str{p.rsplit('/').next().unwrap_or(p)}
impl ObservedDocuments{
 pub(crate) fn observe(&mut self,event:&InventoryEvent){
  let InventoryEvent::Entry(row)=event else{return};
  if row.kind!=EntryKind::File||!source::doc_name(leaf(&row.relative_path)){return}
  let base=parent(&row.relative_path);
  // Remember only source-name hints from this R4 pass, not every file path.
  let files=self.0.entry(base.into()).or_default();
  if files.len()<=source::MAX_DOCUMENTS{
   files.insert(leaf(&row.relative_path).into(),row.size_bytes.unwrap_or(u64::MAX));
  }
 }
}
fn occupied(report:&Value)->BTreeSet<&str>{
 let mut paths=BTreeSet::new();
 for key in ["resource_collections","bundle_collections"]{
   for row in report[key]["items"].as_array().into_iter().flatten(){
     if matches!(row["proof"]["status"].as_str(),Some("verified"|"pending"|"independent")){
       if let Some(p)=row["relative_root"].as_str(){paths.insert(p);}
     }
   }
 }
 for key in ["automatic_installed_classification","automatic_project_classification","automatic_rust_classification","automatic_node_classification"]{
   for row in report[key]["groups"].as_array().into_iter().flatten(){
     if matches!(row["category"].as_str(),Some("installed"|"project")){
       if let Some(p)=row["relative_root"].as_str(){paths.insert(p);}
     }
   }
 }
 paths
}
fn excluded(paths:&BTreeSet<&str>,base:&str)->bool{
 std::iter::successors(Some(base),|p|(*p!=".").then(||parent(p))).any(|p|paths.contains(p))
}
fn direct_entries(candidate:&Value,base:&str)->BTreeMap<String,u64>{
 candidate["evidence"].as_array().into_iter().flatten().filter_map(|e|{
  let path=e["relative_path"].as_str()?;
  if parent(path)!=base||e["kind"]!="exe"||e["name_hint"]!="potential_executable_name"{return None}
  Some((leaf(path).into(),e["size_bytes"].as_u64()?))
 }).collect()
}
pub(crate) fn classify(root:&Path,instance:&str,report:&Value,documents:&ObservedDocuments,stop:Option<&ScanCancellation>)->Value{
 let mut groups=Vec::new();let mut checks=BTreeMap::new();
 let root_id=&report["inventory"]["root_identity"];
 let observed=&report["manual_category_directory_identities"]["directories"];
 let owners=occupied(report);
 let candidates:BTreeMap<_,_>=report["software_candidates"]["candidates"].as_array().into_iter().flatten()
  .filter_map(|r|Some((r["relative_root"].as_str()?,r))).collect();
 for g in report["software_groups"]["groups"].as_array().into_iter().flatten(){
  if scan_requested(stop){break}
  let Some(base)=g["relative_root"].as_str()else{continue};

  let Some(c)=candidates.get(base)else{continue};
  if excluded(&owners,base)||g["members"].as_array().is_none_or(|m|m.len()!=1){
      checks.insert(base,"not_confirmed");continue;
  }
  if c["direct_coverage"]!="completed"||c["observed_gap_in_subtree"]!=false||!observed[base].is_object(){
      checks.insert(base,"unavailable");continue;
  }
  let Some(files)=documents.0.get(base)else{checks.insert(base,"not_confirmed");continue};
  let entries=direct_entries(c,base);let docs=files.iter().map(|(n,s)|(n.clone(),*s)).collect::<Vec<_>>();
  let choose=|texts:&[String],names:&[&str]|{
   let values=texts.iter().map(|t|Some(t.as_str())).collect::<Vec<_>>();
   match source::resolve(&values,names,false){
    source::Resolution::Positive{document,claim} if claim.source==source::Source::Portable=>Some((document,claim.entry?)),
    _=>None
   }
  };
  match scanner::observe(root,root_id,instance,base,&observed[base],&docs,&entries,source::doc_name,choose,|_|!scan_requested(stop)){
   Some(scanner::Outcome::Positive(proof))=>{
    checks.insert(base,"local_statement");
    groups.push(json!({"relative_root":base,"kind":"app","delivery_form":"portable",
        "primary_purpose":"application","source_declaration_state":"local_statement","proof":proof}));
   },
   Some(scanner::Outcome::NotConfirmed)=>{checks.insert(base,"not_confirmed");},
   None=>{checks.insert(base,"unavailable");}
  }
 }
 json!({"policy":POLICY,"groups":groups,"checks":checks})
}
type BasisKey=(String,String);
pub(super) type Basis=BTreeMap<BasisKey,(Value,Value)>;
fn valid_digest(v:&Value)->bool{v.as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')))}
fn same_volume(v:&Value,root:&Value)->bool{v["volume_id"]==root["volume_id"]&&v["file_id"].as_str().is_some_and(|s|!s.is_empty())}
fn validated<'a>(report:&'a Value,root:&Value)->R<BTreeMap<&'a str,&'a Value>>{
 let Some(c)=report.get("automatic_portable_classification")else{return Ok(BTreeMap::new())};
 let rows=c["groups"].as_array().ok_or_else(invalid_report)?;
 let checks=c["checks"].as_object().ok_or_else(invalid_report)?;
 let actual_groups=report["software_groups"]["groups"].as_array().ok_or_else(invalid_report)?.iter().filter_map(|g|Some((g["relative_root"].as_str()?,g))).collect::<BTreeMap<_,_>>();
 let actual_candidates=report["software_candidates"]["candidates"].as_array().ok_or_else(invalid_report)?.iter().filter_map(|g|Some((g["relative_root"].as_str()?,g))).collect::<BTreeMap<_,_>>();
 let owners=occupied(report);
 if c["policy"]!=POLICY||checks.len()!=actual_groups.len()||
    checks.iter().any(|(path,state)|!matches!(state.as_str(),Some("local_statement"|"not_confirmed"|"unavailable"))||
       !actual_groups.contains_key(path.as_str()))||
    checks.values().filter(|v|**v=="local_statement").count()!=rows.len(){return Err(invalid_report())}
 let mut by_path=BTreeMap::new();
 for row in rows{
  let path=row["relative_root"].as_str().ok_or_else(invalid_report)?;
  let p=&row["proof"];let entry=&p["entry"];let name=entry["basename"].as_str().ok_or_else(invalid_report)?;
  let docs=p["documents"].as_array().ok_or_else(invalid_report)?;
  let names=docs.iter().map(|d|d["name"].as_str()).collect::<Vec<_>>();
  let c=actual_candidates.get(path).ok_or_else(invalid_report)?;
  let group=actual_groups.get(path).ok_or_else(invalid_report)?;
  let id=&p["directory_identity"];
  if checks.get(path).is_none_or(|v|v!="local_statement")||row["kind"]!="app"||row["delivery_form"]!="portable"||row["primary_purpose"]!="application"||row["source_declaration_state"]!="local_statement"||
     p["fact"]!="portable_official"||p["publisher_authenticated"]!=false||p["execution_verified"]!=false||
     docs.is_empty()||docs.len()>source::MAX_DOCUMENTS||names.contains(&None)||!names.windows(2).all(|w|w[0]<w[1])||
     !docs.iter().all(|d|source::doc_name(d["name"].as_str().unwrap_or_default())&&same_volume(&d["stamp"]["identity"],root)&&
       d["stamp"]["size"].as_u64().is_some_and(|n|n<=scanner::DOC_BYTES as u64)&&valid_digest(&d["sha256"]))||
     !names.contains(&p["document"].as_str())||!same_volume(id,root)||p["directory_stamp"]["identity"]!=*id||id!=&report["manual_category_directory_identities"]["directories"][path]||
     p["volume_instance"]!=report["manual_category_directory_identities"]["volume_instance"]||
     c["direct_coverage"]!="completed"||c["observed_gap_in_subtree"]!=false||group["members"].as_array().is_none_or(|a|a.len()!=1)||
     excluded(&owners,path)||!same_volume(&entry["stamp"]["identity"],root)||
     direct_entries(c,path).get(name).copied()!=entry["stamp"]["size"].as_u64()||
     entry["pe"]["bytes_checked"]!=pandian_scanner::shallow_independent_entry::PE_BYTES_CHECKED||
     !matches!(entry["pe"]["subsystem"].as_u64(),Some(2|3))||by_path.insert(path,row).is_some(){return Err(invalid_report())}
 }
 Ok(by_path)
}
fn bound(row:&Value,key:&str)->Value{let mut v=row.clone();v["policy"]=json!(POLICY);v["basis_report_digest"]=json!(key);v}
pub(super) fn bind(groups:&mut [Group],report:&Value,root:&Value,key:&str)->R<()>{
 let mut rows=validated(report,root)?;
 for g in groups.iter_mut().filter(|g|g.family=="software_names"){
   if let Some(status)=report["automatic_portable_classification"]["checks"].get(&g.relative_root){
      g.evidence["portable_observation"]=status.clone();
      let dir=&report["manual_category_directory_identities"]["directories"][&g.relative_root];
      if status=="not_confirmed"&&dir.is_object(){
          g.evidence["portable_last_not_confirmed"]=json!({"basis_report_digest":key,"directory_identity":dir});
      }
   }
   if let Some(row)=rows.remove(g.relative_root.as_str()){g.evidence["automatic_portable_classification"]=bound(row,key);}
 }
 if !rows.is_empty(){return Err(invalid_report())}Ok(())
}
pub(super) fn collect(out:&mut Basis,key:&str,text:&str,report:&Value,root:&Value)->R<()>{
 if report.get("automatic_portable_classification").is_none(){return Ok(())}
 if digest(text.as_bytes())!=key{return Err(invalid_report())}
 let rows=validated(report,root)?;
 let groups=observed_groups(report,root)?;
 for (path,row) in rows{
  if !groups.iter().any(|g|g.family=="software_names"&&g.relative_root==path){return Err(invalid_report())}
  out.insert((key.into(),path.into()),(root.clone(),bound(row,key)));
 }
 Ok(())
}
pub(super) fn project(items:&mut [Value],basis:&Basis){
 for row in items{
  if row["source_family"]!="software_names"||row["category"]!="unclassified"||row["group_evidence"]["automatic_installed_classification"]["category"]=="installed"{continue}
  let stored=&row["group_evidence"]["automatic_portable_classification"];
  let Some(key)=stored["basis_report_digest"].as_str()else{continue};
  let Some(path)=row["relative_group_path"].as_str()else{continue};
  let Some((identity,expected))=basis.get(&(key.into(),path.into()))else{continue};
  if row["root_identity"]!=*identity||stored!=expected||(row["last_report_digest"]!=key&&row["group_evidence"]["portable_observation"]=="not_confirmed")||
   row["provisional_id"]!=digest(json!([identity["volume_id"],identity["file_id"],"software_names",path]).to_string().as_bytes()){continue}
  row["automatic_portable_role"]=json!({"historical":row["last_report_digest"]!=key,"policy":POLICY,"basis_report_digest":key,"category":"independent","delivery_form":"portable",
   "source_declaration_state":"local_statement","publisher_authenticated":false,"execution_verified":false,
   "entry_basename":stored["proof"]["entry"]["basename"],"document":stored["proof"]["document"]});
 }
}
#[cfg(test)]
mod regression;

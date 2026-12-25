//! Same-session informational trace for an already witnessed physical object.
//! The persisted projection contains only opaque witness IDs and a bounded bitfield.
use crate::observation_witness as w;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};

pub const MAX_BYTES:usize=2*1024*1024;
const FILE:usize=0;
const SOURCE:usize=1;
const RECOGNIZER:usize=2;
const RELATION:usize=3;
const FILTER:usize=4;
const STAGING:usize=5;
// Wire indices are immutable while schema_version=1.
const FACTS:[(&str,usize);34]=[
 ("same_scan_regular_file",FILE),("verified_local_runtime_reference",FILE),("statically_observed_manifest",FILE),
 ("native_provider_reopened_same_identity",SOURCE),("pe_version_fields_observed",SOURCE),
 ("registered_root_correlated",SOURCE),("registration_and_pe_product_fields_agree",SOURCE),
 ("system_application_path_exact_physical_match",SOURCE),("static_shortcut_exact_target",SOURCE),
 ("start_menu_target_preview_only",SOURCE),("source_conflict_reported",SOURCE),("recognized_entry_basis_unresolved",SOURCE),
 ("candidate_as_observed_object",RECOGNIZER),("candidate_mentions_this_entry_path",RECOGNIZER),
 ("candidate_entry_positive_physical_proof",RECOGNIZER),("candidate_listed_for_review",RECOGNIZER),
 ("verified_bundled_component_relation",RELATION),("verified_parent_membership_relation",RELATION),
 ("verified_other_typed_relation_from_file",RELATION),("builtin_cache_exclusion_applies",FILTER),
 ("explicit_scope_exclusion_exact",FILTER),("other_observed_recognizer_exclusion_exact",FILTER),
 ("same_session_candidate_staged",STAGING),("same_session_entry_mentioned_in_stage",STAGING),
 ("same_session_entry_physical_evidence_staged_needs_review",STAGING),("candidate_deferred_by_branch_coverage",STAGING),
 ("recognition_gate_limited",STAGING),("recognition_projection_unavailable",STAGING),("candidate_global_stage_gate_closed",STAGING),
 ("no_exact_path_nomination_in_returned_candidates",RECOGNIZER),
 ("no_file_source_in_complete_observed_relation_set",RELATION),
 ("staged_candidate_requires_review",STAGING),("pe_read_attempted_no_usable_fields",SOURCE),
 ("scoped_registry_examined_no_direct_match_attached",SOURCE)
];
const KNOWN_BITS:u64=(1<<FACTS.len())-1;
pub fn valid_bits(n:u64)->bool{n!=0&&n&!KNOWN_BITS==0&&n&1==1}
fn bit(name:&str)->u64{
 FACTS.iter().position(|(n,_)|*n==name).map_or(0,|i|1u64<<i)
}
fn add(bits:&mut u64,name:&str){*bits|=bit(name);}
pub fn public(mask:u64)->Value{
 let selected=|group|FACTS.iter().enumerate().filter_map(|(i,(name,g))|(*g==group&&mask&(1<<i)!=0).then_some(*name)).collect::<Vec<_>>();
 json!({"state":"same_round_attribution","file_signals":selected(FILE),"source_evidence":selected(SOURCE),
    "candidate_evidence":selected(RECOGNIZER),"relation_evidence":selected(RELATION),
    "filter_evidence":selected(FILTER),"staging_evidence":selected(STAGING),
    "empty_group_means_unknown_not_absence":true,"does_not_authorize_registration_or_launch":true})
}

pub fn witness_layout(rowset:&[Value])->String{
 let mut out=Sha256::new();
 out.update(b"pandian.observation-attribution.layout.v55\0");
 for row in rowset{if let Some(x)=row[0].as_str(){out.update(x.as_bytes());}}
 format!("{:x}",out.finalize())
}
pub fn valid_default(mask:u64)->bool{
 valid_bits(mask)&&mask&!(bit("same_scan_regular_file")|bit("recognition_gate_limited")|
    bit("recognition_projection_unavailable")|bit("no_exact_path_nomination_in_returned_candidates")|
    bit("no_file_source_in_complete_observed_relation_set"))==0
}
struct Proof<'a>{index:usize,vol:&'a str,file:&'a str,bits:u64}
pub(super) struct Ledger<'a>{files:BTreeMap<&'a str,Proof<'a>>,default:u64}
impl<'a> Ledger<'a>{
 pub(super) fn new(rec:&Value,witness:&Value,links:Vec<w::Link<'a>>,relations:&Value,exclusions:&Value,can_stage:bool)->Self{
   let mut default=bit("same_scan_regular_file");
   let gate=rec["source_coverage"]["recognition_gate"]["state"].as_str();
   match gate{
     Some("limited")=>add(&mut default,"recognition_gate_limited"),
     Some("unavailable")=>add(&mut default,"recognition_projection_unavailable"),
     _=>(),
   }
   let expected_candidates=rec["candidates"].as_array();
   if can_stage&&witness["state"]=="complete"&&witness["physical_coverage_complete"]==true&&gate==Some("no_rule_limits_reported")
       &&expected_candidates.is_some_and(|r|r.len()<=100_000){
      add(&mut default,"no_exact_path_nomination_in_returned_candidates");
   }
   if relations["state"]=="complete"&&relations["withheld"]==0&&witness["state"]=="complete"&&witness["physical_coverage_complete"]==true{
      add(&mut default,"no_file_source_in_complete_observed_relation_set");
   }
   let mut out=Self{files:BTreeMap::new(),default};
   // Reuse the witness producer's actual retained-row/order/identity index:
   // no per-file rehash, path cloning, or decoding of a second raw list.
   for w::Link{path,volume,file,index,local_runtime,manifest} in links{
     let mut bits=default;
     if local_runtime{add(&mut bits,"verified_local_runtime_reference");}
     if manifest{add(&mut bits,"statically_observed_manifest");}
     out.files.insert(path,Proof{index,vol:volume,file,bits});
   }
   for r in rec["native_observation_states_v55"].as_array().into_iter().flatten().take(w::MAX_ITEMS){
      let Some(p)=r["path"].as_str().and_then(|p|out.files.get_mut(p))else{continue};
      if !matches_identity(p,&r["identity"])||r["reopened"]!=true{continue}
      add(&mut p.bits,"native_provider_reopened_same_identity");
      for (name,fact) in [("pe","pe_version_fields_observed"),("registry_root","registered_root_correlated"),
           ("registry_pe_agreement","registration_and_pe_product_fields_agree"),("app_paths","system_application_path_exact_physical_match"),
           ("shortcut","static_shortcut_exact_target"),("menu_preview","start_menu_target_preview_only"),
           ("conflict","source_conflict_reported"),("entry_unresolved","recognized_entry_basis_unresolved"),
           ("pe_attempted_no_usable_fields","pe_read_attempted_no_usable_fields"),
           ("scoped_registry_no_direct_match_attached","scoped_registry_examined_no_direct_match_attached")]{
          if r[name]==true{add(&mut p.bits,fact);}
      }
   }
   for e in relations["edges"].as_array().into_iter().flatten(){
      let Some(p)=e["from"].as_str().and_then(|p|out.files.get_mut(p))else{continue};
      // Match this validated edge to the same file fingerprint. If a local
      // source path was represented, never retain the complete-set negative bit.
      p.bits&=!bit("no_file_source_in_complete_observed_relation_set");
      if !matches_identity(p,&e["from_identity"]){continue;}
      add(&mut p.bits,match e["kind"].as_str(){
         Some("bundled_component")=>"verified_bundled_component_relation",
         Some("parent_child")=>"verified_parent_membership_relation",
         _=>"verified_other_typed_relation_from_file",
      });
   }
   let mut cache=BTreeSet::new();
   for e in exclusions["events"].as_array().into_iter().flatten(){
      let Some(p)=e["relative_path"].as_str().filter(|p|w::path(p))else{continue};
      if e["source"]=="recognizer"&&e["status"]=="excluded_log"&&e["reason"]=="npm_temporary_execution_directory"
          &&e["rule_id"]=="builtin.npm_temporary_execution_directory"{cache.insert(p);}
      if let Some(row)=out.files.get_mut(p){
         if e["source"]=="recognizer"&&e["status"]=="excluded_log"{add(&mut row.bits,"other_observed_recognizer_exclusion_exact");}
         if e["source"]=="user_scope"&&e["status"]=="excluded"&&e["reason"]=="explicit_user_exclusion"{
            add(&mut row.bits,"explicit_scope_exclusion_exact");
         }
      }
   }
   if !cache.is_empty(){for (p,row) in &mut out.files{
      let mut scope=*p;loop{
         if cache.contains(scope){add(&mut row.bits,"builtin_cache_exclusion_applies");break;}
         let Some((parent,_))=scope.rsplit_once('/')else{break};scope=parent;
      }
   }}
   for r in expected_candidates.into_iter().flatten(){
      let gate=(!can_stage).then_some("candidate_global_stage_gate_closed");
      out.mark(r,RowMark::Recognized(gate));
   }
   out
 }
 pub(super) fn deferred(&mut self,row:&Value){self.mark(row,RowMark::Deferred);}
 pub(super) fn published(&mut self,row:&Value,tier:&str){self.mark(row,RowMark::Published(tier=="pending_review"));}
 fn mark(&mut self,row:&Value,step:RowMark){
   if let Some(r)=row["path"].as_str().and_then(|p|self.files.get_mut(p)){
      if matches!(step,RowMark::Recognized(_)){r.bits&=!bit("no_exact_path_nomination_in_returned_candidates");}
      if matches_identity(r,&row["identity"]){
         match step{
           RowMark::Recognized(gate)=>{add(&mut r.bits,"candidate_as_observed_object");if let Some(g)=gate{add(&mut r.bits,g);}},
           RowMark::Published(pending)=>{add(&mut r.bits,"same_session_candidate_staged");if pending{add(&mut r.bits,"staged_candidate_requires_review");}},
           RowMark::Deferred=>add(&mut r.bits,"candidate_deferred_by_branch_coverage"),
         }
         if row["tier"]=="pending_review"{add(&mut r.bits,"candidate_listed_for_review");}
      }
   }
   for e in row["entries"].as_array().into_iter().flatten(){
      let Some(r)=e["path"].as_str().and_then(|p|self.files.get_mut(p))else{continue};
      if matches!(step,RowMark::Recognized(_)){r.bits&=!bit("no_exact_path_nomination_in_returned_candidates");}
      let proof=matches_identity(r,&e["identity"])&&matches!(e["source_basis"].as_str(),
           Some("app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut"|"registry_pe_unique_under_complete_scope"))
           &&matches!(e["role"].as_str(),Some("primary"|"cli"));
      // A known mismatching identity means this is not even a same-file
      // nomination. A missing identity may still be a literal path mention.
      if !e["identity"].is_null()&&!matches_identity(r,&e["identity"]){continue;}
      match step{
         RowMark::Recognized(gate)=>{
             add(&mut r.bits,"candidate_mentions_this_entry_path");
             if proof{add(&mut r.bits,"candidate_entry_positive_physical_proof");}
             if row["tier"]=="pending_review"{add(&mut r.bits,"candidate_listed_for_review");}
             if let Some(g)=gate{add(&mut r.bits,g);}
         },
         RowMark::Deferred=>add(&mut r.bits,"candidate_deferred_by_branch_coverage"),
         RowMark::Published(pending)=>{
             add(&mut r.bits,"same_session_entry_mentioned_in_stage");
             if pending{add(&mut r.bits,"staged_candidate_requires_review");}
             if proof&&e["requires_review"]==true{add(&mut r.bits,"same_session_entry_physical_evidence_staged_needs_review");}
         },
      }
   }
 }
 pub(super) fn receipt(self,witness:&Value)->Value{
   let Some(rows)=witness["rows"].as_array()else{return Value::Null};
   let count=self.files.len();
   let mut sparse=self.files.into_values().filter_map(|p|(p.bits!=self.default).then_some((p.index,p.bits))).collect::<Vec<_>>();
   sparse.sort_unstable_by_key(|r|r.0);
   json!({"version":2,"witness_count":rows.len(),"covered_files":count,"witness_layout":witness_layout(rows),
       "default_mask":self.default,"sparse":sparse})
 }
}
#[derive(Clone,Copy)]
enum RowMark{Recognized(Option<&'static str>),Deferred,Published(bool)}
fn matches_identity(p:&Proof<'_>,id:&Value)->bool{
 id["volume_id"].as_str()==Some(p.vol)&&id["file_id"].as_str()==Some(p.file)
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::observation_witness as witness;
 #[test]fn positive_nomination_and_stage_stay_distinct(){
    let snapshot=json!({"run":{"status":"completed","incomplete":false},"observations":[
      {"path":"a/launch.cmd","kind":"file","identity":{"volume_id":"vol","file_id":"17"},"signals":["invokes_local_runtime"]},
      {"path":"a/other.exe","kind":"file","identity":{"volume_id":"vol","file_id":"18"}}
    ]});
    let input=witness::build(&snapshot,"00000000000000000000000000000012");
    let rec=json!({"observation_witness_input_v53":input,"source_coverage":{"recognition_gate":{"state":"no_rule_limits_reported"}},
      "candidates":[{"path":"a","kind":"app","tier":"pending_review","entries":[{"path":"a/launch.cmd","role":"primary"}]}]});
    let (private,links)=witness::project(&rec,"completed","vol");
    let mut trace=Ledger::new(&rec,&private,links,&json!({"state":"complete","withheld":0,"edges":[]}),&Value::Null,true);
    trace.published(&rec["candidates"][0],"pending_review");
    let bits=trace.files["a/launch.cmd"].bits;
    assert!(bits&bit("candidate_mentions_this_entry_path")!=0);
    assert!(bits&bit("verified_local_runtime_reference")!=0);
    assert!(bits&bit("same_session_entry_mentioned_in_stage")!=0);
    assert!(bits&bit("staged_candidate_requires_review")!=0);
    assert_eq!(bits&bit("same_session_entry_physical_evidence_staged_needs_review"),0);
    assert_ne!(trace.files["a/other.exe"].bits&bit("no_exact_path_nomination_in_returned_candidates"),0);
    let saved=trace.receipt(&private).to_string();
    for secret in ["launch.cmd","other.exe","volume_id","file_id","00000000000000000000000000000012"]{
       assert!(!saved.contains(secret));
    }
 }
 #[test]fn mismatching_native_identity_and_unverified_negative_are_not_claims(){
    let input=witness::build(&json!({"run":{"status":"completed","incomplete":true},"observations":[
       {"path":"SYNTHETIC.exe","kind":"file","identity":{"volume_id":"vol","file_id":"17"}}]}),"00000000000000000000000000000012");
    let rec=json!({"observation_witness_input_v53":input,"native_observation_states_v55":[
      {"path":"SYNTHETIC.exe","identity":{"volume_id":"vol","file_id":"18"},"reopened":true,"pe":true}],
      "source_coverage":{"recognition_gate":{"state":"no_rule_limits_reported"}},
      "candidates":[]});
    let (private,links)=witness::project(&rec,"completed","vol");
    let trace=Ledger::new(&rec,&private,links,&Value::Null,&Value::Null,true);
    assert_eq!(trace.files["SYNTHETIC.exe"].bits,bit("same_scan_regular_file"));
    assert!(!valid_bits(1<<40));
 }
}

#[cfg(test)]
mod sparse_tests{
 use super::*;
 #[test]fn defaults_are_sparse_and_truncation_cannot_prove_missing_nomination(){
    let make=|total:usize|{
      let mut raw=crate::observation_witness::build(&json!({"run":{"status":"completed","incomplete":false},"observations":[
          {"path":"ordinary.exe","kind":"file","identity":{"volume_id":"vol","file_id":"17"}}
      ]}),"11111111111111111111111111111111");
      raw["observed_total"]=json!(total);
      json!({"observation_witness_input_v53":raw,"source_coverage":{"recognition_gate":{"state":"no_rule_limits_reported"}},"candidates":[]})
    };
    let full=make(1);
    let (w,links)=crate::observation_witness::project(&full,"completed","vol");
    let full=Ledger::new(&full,&w,links,&Value::Null,&Value::Null,true).receipt(&w);
    assert_eq!(full["sparse"],json!([]));
    assert!(full["default_mask"].as_u64().unwrap()&bit("no_exact_path_nomination_in_returned_candidates")!=0);
    assert_eq!(full["covered_files"],1);
    let truncated=make(2);
    let (w,links)=crate::observation_witness::project(&truncated,"completed","vol");
    assert_eq!(w["state"],"partial");
    let receipt=Ledger::new(&truncated,&w,links,&Value::Null,&Value::Null,true).receipt(&w);
    assert_eq!(receipt["sparse"],json!([]));
    assert_eq!(receipt["default_mask"],1);
    assert!(valid_default(1)&&!valid_default(bit("pe_version_fields_observed")|1));
 }
}

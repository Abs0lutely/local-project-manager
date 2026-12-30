//! Current local source-declaration evidence; bounded metadata and exact
//! README bytes only. No program payload, publisher authentication, or run.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
use pandian_recognize_m1_dev::source_declaration as policy;
const MAX_CLAIMS:usize=128;
const MAX_BYTES:usize=2*1024*1024;
const MAX_DUR:Duration=Duration::from_secs(2);
const MAX_MEMBERS:usize=32;
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|(p,_)|p)}
fn leaf(p:&str)->&str{p.rsplit('/').next().unwrap_or("")}
fn full(root:&Path,p:&str)->std::path::PathBuf{if p=="."{root.into()}else{root.join(p)}}
fn rel(p:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(p)}
fn valid_id(v:&Value,vol:&str)->bool{v["volume_id"]==vol&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_:.".contains(&c)))}
fn stale()->CoreError{err("ERR_STALE_REVISION","交付来源声明、同轮覆盖或入口元数据已变化；请重新完整扫描，再确认登记")}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn key(c:&Value)->Option<&'static str>{
 if c["delivery_form"]=="portable"{Some("portable_official")}
 else if c["delivery_form"]=="self_deployed"{Some("self_deployed")}
 else if c["kind"]=="cli_tool"&&c["delivery_form"]=="unknown"{Some("independent_cli")}
 else{None}
}
fn source_rule(fact:&str)->&str{match fact{"portable_official"=>"portable.declared","self_deployed"=>"self-deployed.declared","independent_cli"=>"cli.independent",_=>""}}
fn target(c:&Value)->Option<&'static str>{
 let claim=key(c)?;
 c["declared_evidence"].as_array().is_some_and(|d|d.iter().any(|e|e["fact"]==claim)).then_some(claim)
}
fn has_signal(v:&Value,s:&str)->bool{v["signals"].as_array().is_some_and(|a|a.iter().any(|v|v==s))}
fn direct_manifest(n:&str)->bool{["pyproject.toml","requirements.txt","setup.py","package.json","Cargo.toml","go.mod","CMakeLists.txt"].contains(&n)}
struct Budget{started:std::time::Instant,bytes:usize,count:usize}
impl Budget{
 fn new()->Self{Self{started:std::time::Instant::now(),bytes:0,count:0}}
 fn check(&self)->bool{self.started.elapsed()<MAX_DUR&&self.count<=MAX_CLAIMS&&self.bytes<=MAX_BYTES}
 fn charge(&mut self,n:usize)->bool{self.bytes=self.bytes.saturating_add(n);self.check()}
}
fn proof(root:&Path,vol:&str,base:&str,c:&Value,idx:&BTreeMap<&str,&Value>,by_parent:&BTreeMap<&str,Vec<&str>>,git_omitted:&BTreeMap<&str,Vec<&str>>,b:&mut Budget)->Option<Value>{
 if !b.check()||!rel(base)||!valid_id(&c["identity"],vol){return None}
 let d=idx.get(base)?;if d["identity"]!=c["identity"]||d["kind"]!="directory"{return None}
 let all=by_parent.get(base)?;
 let mut names=all.iter().map(|p|leaf(p).to_owned()).collect::<BTreeSet<_>>();
 if names.len()!=all.len(){return None}
 for p in git_omitted.get(base).into_iter().flatten(){if !names.insert(leaf(p).into()){return None}}
 if names.len()>256||!b.check(){return None}
 let dir=pandian_scanner::jpackage_runtime::directory_names_receipt(&full(root,base))?;
 if dir["stamp"]["identity"]!=d["identity"]||dir["names_sha256"]!=hash(&json!(names))||dir["count"]!=names.len(){return None}
 let raw_docs=all.iter().copied().filter(|p|policy::doc_name(leaf(p))&&idx.get(p).is_some_and(|r|r["kind"]=="file")).collect::<Vec<_>>();
 if raw_docs.is_empty()||raw_docs.len()>policy::MAX_DOCUMENTS{return None}
 let mut docs=Vec::new();let mut text=Vec::new();
 for p in &raw_docs{
  let row=idx.get(p)?;if row["details"]["content_truncated"]!=false||!valid_id(&row["identity"],vol){return None}
  let size=row["size_bytes"].as_u64().filter(|n|*n<=8192)?;
  if !b.charge(size as usize){return None}
  let value=row["text"].as_str()?;
  let expected=json!({"identity":row["identity"],"size":size,"sha256":row["details"]["content_sha256"]});
  if pandian_scanner::observe_file_receipt(&full(root,p),8192).as_ref()!=Some(&expected){return None}
  docs.push(json!({"path":p,"stamp":expected}));text.push(Some(value));
 }
 let mut entries=Vec::new();
 for e in c["entries"].as_array()?.iter().filter(|e|e["role"]=="primary"||e["role"]=="unknown"){
  let ep=e["path"].as_str().filter(|p|rel(p)&&parent(p)==base)?;
  let r=idx.get(ep)?;if r["kind"]!="file"||!valid_id(&r["identity"],vol){return None}
  entries.push(ep);if entries.len()>MAX_MEMBERS{return None}
 }
 let entry_names=entries.iter().map(|p|leaf(p)).collect::<Vec<_>>();
 let manifest_paths=all.iter().copied().filter(|p|direct_manifest(leaf(p))&&idx.get(p).is_some_and(|r|r["kind"]=="file"&&valid_id(&r["identity"],vol))).collect::<Vec<_>>();
 let sources=entries.iter().copied().filter(|p|idx.get(p).is_some_and(|r|has_signal(r,"service_entry"))).collect::<Vec<_>>();
 let structural=has_signal(d,"service_entry")&&!manifest_paths.is_empty()&&!sources.is_empty();
 let policy::Resolution::Positive{document,claim}=policy::resolve(&text,&entry_names,structural)else{return None};
 if Some(claim.source.fact())!=target(c)||!c["declared_evidence"].as_array()?.iter().any(|e|e["fact"]==claim.source.fact()&&e["path"]==raw_docs[document]){return None}
 let (entry_paths,manifest): (Vec<&str>,Vec<&str>)=if let Some(n)=&claim.entry{
  (entries.iter().copied().filter(|p|leaf(p)==n).collect(),vec![])
 }else{(sources,manifest_paths)};
 if entry_paths.is_empty()||entry_paths.len()+manifest.len()>MAX_MEMBERS{return None}
 let mut members=Vec::new();
 for (role,paths) in [("entry",entry_paths),("manifest",manifest)]{
  for p in paths{if !b.check(){return None}
   let row=idx.get(p)?;let stamp=pandian_scanner::observe_regular_metadata_stamp(&full(root,p))?;
   if stamp["identity"]!=row["identity"]||stamp["size"]!=row["size_bytes"]{return None}
   members.push(json!({"path":p,"role":role,"stamp":stamp}));
  }
 }
 if !b.check()||pandian_scanner::jpackage_runtime::directory_names_receipt(&full(root,base)).as_ref()!=Some(&dir){return None}
 Some(json!({"policy":"local_source_declaration_v111_r2","fact":claim.source.fact(),"path":base,"directory":dir,"claim_document":raw_docs[document],"documents":docs,"members":members,"publisher_authenticated":false,"execution_verified":false}))
}
// Read-only explanation of a withheld proposal. None of these roles is a
// machine decision about program ownership, and no document text is emitted.
fn explain(c:&Value,idx:&BTreeMap<&str,&Value>,by:&BTreeMap<&str,Vec<&str>>,complete:bool,b:&mut Budget)->Option<Value>{
 let base=c["path"].as_str().filter(|p|rel(p))?;
 let paths=by.get(base)?.iter().copied().filter(|p|policy::doc_name(leaf(p))&&idx.get(p).is_some_and(|r|r["kind"]=="file"));
 let mut docs=Vec::new();let mut limited=false;let mut affirmative=false;let mut competing=false;let mut unparsed=false;let mut absent=false;
 for path in paths.take(policy::MAX_DOCUMENTS+1){
   if docs.len()>=policy::MAX_DOCUMENTS{limited=true;break}
   let r=idx.get(path)?;if !b.charge(r["text"].as_str().map_or(0,|t|t.len().min(8192))){return None}let role=match r["text"].as_str().filter(|s|r["details"]["content_truncated"]==false&&s.len()<=8192&&r["identity"].is_object()){
     None=>{absent=true;"not_fully_read"},
     Some(t)=>match policy::parse(t){
       policy::Claim::Positive(p)=>{affirmative=true;p.source.fact()},
       policy::Claim::Ambiguous=>"unresolved_source_wording",
       policy::Claim::None if policy::neutral_metadata(t)=>"neutral_metadata",
       policy::Claim::None if pandian_recognize_m1_dev::distribution_launch_names(t).is_some()=>{competing=true;"repack_statement"},
       policy::Claim::None if matches!(pandian_recognize_m1_dev::suite_declaration::parse(t),pandian_recognize_m1_dev::suite_declaration::Claim::Affirmative(_))=>{competing=true;"suite_statement"},
       policy::Claim::None=>{unparsed=true;"other_text_not_verified"}
     }
   };
   docs.push(json!({"path":path,"role":role}));
 }
 if docs.is_empty(){return None}
 let source_kinds=docs.iter().filter_map(|d|d["role"].as_str()).filter(|s|matches!(*s,"portable_official"|"independent_cli"|"self_deployed")).collect::<BTreeSet<_>>();
 let reason=if !complete||limited||absent{"incomplete_observation"}else if affirmative&&(competing||source_kinds.len()>1){"competing_statements"}else if affirmative&&unparsed{"unverified_side_document"}else{"needs_review"};
 Some(json!({"reason":reason,"documents":docs}))
}
/// Called only against the actual bounded scanner observation. Scope-wide
/// partial coverage cannot make a stronger source proposal. A local failure
/// withholds just this claim, not unrelated observed candidates.
pub(crate) fn project(root:&Path,snapshot:&Value,recognition:&mut Value,vol:&str,completed:bool){
 let Some(rows)=snapshot["observations"].as_array()else{return};
 let mut git_omitted:BTreeMap<&str,Vec<&str>>=BTreeMap::new();
 let complete=completed&&snapshot["coverage"].as_array().is_some_and(|v|v.iter().all(|r|{
   if r["status"]=="completed"{return true}
   if r["status"]=="excluded"&&r["reason"]=="git_objects_not_traversed"{if let Some(p)=r["path"].as_str().filter(|p|rel(p)&&leaf(p)==".git"){git_omitted.entry(parent(p)).or_default().push(p);return true}}
   false
 }));
 let index:BTreeMap<_,_>=rows.iter().filter_map(|r|Some((r["path"].as_str()?,r))).collect();
 let mut by_parent:BTreeMap<&str,Vec<&str>>=BTreeMap::new();
 for &p in index.keys().filter(|p|**p!="."){by_parent.entry(parent(p)).or_default().push(p);}
 let Some(candidates)=recognition["candidates"].as_array_mut()else{return};
 let mut b=Budget::new();
 for c in candidates.iter_mut(){
  let has_source=c["declared_evidence"].as_array().is_some_and(|a|a.iter().any(|e|matches!(e["fact"].as_str(),Some("portable_official"|"self_deployed"|"independent_cli"))));
  if has_source && target(c).is_none() && c["reason"]=="rule_conflict" {
    redact_unusable(c);c["source_declaration_state_v111"]=json!("ambiguous");continue
  }
  if c["reason"]=="source_declaration_ambiguous"{c["source_declaration_state_v111"]=json!("ambiguous");continue}
  if target(c).is_none(){continue}
  b.count=b.count.saturating_add(1);
  let receipt=if complete&&b.check()&&matches!(c["reason"].as_str(),Some("rule_evidence"|"imported_rule_proposal")){c["path"].as_str().and_then(|base|proof(root,vol,base,c,&index,&by_parent,&git_omitted,&mut b))}else{None};
  if let Some(r)=receipt{
   // The native Windows stage intentionally withholds ordinary roles
   // absent system installation evidence. A corroborated local named
   // declaration can label its own exact candidate entry, still locked.
   // Never override a Windows conflict or an imported rule's own extraction.
   if c["reason"]=="rule_evidence"&&c["tier"]=="auto_recommended"{
      // Builtin portability has exactly one explicitly named daily entry.
      // Other direct executable/script names are still useful candidates,
      // but naming them "primary" based on extension alone invents a role.
      // Withhold that guess; never infer a wrapper/component or disturb
      // independently witnessed native roles, custom or manual entries.
      let builtin_portable=r["fact"]=="portable_official"&&c["kind"]=="app"&&c["delivery_form"]=="portable"&&
         c["evidence"].as_array().and_then(|a|a.first()).is_some_and(|e|
           e["source"]=="builtin"&&e["rule"]=="portable.declared")&&
         r["members"].as_array().is_some_and(|a|a.len()==1&&a[0]["role"]=="entry");
      if let Some(entries)=c["entries"].as_array_mut(){for e in entries{
        let named=r["members"].as_array().is_some_and(|a|a.iter().any(|m|m["role"]=="entry"&&m["path"]==e["path"]));
        if named&&(e["role"]=="unknown"||(builtin_portable&&e["role"]=="primary")){
          e["role"]=json!("primary");e["requires_review"]=json!(true);
        }else if builtin_portable&&!named&&e["role"]=="primary"&&e["source_basis"].is_null()&&
                 e["identity"].is_null()&&e["created_by"].is_null() {
          e["role"]=json!("unknown");e["requires_review"]=json!(true);
        }
      }}
   }
   c["source_claim_v111"]=r;c["source_declaration_state_v111"]=json!("local_statement");
  }else{
   redact_unusable(c);c["source_declaration_state_v111"]=json!("unavailable");c["reason"]=json!("source_declaration_evidence_unavailable");
   c["tier"]=json!("pending_review");c["requires_review"]=json!(true);
   c["confidence"]=json!(c["confidence"].as_f64().unwrap_or(0.).min(0.69));
   c["delivery_form"]=json!("unknown");
   if c["kind"]!="project"{c["kind"]=json!("unknown");c["primary_purpose"]=json!("unknown");}
  }
 }
 // Diagnostics run after all proposal and receipt work, with a distinct
 // directory/byte/time budget. They cannot consume another item's proof budget.
 let mut diag=Budget::new();
 for c in candidates.iter_mut().filter(|c|c["source_declaration_state_v111"]=="ambiguous"){
  diag.count=diag.count.saturating_add(1);if !diag.check(){break}
  if let Some(ex)=explain(c,&index,&by_parent,complete,&mut diag){c["withheld_source_context_v112"]=ex}
 }
}
fn redact_unusable(c:&mut Value){
 if let Some(ev)=c["evidence"].as_array_mut(){ev.retain(|r|!(r["source"]=="builtin"&&matches!(r["rule"].as_str(),Some("portable.declared"|"self-deployed.declared"|"cli.independent"))));}
 if let Some(ev)=c["declared_evidence"].as_array_mut(){ev.retain(|r|!matches!(r["fact"].as_str(),Some("portable_official"|"self_deployed"|"independent_cli")));}
}
fn direct_of(base:&str,p:&str)->bool{rel(p)&&p!="."&&parent(p)==base}
fn guard_matches(root:&Path,g:&Value,b:&mut Budget)->bool{
 let Some(base)=g["path"].as_str().filter(|p|rel(p))else{return false};
 if !b.check()||g["policy"]!="local_source_declaration_v111_r2"||g["publisher_authenticated"]!=false||g["execution_verified"]!=false{return false}
 let Some(docs)=g["documents"].as_array().filter(|a|!a.is_empty()&&a.len()<=policy::MAX_DOCUMENTS)else{return false};
 let Some(mems)=g["members"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_MEMBERS)else{return false};
 if pandian_scanner::jpackage_runtime::directory_names_receipt(&full(root,base)).as_ref()!=Some(&g["directory"]){return false}
 let mut seen=BTreeSet::new();
 for d in docs{
  let Some(p)=d["path"].as_str().filter(|p|direct_of(base,p)&&policy::doc_name(leaf(p))&&seen.insert(*p))else{return false};
  let Some(size)=d["stamp"]["size"].as_u64().filter(|n|*n<=8192)else{return false};
  if !b.charge(size as usize)||pandian_scanner::observe_file_receipt(&full(root,p),8192).as_ref()!=Some(&d["stamp"]){return false}
 }
 let Some(claim)=g["claim_document"].as_str().filter(|p|seen.contains(p))else{return false};let _=claim;
 for m in mems{
  let Some(p)=m["path"].as_str().filter(|p|direct_of(base,p)&&seen.insert(*p))else{return false};
  if !b.check()||!matches!(m["role"].as_str(),Some("manifest"|"entry"))||pandian_scanner::observe_regular_metadata_stamp(&full(root,p)).as_ref()!=Some(&m["stamp"]){return false}
 }
 b.check()&&pandian_scanner::jpackage_runtime::directory_names_receipt(&full(root,base)).as_ref()==Some(&g["directory"])
}
/// Last complete candidate source receipt. Older weak source rule proposals
/// cannot be approved with a stale digest after this version is installed.
pub(crate) fn generic_guards(data:&Path,c:&Connection,sid:&str,ids:&[String])->R<Vec<Value>>{
 let mut guards=vec![];let mut budget=Budget::new();
 for id in ids{
  let (raw,ev):(String,String)=c.query_row("SELECT proposed_asset_json,evidence_json FROM discovery_candidates WHERE id=? AND scan_id=?",params![id,sid],|r|Ok((r.get(0)?,r.get(1)?)))?;
  let cand:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
  let claim=&cand["source_claim_v111"];
  let fact=if let Some(x)=key(&cand){x}else if cand["source_declaration_state_v111"]=="local_statement"{
    claim["fact"].as_str().filter(|f|matches!(*f,"portable_official"|"self_deployed"|"independent_cli")).ok_or_else(stale)?
  }else{continue};
  let evidence:Value=serde_json::from_str(&ev).map_err(|_|stale())?;
  if !evidence.as_array().is_some_and(|a|a.iter().any(|e|e["rule"]==source_rule(fact)&&e["source"]=="builtin"))&&cand["source_claim_v111"].is_null(){continue}
  let rid=cand["root_id"].as_str().ok_or_else(stale)?;
  let (root,volume,baseline,enabled):(String,Option<String>,Option<String>,bool)=c.query_row("SELECT path,volume_id,last_baseline_scan_id,is_enabled FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
  let root=Path::new(&root);let vol=volume.ok_or_else(stale)?;
  if !root.is_absolute()||root.ancestors().any(|p|p==data)||!enabled||baseline.as_deref()!=Some(sid){return Err(stale())}
  let current:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM scan_sessions WHERE id=?1 AND status='completed') AND ?1=(SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage v WHERE s.id=v.scan_id AND v.root_id=?2) ORDER BY s.rowid DESC LIMIT 1) AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status!='completed' AND NOT(status='excluded' AND reason_code='git_objects_not_traversed')) AND NOT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",params![sid,rid],|r|r.get(0))?;
  if !current||cand["source_declaration_state_v111"]!="local_statement"||claim["fact"]!=fact||claim["path"]!=cand["path"]||claim["directory"]["stamp"]["identity"]!=cand["identity"]||!valid_id(&cand["identity"],&vol){return Err(stale())}
  if guards.len()>=32{return Err(err("ERR_VALIDATION","一次最多核验32个本地来源声明，请分批登记"))}
  if !guard_matches(root,claim,&mut budget){return Err(stale())}
  guards.push(json!({"root":root,"receipt":claim}));
 }
 Ok(guards)
}
pub(crate) fn matches_path(p:&Path,g:&Value)->bool{
 let Some(root)=g["root"].as_str().map(Path::new)else{return false};let receipt=&g["receipt"];
 let Some(base)=receipt["path"].as_str().filter(|p|rel(p))else{return false};
 p!=full(root,base)||guard_matches(root,receipt,&mut Budget::new())
}

#[cfg(all(test,target_os="linux"))]
mod tests{
 use super::*;
 /// Deliberately exercise the role withheld by the native stage using
 /// a real filesystem receipt; this is a test seam, not a Windows provider run.
 #[test]fn local_named_unknown_role_is_locked_but_native_conflict_stays_unknown(){
  let base=std::env::temp_dir().join(format!("pd-v111-role-{}",std::process::id()));
  let root=base.join("root");let stage=base.join("stage");std::fs::create_dir_all(&root).unwrap();std::fs::create_dir(&stage).unwrap();
  std::fs::write(root.join("README.md"),"Official portable edition distributed directly by the publisher; run Main.exe.").unwrap();
  std::fs::write(root.join("Main.exe"),"inert metadata, never execute").unwrap();
  let snapshot=pandian_scanner::scan(&pandian_scanner::Config{root:root.clone(),stage,depth:32,exclude:BTreeSet::new(),cancel_file:None},|_|false).unwrap();
  let id=snapshot["observations"].as_array().unwrap().iter().find(|v|v["path"]==".").unwrap()["identity"].clone();
  let vol=id["volume_id"].as_str().unwrap();
  for (reason,tier,expected) in [("rule_evidence","auto_recommended","primary"),("windows_entry_requires_verification","pending_review","unknown")]{
    let mut x=json!({"candidates":[{"path":".","identity":id,"kind":"app","delivery_form":"portable","primary_purpose":"application","confidence":0.92,"tier":tier,"reason":reason,"declared_evidence":[{"fact":"portable_official","path":"README.md"}],"entries":[{"path":"Main.exe","role":"unknown","requires_review":true}]}]});
    project(&root,&snapshot,&mut x,vol,true);
    assert_eq!(x["candidates"][0]["entries"][0]["role"],expected);
    assert_eq!(x["candidates"][0]["entries"][0]["requires_review"],true);
    assert_eq!(x["candidates"][0]["source_declaration_state_v111"],if expected=="primary"{"local_statement"}else{"unavailable"});
  }
  eprintln!("retained synthetic metadata at {}",base.display());
 }
}

#[cfg(all(test,target_os="linux"))]
mod entry_roles_regression;

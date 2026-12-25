//! V122 local, explicitly scoped boundary question. PE claims are neither
//! authenticated publishers nor independently verified executable roles.
use super::*;
use std::{path::{Path,PathBuf},collections::{BTreeMap,BTreeSet}};
use sha2::{Sha256,Digest};
pub(super) fn generic_context(n:&str)->bool{
 let n=n.to_ascii_lowercase();
 matches!(n.as_str(),"runtime"|"runtimes"|"resources"|"plugins"|"plugin"|"components"|"component"|"dependencies"|"deps"|"lib"|"libs"|"node_modules"|"site-packages"|"conda-meta"|".venv"|"venv"|"env"|"build"|"dist"|"bin"|"scripts"|"cache"|".git")||n.ends_with(".asar.unpacked")
}
pub(super) fn maintenance_like(n:&str)->bool{
 let n=n.trim_end_matches(".exe");
 ["unins","uninstall","update","updater","repair","crash","mainten","setup","install","helper","service","redist"].iter().any(|p|n.starts_with(p)||n.ends_with(p))
}
pub(super) fn generic_claim(s:&str)->bool{
 let common=["simple","generic","universal","default","launcher","launch","wrapper","host","runtime","interpreter","bootstrap","stub","tool","utility","user","app","application","program","software","executable","portable","engine","runner","adapter","agent","service","manager","toolkit","启动器","运行时","通用启动器","包装器","宿主","解释器","工具","通用","简单","程序","应用","软件"];
 let words=s.split(|c:char|!c.is_alphanumeric()).filter(|w|!w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
 // Whole-token bounded segmentation permits "SimpleLauncher" / punctuation
 // and equivalent compounds, not substring matching ("AcmeLauncher" is not generic).
 fn entirely_generic(w:&str,words:&[&str])->bool{
  if w.len()>256{return false}let mut reachable=BTreeSet::from([0usize]);
  for pos in 0..w.len(){if !reachable.contains(&pos)||!w.is_char_boundary(pos){continue}let tail=&w[pos..];
   for token in words{if tail.starts_with(token){reachable.insert(pos+token.len());}}
   if let Some(c)=tail.chars().next().filter(|c|c.is_numeric()){reachable.insert(pos+c.len_utf8());}
  }
  reachable.contains(&w.len())
 }
 // Normalize separators before recognizing a strictly numeric terminal
 // version suffix (v2, Version-2.3, 版本 2). Not a substring blacklist.
 // A real product prefix that contains any distinctive word still survives.
 let combined=words.concat();
 let head=combined.trim_end_matches(|c:char|c.is_numeric());
 let reduced=if head.len()<combined.len(){["version","版本","v"].iter().find_map(|suffix|head.strip_suffix(*suffix)).unwrap_or(combined.as_str())}else{combined.as_str()};
 reduced.is_empty()||entirely_generic(reduced,&common)
}
pub(super) fn normalized(s:&str)->String{s.chars().filter(|c|c.is_alphanumeric()).flat_map(char::to_lowercase).collect()}
pub(super) fn leaf(p:&str)->bool{!p.is_empty()&&p!="."&&p!=".."&&p.len()<=255&&!p.contains(['/', '\\',':'])&&!p.chars().any(char::is_control)}
pub(super) fn physical(o:&Value,vol:&str)->bool{o["identity"]["volume_id"]==vol&&o["identity"]["file_id"].as_str().is_some_and(|s|!s.is_empty())}
pub(super) fn ordinary<'a>(o:&'a Value,vol:&str)->bool{o["kind"]=="file"&&physical(o,vol)&&o["size_bytes"].as_u64().is_some_and(|n|n>0)}
fn decline(why:&str)->Value{json!({"state":"unknown","reason":why,"ownership_verified":false,"selected_primary":null})}
pub(super) fn project(root:&Path,snapshot:&Value,rec:&Value,vol:&str,recheck:impl Fn(&Path)->Option<Value>)->(Value,Option<Value>){
 let no=|s:&str|(decline(s),None);
 if snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false||
    !snapshot["coverage"].as_array().is_some_and(|c|!c.is_empty()&&c.iter().all(|r|r["status"]=="completed")){return no("incomplete_scope")}
 if !rec["candidates"].as_array().is_some_and(Vec::is_empty)||!rec["relations"].as_array().is_some_and(Vec::is_empty)||
    rec["exclusions"].as_array().is_some_and(|a|!a.is_empty())||rec["resources"].as_array().is_some_and(|a|!a.is_empty()){return no("existing_boundary_or_conflicting_evidence")}
 if root.parent().is_none()||root.components().any(|c|c.as_os_str().to_str().is_some_and(generic_context)){return no("possibly_nested_environment_or_package")}
 let Some(observations)=snapshot["observations"].as_array()else{return no("no_observations")};
 let map:BTreeMap<&str,&Value>=observations.iter().filter_map(|o|Some((o["path"].as_str()?,o))).collect();
 let Some(anchor)=map.get(".").filter(|r|r["kind"]=="directory"&&physical(r,vol))else{return no("root_identity_missing")};
 if observations.iter().any(|o|{
   let p=o["path"].as_str().unwrap_or("");
   let n=p.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
   o["signals"].as_array().is_some_and(|a|a.iter().any(|s|matches!(s.as_str(),Some("environment"|"user_trained"|"git_repo"|"model_resource"|"third_party_distribution"))))||
   matches!(n.as_str(),"conda-meta"|"pyvenv.cfg"|"package.json"|"cargo.toml"|"pyproject.toml"|"cmakelists.txt"|".git"|"site-packages"|"activate.bat"|"activate.ps1")||n.ends_with("._pth")||
   n.ends_with(".asar.unpacked")
 }){return no("potential_project_environment_or_embedded_boundary")}
 let pe=&rec["scoped_pe_v117"];
 if pe["state"]!="attempted"||pe["eligible"]!=pe["attempted"]{return no("bounded_or_unavailable_pe_claims")}
 let claims:BTreeMap<&str,&Value>=pe["items"].as_array().into_iter().flatten().filter_map(|x|Some((x["path"].as_str()?,x))).collect();
 let mut normal=vec![];let mut support=vec![];let mut libs=vec![];let mut docs=vec![];let mut sides=vec![];
 for (&path,o) in &map{
   let n=path.to_ascii_lowercase();
   if path=="."{continue}
   if n.ends_with(".exe") {
    // Any nested EXE remains potentially independent/versioned/embedded.
    // No root grouping if the exact boundary could hide it.
    if !leaf(path)||!ordinary(o,vol){return no("nested_or_unverified_executable")}
    if maintenance_like(&n){continue}
    let Some(c)=claims.get(path).filter(|c|c["identity"]==o["identity"]&&["product","publisher","version"].iter().all(|k|c[*k].as_str().is_some_and(|v|!v.is_empty())))else{return no("missing_normal_pe_claim")};
    normal.push((path,*o,*c));
   }else if leaf(path)&&ordinary(o,vol) {
    if n.ends_with(".dll"){libs.push((path,*o))}
    else if matches!(n.as_str(),"license"|"license.txt"|"licence"|"licence.txt"|"copying"|"copying.txt"|"readme"|"readme.txt"|"readme.md"|"changelog.txt"|"notice.txt"){docs.push((path,*o))}
    else if n.ends_with(".exe.manifest")||n.ends_with(".exe.config"){sides.push((path,*o))}
   }
 }
 if normal.is_empty()||normal.len()>8{return no("no_bounded_normal_pe_set")}
 let first=normal[0].2;
 if normal.iter().any(|(_,_,c)|["product","publisher","version"].iter().any(|k|c[*k]!=first[*k])){return no("competing_local_product_claims")}
 if generic_claim(first["product"].as_str().unwrap()){return no("generic_product_claim_without_independent_boundary")}
 let mut ids=BTreeSet::new();
 if normal.iter().any(|(_,o,_)|!ids.insert(o["identity"]["file_id"].as_str().unwrap())){return no("aliased_executable_identity")}
 // Even two matching different PE declarations are one evidence axis.
 // A genuine direct DLL-shaped support file and explicit companion layout
 // are necessary; a filename ending in dll is not sufficient.
 if libs.len()>16{return no("support_metadata_budget")}
 let Some((lib,dll_digest))=libs.iter().find_map(|(p,o)|Some(((*p,*o),pandian_scanner::scoped_pe::direct_dll_header(root,p,&anchor["identity"],&o["identity"],o["size_bytes"].as_u64()?)?)))else{return no("no_verified_dll_header_support")};
 let side=sides.iter().find(|(p,_)|normal.iter().any(|(exe,_,_)|p.to_ascii_lowercase()==exe.to_ascii_lowercase()+".manifest"||p.to_ascii_lowercase()==exe.to_ascii_lowercase()+".config")).copied();
 let product=normalized(first["product"].as_str().unwrap());
 let agrees=normal.iter().any(|(exe,_,_)|exe.rsplit_once('.').is_some_and(|(stem,_)|normalized(stem)==product));
 let basis=if let Some(side)=side{
   support.push((side,"matching_sidecar"));support.push((lib,"adjacent_pe_dll_header"));
   "direct_pe_and_paired_sidecar_layout"
 }else if let Some(doc)=docs.first().copied().filter(|_|agrees){
   support.push((lib,"adjacent_pe_dll_header"));support.push((doc,"adjacent_document_marker"));
   "direct_pe_product_stem_and_document_layout"
 }else{return no("independent_support_axis_unproven")};

 for ((_,o),_) in &support{if !ids.insert(o["identity"]["file_id"].as_str().unwrap()){return no("aliased_support_object")}}
 if recheck(root).as_ref()!=Some(&anchor["identity"]){return no("root_identity_changed")}
 let stable_file=|p:&str,o:&Value|pandian_scanner::observe_resource_stamp(&root.join(p)).is_some_and(|r|r["identity"]==o["identity"]&&r["size_bytes"]==o["size_bytes"]&&r["link_count"]==1);
 for (p,o,_) in &normal{if !stable_file(p,o){return no("pe_identity_size_or_link_changed")}}
 for ((p,o),_) in &support{if !stable_file(p,o){return no("support_identity_size_or_link_changed")}}
 if recheck(root).as_ref()!=Some(&anchor["identity"]){return no("root_identity_changed")}
 let Some(root_stamp)=pandian_scanner::observe_directory_receipt(root).filter(|s|s["identity"]==anchor["identity"])else{return no("root_stamp_unavailable")};
 let mut pe_rows=vec![];for (p,o,c) in &normal{
   let Some(stamp)=pandian_scanner::observe_regular_metadata_stamp(&root.join(p)).filter(|s|s["identity"]==o["identity"]&&s["size"]==o["size_bytes"])else{return no("pe_stamp_unavailable")};
   pe_rows.push(json!({"path":p,"identity":o["identity"],"size_bytes":o["size_bytes"],"stamp":stamp,"product":c["product"],"publisher":c["publisher"],"version":c["version"]}));
 }
 let mut support_rows=vec![];for ((p,o),why) in &support{
   let Some(stamp)=pandian_scanner::observe_regular_metadata_stamp(&root.join(p)).filter(|s|s["identity"]==o["identity"]&&s["size"]==o["size_bytes"])else{return no("support_stamp_unavailable")};
   support_rows.push(json!({"path":p,"identity":o["identity"],"size_bytes":o["size_bytes"],"stamp":stamp,"basis":why,"dll_structure_sha256":if *why=="adjacent_pe_dll_header"{json!(dll_digest)}else{Value::Null}}));
 }
 let receipt=json!({"state":"boundary_question","policy":"v122_r4_current_two_axes","basis":basis,"pe_claims":pe_rows,"support":support_rows,"root_identity":anchor["identity"],"root_stamp":root_stamp,"ownership_verified":false,"selected_primary":null,"authenticated_publisher":false,"delivery_verified":false});
 if !fresh(root,&receipt){return no("boundary_evidence_changed")}
 let digest=format!("{:x}",Sha256::digest(json!(["pandian.root-boundary-question.v122",receipt]).to_string().as_bytes()));
 let candidate=json!({"path":".","kind":"unknown","delivery_form":"unknown","primary_purpose":"unknown","tier":"pending_review","confidence":0.35,"reason":"local_software_boundary_question_v122","identity":anchor["identity"],"entries":[],"protected":false,"requires_review":true,"decision_evidence_digest":digest,"evidence":[{"rule":"builtin.local_software_boundary_question_v122","source":"builtin","kind":"unknown","delivery":"unknown","confidence":0.35}],"root_review_v122":receipt});
 (receipt,Some(candidate))
}

/// Bounded, observation-only diagnostic projection. Deliberately separate
/// from the root decision/digest and its freshness checks. No extra I/O.
pub(super) fn diagnostics(snapshot:&Value,rec:&Value,decision:&Value,vol:&str)->Value{
 let Some(obs)=snapshot["observations"].as_array()else{return Value::Null};
 const LIMIT:usize=20_000;
 let trunc=obs.len()>LIMIT;
 let complete=!trunc&&snapshot["run"]["status"]=="completed"&&snapshot["run"]["incomplete"]==false&&
   snapshot["coverage"].as_array().is_some_and(|c|!c.is_empty()&&c.iter().all(|r|r["status"]=="completed"));
 let(mut direct,mut nested,mut ordinary_exe,mut maintenance,mut dll_names,mut dll_eligible,mut docs,mut sides)=(0u64,0u64,0u64,0u64,0u64,0u64,0u64,0u64);
 for o in obs.iter().take(LIMIT){
  let Some(p)=o["path"].as_str()else{continue};let n=p.to_ascii_lowercase();
  if n.ends_with(".exe"){
   if leaf(p){direct+=1;if ordinary(o,vol){ordinary_exe+=1;}if maintenance_like(&n){maintenance+=1;}}else{nested+=1;}
  }else if leaf(p)&&n.ends_with(".dll"){dll_names+=1;if ordinary(o,vol){dll_eligible+=1;}}
  else if leaf(p)&&ordinary(o,vol){
   if matches!(n.as_str(),"license"|"license.txt"|"licence"|"licence.txt"|"copying"|"copying.txt"|"readme"|"readme.txt"|"readme.md"|"changelog.txt"|"notice.txt"){docs+=1;}
   else if n.ends_with(".exe.manifest")||n.ends_with(".exe.config"){sides+=1;}
  }
 }
 let count=|key:&str|rec[key].as_array().map(|a|a.len().min(LIMIT+1) as u64);
 let config=rec["exclusions"].as_array().map(|a|a.iter().take(LIMIT).filter(|e|e["reason"]=="configuration_without_project_evidence").count() as u64);
 let reason=decision["reason"].as_str().unwrap_or("");
 // Distinguish no observed direct DLL from a present but unverified DLL,
 // and an earlier gate where the DLL probe did not run at all.
 let dll_state=if reason=="no_verified_dll_header_support"{
  if complete&&dll_names==0{"no_observed_direct_dll"}else if complete&&dll_eligible==0{"observed_direct_dll_not_eligible"}else{"attempted_no_verified_direct_dll"}
 }else if decision["state"]=="boundary_question"||matches!(reason,"independent_support_axis_unproven"|"aliased_support_object"|"root_identity_changed"|"pe_identity_size_or_link_changed"|"support_identity_size_or_link_changed"|"root_stamp_unavailable"|"pe_stamp_unavailable"|"support_stamp_unavailable"|"boundary_evidence_changed"){"verified_direct_dll_at_gate"}
 else{"not_evaluated_by_root_gate"};
 json!({"schema":"v123_root_diagnostics","observation_count_limit":LIMIT,"observations_truncated":trunc,"observation_scope_complete":complete,
  "direct_exe_names":direct,"nested_exe_names":nested,"direct_ordinary_exe":ordinary_exe,"direct_maintenance_like_names":maintenance,
  "direct_dll_names":dll_names,"direct_dll_eligible_metadata":dll_eligible,"direct_document_markers":docs,"direct_sidecar_names":sides,
  "dll_gate_state":dll_state,"candidate_rows":count("candidates"),"relation_rows":count("relations"),"exclusion_rows":count("exclusions"),"resource_rows":count("resources"),"configuration_without_project_evidence_count_lower_bound":config,
  "ownership_verified":false,"selected_primary":null})
}

/// Fail closed for old receipts or changing current root / participating
/// ordinary files. Only the exact direct PE fields and bounded DLL structure
/// already used in a question are reread. Sidecars/docs are not content-read.
pub(super) fn fresh(root:&Path,v:&Value)->bool{
 if v["policy"]!="v122_r4_current_two_axes"||v["state"]!="boundary_question"||v["root_stamp"]["identity"]!=v["root_identity"]||pandian_scanner::observe_directory_receipt(root).as_ref()!=Some(&v["root_stamp"]){return false}
 let Some(vol)=v["root_identity"]["volume_id"].as_str()else{return false};
 let Some(pe)=v["pe_claims"].as_array().filter(|a|!a.is_empty()&&a.len()<=8)else{return false};
 let Some(support)=v["support"].as_array().filter(|a|a.len()==2)else{return false};
 let mut seen=BTreeSet::new();let mut observed=vec![json!({"path":".","kind":"directory","identity":v["root_identity"]})];let mut paths=BTreeSet::new();
 let metadata=|r:&Value|{let Some(p)=r["path"].as_str().filter(|p|leaf(p))else{return false};
   let Some(size)=r["size_bytes"].as_u64()else{return false};
   r["identity"]["volume_id"]==vol&&r["stamp"]["identity"]==r["identity"]&&r["stamp"]["size"]==size&&
   pandian_scanner::observe_regular_metadata_stamp(&root.join(p)).as_ref()==Some(&r["stamp"])&&pandian_scanner::observe_resource_stamp(&root.join(p)).is_some_and(|s|s["identity"]==r["identity"]&&s["size_bytes"]==size&&s["link_count"]==1)
 };
 for r in pe.iter().chain(support){if !metadata(r)||!seen.insert(r["identity"]["file_id"].as_str().unwrap_or("")){return false}}
 for r in pe{let Some(p)=r["path"].as_str().filter(|p|p.to_ascii_lowercase().ends_with(".exe"))else{return false};
  paths.insert(p);observed.push(json!({"path":p,"kind":"file","identity":r["identity"],"size_bytes":r["size_bytes"]}));
 }
 let snapshot=json!({"run":{"status":"completed"},"observations":observed});
 let current=pandian_scanner::scoped_pe::collect(root,&snapshot,vol,&paths);
 let Some(items)=current["items"].as_array().filter(|a|a.len()==pe.len())else{return false};
 if current["state"]!="attempted"||!pe.iter().all(|r|items.iter().any(|x|["path","identity","product","publisher","version"].iter().all(|k|x[*k]==r[*k]))){return false}
 let mut dll=0;
 for r in support{match r["basis"].as_str(){Some("adjacent_pe_dll_header")=>{
   dll+=1;if pandian_scanner::scoped_pe::direct_dll_header(root,r["path"].as_str().unwrap(),&v["root_identity"],&r["identity"],r["size_bytes"].as_u64().unwrap()).as_deref()!=r["dll_structure_sha256"].as_str(){return false}
 },Some("matching_sidecar"|"adjacent_document_marker")=>{},_=>return false}}
 dll==1&&pe.iter().chain(support).all(metadata)&&pandian_scanner::observe_directory_receipt(root).as_ref()==Some(&v["root_stamp"])
}
pub(super) fn require_fresh_candidate(c:&Connection,sid:&str,id:&str)->R<Option<(PathBuf,Value)>>{
 let row:Option<(String,String,String)>=c.query_row("SELECT d.proposed_asset_json,d.evidence_json,r.path FROM discovery_candidates d JOIN scan_roots r ON r.id=json_extract(d.proposed_asset_json,'$.root_id') WHERE d.scan_id=? AND d.id=?",params![sid,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
 let Some((prop,ev,path))=row else{return Ok(None)};
 let parse=|s:&str|serde_json::from_str::<Value>(s).map_err(|_|err("ERR_DB_INCOMPATIBLE","候选证据无法读取"));
 let p=parse(&prop)?;let e=parse(&ev)?;
 // V124's container question cannot be accepted, bulk classified or pinned
 // as an asset: user must choose an exact file (or skip/reject the question).
 if !p["root_review_v124"].is_null()||e.as_array().is_some_and(|a|a.iter().any(|v|v["rule"]=="builtin.local_software_boundary_question_v124")){
  return Err(err("ERR_VALIDATION","此目录仅为人工边界问题，请先选择实际使用的文件；不能整目录登记或归类"));
 }
 if p["root_review_v122"].is_null()&&!e.as_array().is_some_and(|a|a.iter().any(|v|v["rule"]=="builtin.local_software_boundary_question_v122")){return Ok(None)}
 let rec=p["root_review_v122"].clone();let root=PathBuf::from(path);
 let summary:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.root_review_v122') AS BLOB))<=65536 THEN json_extract(summary_json,'$.root_review_v122') END FROM scan_sessions WHERE id=?",[sid],|r|r.get(0)).optional()?.flatten();
 if p["path"]!="."||p["identity"]!=rec["root_identity"]||summary.as_deref().map(parse).transpose()?.as_ref()!=Some(&rec)||!fresh(&root,&rec){return Err(err("ERR_STALE_REVISION","此软件边界证据已变化或缺少当前证明，请重新扫描"))}
 Ok(Some((root,rec)))
}


#[cfg(test)]
mod diagnostics_v123_tests{
 use super::*;
 #[test]fn separates_absent_dll_from_present_unverified_and_not_evaluated(){
  let file=|p:&str|json!({"path":p,"kind":"file","identity":{"volume_id":"v","file_id":p},"size_bytes":64});
  let mut snap=json!({"run":{"status":"completed","incomplete":false},"coverage":[{"status":"completed"}],"observations":[file("App.exe")]});
  let rec=json!({"candidates":[],"relations":[],"exclusions":[{"reason":"configuration_without_project_evidence"}],"resources":[]});
  let denied=decline("no_verified_dll_header_support");
  let first=diagnostics(&snap,&rec,&denied,"v");
  assert_eq!(first["dll_gate_state"],"no_observed_direct_dll");
  assert_eq!(first["configuration_without_project_evidence_count_lower_bound"],1);
  snap["observations"].as_array_mut().unwrap().push(file("App.dll"));
  assert_eq!(diagnostics(&snap,&rec,&denied,"v")["dll_gate_state"],"attempted_no_verified_direct_dll");
  assert_eq!(diagnostics(&snap,&rec,&decline("existing_boundary_or_conflicting_evidence"),"v")["dll_gate_state"],"not_evaluated_by_root_gate");
  assert_eq!(diagnostics(&snap,&rec,&decline("independent_support_axis_unproven"),"v")["dll_gate_state"],"verified_direct_dll_at_gate");
 }
}

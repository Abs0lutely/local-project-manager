//! V124: independent user question, never a program, ownership or launch assertion.
use super::*;
use crate::root_review::{generic_context,generic_claim,maintenance_like,leaf,physical,ordinary,normalized};
use std::{collections::{BTreeSet,BTreeMap},path::PathBuf,time::Instant};
const MAX_DIRS:usize=128;
const MAX_PROGRAMS:usize=16;
const MAX_OBS:usize=20_000;
const POLICY:&str="v124_r2_manual_boundary_axes";
const LEGACY_POLICY:&str="v124_manual_boundary_only";
const RULE:&str="builtin.local_software_boundary_question_v124";
fn valid_relative(p:&str)->bool{p=="."||p.len()<=2048&&p.split('/').all(leaf)}
fn direct_path(p:&str)->bool{leaf(p)&&p.to_ascii_lowercase().ends_with(".exe")}
fn file_stamp(root:&Path,p:&str,o:&Value)->Option<Value>{
 let s=pandian_scanner::observe_regular_metadata_stamp(&root.join(p))?;
 let r=pandian_scanner::observe_resource_stamp(&root.join(p))?;
 (s["identity"]==o["identity"]&&s["size"]==o["size_bytes"]&&r["identity"]==o["identity"]&&r["size_bytes"]==o["size_bytes"]&&r["link_count"]==1).then_some(s)
}
// A separate directory object and exact path layout are a weak contextual
// axis only. No edit-distance, prefix, version stripping or inferred owner.
fn product_stem_agrees(program:&Value)->bool{
 let Some(p)=program["path"].as_str().and_then(|p|p.rsplit_once('.').map(|(s,_)|s))else{return false};
 let Some(product)=program["claim"]["product"].as_str()else{return false};
 !generic_claim(product)&&!generic_claim(p)&&!normalized(p).is_empty()&&normalized(p)==normalized(product)
}
fn exact_root_layout(root:&Path,programs:&[Value])->bool{
 if programs.len()!=1||!product_stem_agrees(&programs[0]){return false}
 let Some(label)=root.file_name().and_then(|p|p.to_str()).filter(|p|leaf(p)&&!generic_claim(p))else{return false};
 normalized(label)==normalized(programs[0]["claim"]["product"].as_str().unwrap_or(""))
}
fn paired_sidecar(p:&str,programs:&[Value])->bool{
 let l=p.to_ascii_lowercase();
 programs.iter().any(|x|x["path"].as_str().is_some_and(|n|[format!("{n}.manifest").to_ascii_lowercase(),format!("{n}.config").to_ascii_lowercase()].contains(&l)))
}
fn release_marker(p:&str)->bool{
 matches!(p.to_ascii_lowercase().as_str(),"license"|"license.txt"|"license.md"|"licence"|"licence.txt"|"licence.md"|"copying"|"copying.txt"|"copying.md"|"readme"|"readme.txt"|"readme.md"|"changelog.txt"|"changelog.md"|"notice.txt")
}
/// Same narrow deterministic policy at scan and every manual action.
/// DLL and documents are observations, not proof of ownership or imports.
fn basis(root:&Path,programs:&[Value],support:&[Value])->Option<&'static str>{
 let n=programs.len();let claims=programs.iter().filter(|p|p["claim"].is_object()).count();
 let dll=support.iter().filter(|p|p["kind"]=="nearby_dll_structure_not_affiliation").count();
 let side=support.iter().filter(|p|p["kind"]=="matching_sidecar_name_not_affiliation"&&p["path"].as_str().is_some_and(|p|paired_sidecar(p,programs))).count();
 let docs=support.iter().filter(|p|p["kind"]=="nearby_document_name_not_affiliation"&&p["path"].as_str().is_some_and(release_marker)).count();
 if dll+side+docs!=support.len()||dll>1||side>1||docs>1{return None}
 match (dll,side,docs){
  (0,0,0) if exact_root_layout(root,programs)=>Some("exact_distinct_root_product_entry_layout"),
  (1,0,0) if claims==n=>Some("independent_dll_structure"),
  (1,1,0) if claims!=n=>Some("independent_dll_and_exact_sidecar_layout"),
  (1,0,1) if claims!=n&&n>=2=>Some("independent_dll_and_release_layout"),
  (0,1,1)=>Some("independent_exact_sidecar_and_release_layout"),
  (0,1,0) if claims==n=>Some("independent_exact_sidecar_with_local_claim"),
  (0,0,1) if n==1&&claims==1&&product_stem_agrees(&programs[0])=>Some("independent_release_marker_and_exact_product_entry_layout"),
  _=>None
 }
}
fn path_key(s:&str)->String{
 let s=s.replace('\\',"/");let k=s.trim_end_matches('/');
 #[cfg(windows)] {k.to_lowercase()}
 #[cfg(not(windows))] {k.to_owned()}
}
fn overlap(a:&str,b:&str)->bool{a==b||a.strip_prefix(b).is_some_and(|x|x.starts_with('/'))||b.strip_prefix(a).is_some_and(|x|x.starts_with('/'))}
/// No overlapping registered deployment, explicit pin or other enabled scan root.
/// Bounded metadata only; a malformed/oversized ledger suppresses the extra question.
fn catalog_clear(c:&Connection,root:&Path,rid:&str,ids:&BTreeSet<String>)->R<bool>{
 let key=path_key(&root.to_string_lossy());
 let mut q=c.prepare("SELECT path FROM scan_roots WHERE is_enabled=1 AND id<>? LIMIT 4097")?;
 let paths=q.query_map([rid],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if paths.len()>4096||paths.iter().any(|p|overlap(&key,&path_key(p))){return Ok(false)}
 let n:i64=c.query_row("SELECT count(*) FROM deployments",[],|r|r.get(0))?;
 if n>10000{return Ok(false)}
 let mut q=c.prepare("SELECT COALESCE(canonical_path,root_path),volume_id,root_dir_file_id FROM deployments")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.iter().any(|(p,v,f)|p.as_ref().is_some_and(|p|overlap(&key,&path_key(p)))||v.as_ref().zip(f.as_ref()).is_some_and(|(v,f)|ids.contains(&format!("{v}:{f}")))){return Ok(false)}
 let mut q=c.prepare("SELECT program_path,target_file_id FROM entrypoints LIMIT 10001")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>10000||rows.iter().any(|(p,f)|overlap(&key,&path_key(p))||f.as_ref().is_some_and(|f|ids.iter().any(|id|id.rsplit_once(':').is_some_and(|(_,fid)|fid==f)))){return Ok(false)}
 for sql in ["SELECT root_path FROM environments LIMIT 10001","SELECT canonical_path FROM shared_resources LIMIT 10001"]{
  let mut q=c.prepare(sql)?;let rows=q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
  if rows.len()>10000||rows.iter().any(|p|overlap(&key,&path_key(p))){return Ok(false)}
 }
 let (n,bytes):(i64,i64)=c.query_row("SELECT count(*),COALESCE(sum(length(CAST(payload_json AS BLOB))),0) FROM user_overrides",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if n>10000||bytes>16*1024*1024{return Ok(false)}
 let mut q=c.prepare("SELECT scope_value,payload_json FROM user_overrides")?;
 let mut rows=q.query([])?;
 while let Some(row)=rows.next()?{
  let scope:String=row.get(0)?;let raw:String=row.get(1)?;
  let Ok(v)=serde_json::from_str::<Value>(&raw)else{return Ok(false)};
  let Some(path)=v["path"].as_str()else{return Ok(false)};
  if ids.contains(&scope)||overlap(&key,&path_key(path)){return Ok(false)}
 }
 Ok(true)
}
fn ids(v:&Value)->BTreeSet<String>{
 v["programs"].as_array().into_iter().flatten().chain(v["support"].as_array().into_iter().flatten()).chain(v["directories"].as_array().into_iter().flatten()).filter_map(|x|Some(format!("{}:{}",x["identity"]["volume_id"].as_str()?,x["identity"]["file_id"].as_str()?))).collect()
}
fn safe_claim(c:&Value,o:&Value)->Option<Value>{
 if c["identity"]!=o["identity"]{return None}
 let (p,pub_,v)=(c["product"].as_str()?,c["publisher"].as_str()?,c["version"].as_str()?);
 if [p,pub_,v].iter().any(|s|s.is_empty()||s.len()>256||s.chars().any(char::is_control))||generic_claim(p){return None}
 Some(json!({"product":p,"publisher":pub_,"version":v}))
}
pub(super)fn project(root:&Path,snapshot:&Value,rec:&Value,vol:&str,c:&Connection,rid:&str)->Option<Value>{
 let begin=Instant::now();
 let timely=||begin.elapsed().as_secs()<2;
 if root.parent().is_none()||root.components().any(|c|c.as_os_str().to_str().is_some_and(generic_context)){return None}
 if snapshot["run"]["status"]!="completed"||snapshot["run"]["incomplete"]!=false||!snapshot["coverage"].as_array().is_some_and(|a|!a.is_empty()&&a.iter().all(|x|x["status"]=="completed")){return None}
 if ["candidates","relations","resources"].iter().any(|k|!rec[*k].as_array().is_some_and(Vec::is_empty)){return None}
 let exclusions=rec["exclusions"].as_array()?;
 // Only strictly local configuration directories can coexist with a question;
 // do not erase them, include them as software, infer ownership or ignore other exclusions.
 if exclusions.iter().any(|e|e["reason"]!="configuration_without_project_evidence"||!e["path"].as_str().is_some_and(|p|p!="."&&valid_relative(p))){return None}
 let obs=snapshot["observations"].as_array()?.iter();
 if obs.len()>MAX_OBS{return None}
 let mut map=BTreeMap::new();
 for o in obs{
  let p=o["path"].as_str().filter(|p|valid_relative(p))?;
  if map.insert(p,o).is_some(){return None}
  let n=p.rsplit('/').next()?.to_ascii_lowercase();
  if !physical(o,vol)||o["signals"].as_array().is_some_and(|a|a.iter().any(|s|matches!(s.as_str(),Some("environment"|"user_trained"|"git_repo"|"model_resource"|"third_party_distribution"))))||
    matches!(n.as_str(),"conda-meta"|"pyvenv.cfg"|"package.json"|"cargo.toml"|"pyproject.toml"|"cmakelists.txt"|".git"|"site-packages"|"activate.bat"|"activate.ps1")||n.ends_with("._pth")||n.ends_with(".asar.unpacked"){return None}
 }
 let root_id=map.get(".")?.get("identity")?;
 let dirs=map.iter().filter(|(_,o)|o["kind"]=="directory").collect::<Vec<_>>();
 if dirs.is_empty()||dirs.len()>MAX_DIRS{return None}
 let mut directories=vec![];
 for (&p,o) in dirs{
  if !timely(){return None}
  let stamp=o.get("directory_receipt_v124")?;
  if stamp["identity"]!=o["identity"]||pandian_scanner::observe_directory_receipt(&if p=="."{root.to_owned()}else{root.join(p)}).as_ref()!=Some(stamp){return None}
  directories.push(json!({"path":p,"identity":o["identity"],"stamp":stamp}));
 }
 let pe=&rec["scoped_pe_v117"];
 let claims:BTreeMap<_,_>=pe["items"].as_array()?.iter().filter_map(|x|Some((x["path"].as_str()?,x))).collect();
 let mut programs=vec![];let mut support=vec![];let mut known=BTreeSet::new();
 let mut nested=0usize;
 for (&p,o) in &map{
  if !p.to_ascii_lowercase().ends_with(".exe"){continue}
  if !leaf(p){nested+=1;continue}
  if maintenance_like(&p.to_ascii_lowercase()){continue}
  if programs.len()>=MAX_PROGRAMS||!ordinary(o,vol)||!timely(){return None}
  let digest=pandian_scanner::scoped_pe::direct_exe_header(root,p,root_id,&o["identity"],o["size_bytes"].as_u64()?)?;
  let stamp=file_stamp(root,p,o)?;
  if !known.insert(o["identity"]["file_id"].as_str()?.to_owned()){return None}
  let claim=claims.get(p).and_then(|c|safe_claim(c,o));
  // Generic names and generic product declarations alone cannot establish a question.
  if claim.is_none()&&generic_claim(p.rsplit_once('.')?.0){return None}
  if claims.get(p).is_some()&&claim.is_none(){return None}
  programs.push(json!({"path":p,"identity":o["identity"],"size_bytes":o["size_bytes"],"stamp":stamp,"structure_sha256":digest,"claim":claim}));
 }
 if programs.is_empty(){return None}
 let claim_count=programs.iter().filter(|p|p["claim"].is_object()).count();
 if !exact_root_layout(root,&programs){
  // Bounded independently observed DLL structure, never an import/ownership edge.
  for (&p,o) in map.iter().filter(|(p,o)|leaf(p)&&p.to_ascii_lowercase().ends_with(".dll")&&ordinary(o,vol)).take(8){
   if !timely(){return None}
   if let Some(digest)=pandian_scanner::scoped_pe::direct_dll_header(root,p,root_id,&o["identity"],o["size_bytes"].as_u64()?){
    if !known.insert(o["identity"]["file_id"].as_str()?.to_owned()){return None}
    support.push(json!({"path":p,"identity":o["identity"],"size_bytes":o["size_bytes"],"stamp":file_stamp(root,p,o)?,"kind":"nearby_dll_structure_not_affiliation","structure_sha256":digest}));break
   }
  }
  let marker=|exact:bool|map.iter().find(|(p,o)|leaf(p)&&ordinary(o,vol)&&if exact{paired_sidecar(p,&programs)}else{release_marker(p)}).map(|(p,o)|(*p,*o,if exact{"matching_sidecar_name_not_affiliation"}else{"nearby_document_name_not_affiliation"}));
  let has_dll=!support.is_empty();
  let mut add=|entry:(&str,&Value,&str)|->Option<()>{
   let(p,o,kind)=entry;if !known.insert(o["identity"]["file_id"].as_str()?.to_owned()){return None}
   support.push(json!({"path":p,"identity":o["identity"],"size_bytes":o["size_bytes"],"stamp":file_stamp(root,p,o)?,"kind":kind}));Some(())
  };
  // A valid DLL is one possible independent axis, not a universal condition.
  // Without a declaration, exact paired companion + observed release marker
  // can together corroborate the layout; generic documentation alone cannot.
  if has_dll{
   if claim_count!=programs.len(){add(marker(true).or_else(||(programs.len()>=2).then(||marker(false)).flatten())?)?;}
  }else if let Some(pair)=marker(true){
   add(pair)?;
   if claim_count!=programs.len(){add(marker(false)?)?;}
  }else if programs.len()==1&&claim_count==1&&product_stem_agrees(&programs[0]){
   add(marker(false)?)?;
  }else{return None}
 }
 let layout_basis=basis(root,&programs,&support)?;
 let proof=json!({"state":"manual_boundary_question","policy":POLICY,"layout_basis":layout_basis,"root_identity":root_id,"programs":programs,"support":support,"directories":directories,"nested_exe_observed_count":nested,"local_configuration_exclusions":exclusions.len(),"selected_primary":null,"ownership_verified":false,"authenticated_publisher":false});
 if proof.to_string().len()>65536||!timely()||!catalog_clear(c,root,rid,&ids(&proof)).ok()?||!fresh(root,&proof){return None}
 let digest=format!("{:x}",Sha256::digest(json!([POLICY,proof]).to_string().as_bytes()));
 Some(json!({"path":".","identity":root_id,"kind":"unknown","delivery_form":"unknown","primary_purpose":"unknown","tier":"pending_review","confidence":0.20,"reason":"local_software_boundary_question_v124","entries":[],"protected":false,"requires_review":true,"decision_evidence_digest":digest,"evidence":[{"rule":RULE,"source":"builtin","kind":"unknown","delivery":"unknown","confidence":0.20}],"root_review_v124":proof}))
}
pub(super)fn fresh(root:&Path,v:&Value)->bool{
 if v["policy"]!=POLICY||v["state"]!="manual_boundary_question"||v["selected_primary"]!=Value::Null||v["ownership_verified"]!=false||v["authenticated_publisher"]!=false{return false}
 let Some(dirs)=v["directories"].as_array().filter(|x|!x.is_empty()&&x.len()<=MAX_DIRS)else{return false};
 let Some(programs)=v["programs"].as_array().filter(|x|!x.is_empty()&&x.len()<=MAX_PROGRAMS)else{return false};
 let Some(support)=v["support"].as_array().filter(|x|x.len()<=2)else{return false};
 let begin=Instant::now();let timely=||begin.elapsed().as_secs()<2;
 let mut unique=BTreeSet::new();let mut paths=BTreeSet::new();
 let mut dir_paths=BTreeSet::new();let mut dir_ids=BTreeSet::new();if dirs.iter().any(|x|!x["path"].as_str().is_some_and(|p|dir_paths.insert(p.to_ascii_lowercase()))||!x["identity"]["file_id"].as_str().is_some_and(|p|!p.is_empty()&&dir_ids.insert(p))){return false}
 let dirs_ok=||dirs.iter().all(|x|timely()&&x["path"].as_str().filter(|p|valid_relative(p)).is_some_and(|p|x["identity"]["volume_id"]==v["root_identity"]["volume_id"]&&x["stamp"]["identity"]==x["identity"]&&pandian_scanner::observe_directory_receipt(&if p=="."{root.to_owned()}else{root.join(p)}).as_ref()==Some(&x["stamp"])));
 if !dirs.iter().any(|x|x["path"]=="."&&x["identity"]==v["root_identity"])||!dirs_ok(){return false}
 for x in programs.iter().chain(support){
  let Some(p)=x["path"].as_str().filter(|p|leaf(p))else{return false};
  let Some(fid)=x["identity"]["file_id"].as_str()else{return false};
  if !timely()||!paths.insert(p.to_ascii_lowercase())||!unique.insert(fid)||dir_ids.contains(fid)||x["identity"]["volume_id"]!=v["root_identity"]["volume_id"]||file_stamp(root,p,x).as_ref()!=Some(&x["stamp"]){return false}
 }
 let mut observed=vec![json!({"path":".","kind":"directory","identity":v["root_identity"]})];let mut claim_paths=BTreeSet::new();
 for x in programs{
  let Some(p)=x["path"].as_str().filter(|p|direct_path(p)&&!maintenance_like(&p.to_ascii_lowercase()))else{return false};if x["claim"].is_null()&&generic_claim(p.rsplit_once('.').unwrap().0){return false}let Some(size)=x["size_bytes"].as_u64()else{return false};
  if pandian_scanner::scoped_pe::direct_exe_header(root,p,&v["root_identity"],&x["identity"],size).as_deref()!=x["structure_sha256"].as_str()||x["structure_sha256"].as_str().is_none(){return false}
  if x["claim"].is_object(){claim_paths.insert(p);observed.push(json!({"path":p,"kind":"file","identity":x["identity"],"size_bytes":size}));}
 }
 let snap=json!({"run":{"status":"completed"},"observations":observed});
 if !claim_paths.is_empty(){
  let cur=pandian_scanner::scoped_pe::collect(root,&snap,v["root_identity"]["volume_id"].as_str().unwrap_or(""),&claim_paths);
  if cur["state"]!="attempted"||!cur["items"].as_array().is_some_and(|a|a.len()==claim_paths.len()&&programs.iter().filter(|x|x["claim"].is_object()).all(|x|a.iter().any(|y|y["path"]==x["path"]&&safe_claim(y,x).as_ref()==Some(&x["claim"])))){return false}
 }
 for x in support{
  match x["kind"].as_str(){
   Some("nearby_dll_structure_not_affiliation")=>{if pandian_scanner::scoped_pe::direct_dll_header(root,x["path"].as_str().unwrap_or(""),&v["root_identity"],&x["identity"],x["size_bytes"].as_u64().unwrap_or(0)).as_deref()!=x["structure_sha256"].as_str()||x["structure_sha256"].as_str().is_none(){return false}},
   Some("matching_sidecar_name_not_affiliation"|"nearby_document_name_not_affiliation")=>{},_=>return false
  }
 }
 if basis(root,programs,support)!=v["layout_basis"].as_str()||basis(root,programs,support).is_none(){return false}
 timely()&&dirs_ok()&&programs.iter().chain(support).all(|x|file_stamp(root,x["path"].as_str().unwrap_or(""),x).as_ref()==Some(&x["stamp"]))
}
/// Existing manual pin transaction, but only the selected real file. The
/// root question cannot supply an automatically selected entry or owner.
pub(super)fn target_guard(c:&Connection,sid:&str,cid:&str)->R<Option<(PathBuf,PathBuf,Value)>>{
 if !cid.starts_with("manual-"){return Ok(None)}
 let row:Option<(String,Option<String>,Option<String>,String,String,Option<String>,Option<String>,String,String,i64)>=c.query_row(
 "SELECT d.proposed_asset_json,CASE WHEN length(CAST(json_extract(s.summary_json,'$.root_review_v124') AS BLOB))<=65536 THEN json_extract(s.summary_json,'$.root_review_v124') END,CASE WHEN length(CAST(json_extract(s.summary_json,'$.manual_observations_v52') AS BLOB))<=1100000 THEN json_extract(s.summary_json,'$.manual_observations_v52') END,r.path,r.id,r.last_baseline_scan_id,(SELECT s2.id FROM scan_sessions s2 WHERE EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s2.id AND v.root_id=r.id) ORDER BY s2.rowid DESC LIMIT 1),d.review_state,s.status,r.is_enabled FROM discovery_candidates d JOIN scan_sessions s ON s.id=d.scan_id JOIN scan_roots r ON r.id=json_extract(d.proposed_asset_json,'$.root_id') WHERE d.scan_id=? AND json_extract(d.proposed_asset_json,'$.root_review_v124.policy') IN (?,?)",params![sid,POLICY,LEGACY_POLICY],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?))).optional()?;
 let Some((raw,summary,manual,path,rid,baseline,latest,state,status,enabled))=row else{return Ok(None)};
 let stale=||err("ERR_STALE_REVISION","人工软件边界证据已变化，请重新扫描");
 if raw.len()>262144{return Err(stale())}
 let p:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
 let proof=&p["root_review_v124"];
 let Some(x)=proof["programs"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_PROGRAMS).ok_or_else(stale)?.iter().find(|x|x["path"].as_str().is_some_and(|p|cid==format!("manual-{:x}",Sha256::digest(format!("manual-target:{sid}|{p}").as_bytes()))))else{return Ok(None)};
 let file=x["path"].as_str().filter(|p|direct_path(p)).ok_or_else(stale)?;
 let root=PathBuf::from(path);
 let summary:Value=serde_json::from_str(summary.as_deref().ok_or_else(stale)?).map_err(|_|stale())?;
 let manual:Value=serde_json::from_str(manual.as_deref().ok_or_else(stale)?).map_err(|_|stale())?;
 let busy:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN('queued','running','paused','canceling'))",[],|r|r.get(0))?;
 if proof["policy"]!=POLICY||busy||enabled!=1||baseline.as_deref()!=Some(sid)||latest.as_deref()!=Some(sid)||status!="completed"||!matches!(state.as_str(),"unreviewed"|"deferred")||proof!=&summary||p["identity"]!=proof["root_identity"]||p["path"]!="."||
  p["decision_evidence_digest"]!=format!("{:x}",Sha256::digest(json!([POLICY,proof]).to_string().as_bytes()))||
  !manual["items"].as_array().is_some_and(|a|a.iter().any(|m|m["id"]==cid&&m["path"]==file&&m["identity"]==x["identity"]))||
  !catalog_clear(c,&root,&rid,&ids(proof))?||!fresh(&root,proof){return Err(stale())}
 Ok(Some((root.clone(),root.join(file),proof.clone())))
}

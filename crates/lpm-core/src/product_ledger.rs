//! R11: explicit grouping of corroborated local installed versions. Producer
//! metadata is an assertion of the local machine, not signed authentication.
//! All inputs to the persistent operation are server-side current scan receipts.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX:usize=64;
fn bad()->CoreError{err("ERR_VALIDATION","软件版本登记范围或参数无效")}
fn stale()->CoreError{err("ERR_STALE_REVISION","软件证据、范围或台账发生变化，请重新扫描及预览")}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn rel(p:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&p.len()<=2048}
fn parent(p:&str)->&str{p.rsplit_once('/').map_or(".",|(p,_)|p)}
fn descendant(p:&str,base:&str)->bool{p!=base&&rel(p)&&rel(base)&&(base=="."||p.strip_prefix(base).is_some_and(|v|v.starts_with('/')))}
fn nested_pair(a:&str,b:&str)->bool{descendant(a,b)||descendant(b,a)}
fn ident(v:&Value,volume:&str)->bool{v["volume_id"]==volume&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn token(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn keys(p:&Value,k:&[&str])->R<()>{if p.as_object().is_none_or(|v|v.len()!=k.len()||v.keys().any(|k2|!k.contains(&k2.as_str()))){Err(bad())}else{Ok(())}}
fn abs(root:&str,p:&str)->String{if p=="."{root.replace('\\',"/")}else{Path::new(root).join(p).to_string_lossy().replace('\\',"/")}}
fn pathkey(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn label(v:&Value)->Option<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=256&&s.trim()==*s&&!s.chars().any(char::is_control))}
fn version(v:&Value)->Option<[u16;4]>{let s=label(v)?;let parts=s.split('.').collect::<Vec<_>>();if parts.len()>4||parts.is_empty(){return None}let mut a=[0;4];for(i,p)in parts.iter().enumerate(){if p.is_empty()||!p.bytes().all(|b|b.is_ascii_digit()){return None}a[i]=p.parse().ok()?;}Some(a)}
fn family(v:&Value)->Option<(String,String)>{Some((label(&v["name"])?.to_owned(),label(&v["publisher"])?.to_owned()))}
fn supported_basis(v:&Value)->bool{matches!(v.as_str(),Some("app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut"|"registry_pe_unique_under_complete_scope"))}
pub(crate) fn projection(snapshot:&Value,recognition:&Value,volume:&str,depth:u8)->Value{
 let mut out=json!({"version":1,"state":"unavailable","items":[],"root_identity":null,"depth":depth,"menu_selected":false});
 let proof=&recognition["product_claims_v70"];
 if snapshot["run"]["status"]!="completed"||proof["state"]!="complete"||!proof["menu_selected"].is_boolean(){return out}
 let Some(obs)=snapshot["observations"].as_array()else{return out};let Some(cov)=snapshot["coverage"].as_array()else{return out};
 if !cov.iter().all(|r|r["status"]=="completed"){return out}
 let covered=pandian_native_catalog_bridge::relation_evidence::Coverage::new(cov);
 let Some(anchor)=obs.iter().find(|o|o["path"]==".").map(|o|o["identity"].clone()).filter(|v|ident(v,volume))else{return out};
 let Some(claims)=proof["items"].as_array().filter(|r|r.len()<=MAX)else{return out};
 let mut rows=Vec::new();let mut seen=BTreeSet::new();
 for r in claims{
   let (Some(path),Some(ep))=(r["path"].as_str().filter(|p|rel(p)&&covered.contains(p)),r["entry"].as_str().filter(|p|rel(p)&&covered.contains(p)))else{return out};
   if !descendant(ep,path)||!ep.to_ascii_lowercase().ends_with(".exe")||family(r).is_none()||version(&r["version"]).is_none()||r["basis"]!="local_registry_pe_concordance"||r["publisher_authenticated"]!=false||!supported_basis(&r["entry_basis"])||!ident(&r["identity"],volume)||!ident(&r["entry_identity"],volume){return out}
   if !seen.insert(r["identity"]["file_id"].as_str().unwrap())||!seen.insert(r["entry_identity"]["file_id"].as_str().unwrap()){return out}
   if !obs.iter().any(|o|o["path"]==path&&o["kind"]=="directory"&&o["identity"]==r["identity"])||!obs.iter().any(|o|o["path"]==ep&&o["kind"]=="file"&&o["identity"]==r["entry_identity"]){return out}
   // A nested claim is a new, explicit proof shape. Old direct receipts may
   // never be reinterpreted as an ancestor claim merely by string containment.
   match r.get("registration_basis").and_then(Value::as_str){
     None=>{if r.get("registration_basis").is_some()||r.get("directory_chain").is_some()||parent(ep)!=path{return out}},
     Some("nested_registry_same_scan")=>{
       if parent(ep)==path||!matches!(r["entry_basis"].as_str(),Some("app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut")){return out}
       let Some(chain)=r["directory_chain"].as_array().filter(|v|(2..=32).contains(&v.len()))else{return out};
       let mut expected=parent(ep);let mut ids=BTreeSet::new();
       for node in chain.iter().rev(){
         if node["path"].as_str()!=Some(expected)||!covered.contains(expected)||!ident(&node["identity"],volume)||!ids.insert(node["identity"]["file_id"].as_str().unwrap())||node["identity"]==r["entry_identity"]||!obs.iter().any(|o|o["path"]==expected&&o["kind"]=="directory"&&o["identity"]==node["identity"]){return out}
         if expected!=path{expected=parent(expected);}
       }
       if expected!=path||chain[0]["path"]!=path||chain[0]["identity"]!=r["identity"]||chain.iter().filter(|n|n["path"]==path).count()!=1{return out}
     },_=>return out,
   }
   let mut targets=BTreeMap::from([(ep,(r["entry_identity"].clone(),"primary"))]);
   if let Some(m)=r.get("maintenance"){
     let Some(ms)=m.as_array().filter(|v|!v.is_empty()&&v.len()<=32)else{return out};
     for v in ms{
       let Some(p)=v["path"].as_str().filter(|p|rel(p)&&covered.contains(p)&&descendant(p,path)&&p.to_ascii_lowercase().ends_with(".exe"))else{return out};
       if v["role"]!="maintenance"||v["basis"]!="registry_pe_same_install_maintenance"||v["requires_review"]!=true||!ident(&v["identity"],volume)||!seen.insert(v["identity"]["file_id"].as_str().unwrap())||!obs.iter().any(|o|o["path"]==p&&o["kind"]=="file"&&o["identity"]==v["identity"])||targets.insert(p,(v["identity"].clone(),"maintenance")).is_some(){return out}
     }
   }
   if let Some(links)=r.get("scoped_shortcuts"){
     let Some(ls)=links.as_array().filter(|v|!v.is_empty()&&v.len()<=32)else{return out};
     for l in ls{
       let Some(src)=l["path"].as_str().filter(|p|rel(p)&&covered.contains(p)&&p.to_ascii_lowercase().ends_with(".lnk"))else{return out};
       let Some((target,role))=l["target"].as_str().and_then(|p|targets.get(p))else{return out};
       if l["target_identity"]!=*target||l["role"]!=*role||!ident(&l["identity"],volume)||!seen.insert(l["identity"]["file_id"].as_str().unwrap())||!l["sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))||!l["size"].as_u64().is_some_and(|v|v<=1024*1024)||!obs.iter().any(|o|o["path"]==src&&o["kind"]=="file"&&o["identity"]==l["identity"]&&o["size_bytes"]==l["size"]){return out}
     }
   }
   rows.push(r.clone());
 }
 rows.sort_by_key(|r|r["path"].as_str().unwrap_or("").to_owned());
 // Independent nested registered roots may coexist. No outer receipt can
 // claim any primary/maintenance directory belonging to the inner root.
 for a in &rows{for b in &rows{let outer=a["path"].as_str().unwrap();let inner=b["path"].as_str().unwrap();if descendant(inner,outer){
   let within_inner=|p:&str|p==inner||descendant(p,inner);
   if within_inner(a["entry"].as_str().unwrap())||a["maintenance"].as_array().into_iter().flatten().any(|x|x["path"].as_str().is_some_and(within_inner))||a["directory_chain"].as_array().into_iter().flatten().any(|x|x["path"].as_str().is_some_and(within_inner)){return out}
 }}}
 out["state"]=json!("complete");out["root_identity"]=anchor;out["menu_selected"]=proof["menu_selected"].clone();out["items"]=json!(rows);out
}
struct Ctx{rid:String,sid:String,root:String,volume:String,rev:i64,proof:Value,available:bool}
fn context(c:&Connection,p:&Value)->R<Ctx>{
 let rid=token(&p["root_id"])?;let sid=token(&p["session_id"])?;
 let (root,volume,enabled,baseline,depth,ex):(String,Option<String>,bool,Option<String>,u8,String)=c.query_row("SELECT path,volume_id,is_enabled,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(bad)?;
 let (status,raw):(String,Option<String>)=c.query_row("SELECT s.status,CASE WHEN length(CAST(json_extract(s.summary_json,'$.product_evidence_v70') AS BLOB))<=262144 THEN json_extract(s.summary_json,'$.product_evidence_v70') END FROM scan_sessions s WHERE s.id=?1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?2)",params![sid,rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(bad)?;
 let proof=match raw{Some(v)=>serde_json::from_str(&v).map_err(|_|bad())?,None=>Value::Null};let volume=volume.unwrap_or_default();
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 let rev=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let active:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')",[],|r|r.get(0))?;
 let rules:i64=c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get(0))?;
 let available=enabled&&active==0&&rules==0&&Path::new(&root).is_absolute()&&baseline.as_deref()==Some(sid)&&latest.as_deref()==Some(sid)&&status=="completed"&&proof["version"]==1&&proof["state"]=="complete"&&proof["depth"]==depth&&ident(&proof["root_identity"],&volume)&&serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty());
 Ok(Ctx{rid:rid.into(),sid:sid.into(),root,volume,rev,proof,available})
}
fn rows(ctx:&Ctx)->R<&[Value]>{if ctx.proof.is_null(){return Ok(&[])}ctx.proof["items"].as_array().filter(|r|r.len()<=MAX).map(|r|r.as_slice()).ok_or_else(bad)}
fn detail(ctx:&Ctx,r:&Value)->Value{json!({"source":"explicit_product_versions_v70","root_id":ctx.rid,"session_id":ctx.sid,"root_identity":ctx.proof["root_identity"],"claim":r})}
/// Existing ledger status across different approved scan roots is a physical
/// equality check only, never a new ownership/grouping action. Relative claim
/// references are converted to absolute paths for a byte-wise semantic compare.
fn absolute_claim(root:&str,claim:&Value)->Option<Value>{
    fn rewrite(v:&mut Value,k:&str,root:&str)->Option<()>{let p=v[k].as_str().filter(|p|rel(p))?;v[k]=json!(pathkey(&abs(root,p)));Some(())}
    let mut v=claim.clone();rewrite(&mut v,"path",root)?;rewrite(&mut v,"entry",root)?;
    for key in ["maintenance","directory_chain"]{if let Some(a)=v.get_mut(key){for row in a.as_array_mut()?{rewrite(row,"path",root)?;}}}
    if let Some(a)=v.get_mut("scoped_shortcuts"){for l in a.as_array_mut()?{rewrite(l,"path",root)?;rewrite(l,"target",root)?;}}
    Some(v)
}
fn bound(c:&Connection,ctx:&Ctx,r:&Value)->R<Option<(String,String)>>{
 let p=abs(&ctx.root,r["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?);let fid=r["identity"]["file_id"].as_str().ok_or_else(bad)?;
 let q=c.prepare("SELECT id,asset_id,canonical_path,volume_id,root_dir_file_id,version,publisher,source_origin_json FROM deployments WHERE canonical_path=?1 OR (volume_id=?2 AND root_dir_file_id=?3) LIMIT 2")?.query_map(params![p,ctx.volume,fid],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,Option<String>>(2)?,row.get::<_,Option<String>>(3)?,row.get::<_,Option<String>>(4)?,row.get::<_,Option<String>>(5)?,row.get::<_,Option<String>>(6)?,row.get::<_,String>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if q.is_empty(){
  let mut s=c.prepare("SELECT canonical_path FROM deployments WHERE canonical_path IS NOT NULL LIMIT 4097")?;let a=s.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
  if a.len()>4096||a.iter().any(|v|pathkey(v)==pathkey(&p)){return Err(stale())}return Ok(None)
 }
 let [(id,aid,Some(path),Some(vol),Some(file),Some(ver),Some(pubn),raw)]=q.as_slice()else{return Err(stale())};
 let old:Value=serde_json::from_str(raw).map_err(|_|stale())?;
 if pathkey(path)!=pathkey(&p)||vol!=&ctx.volume||file!=fid||old["source"]!="explicit_product_versions_v70"||json!(ver)!=r["version"]||json!(pubn)!=r["publisher"]{return Err(stale())}
 if old["root_id"]==ctx.rid{if old["root_identity"]!=ctx.proof["root_identity"]||old["claim"]!=*r{return Err(stale())}}
 else{
   let old_rid=token(&old["root_id"]).map_err(|_|stale())?;
   let previous:Option<String>=c.query_row("SELECT path FROM scan_roots WHERE id=? AND volume_id=?",params![old_rid,ctx.volume],|x|x.get(0)).optional()?;
   let previous=previous.filter(|p|Path::new(p).is_absolute()).ok_or_else(stale)?;
   if !ident(&old["root_identity"],&ctx.volume)||absolute_claim(&previous,&old["claim"]).zip(absolute_claim(&ctx.root,r)).is_none_or(|(a,b)|a!=b){return Err(stale())}
 }
 let mut q=c.prepare("SELECT program_path,role,target_file_id,requires_review,is_preferred FROM entrypoints WHERE deployment_id=?")?;
 let actual=q.query_map([id],|e|Ok((pathkey(&e.get::<_,String>(0)?),e.get::<_,String>(1)?,e.get::<_,Option<String>>(2)?,e.get::<_,bool>(3)?,e.get::<_,bool>(4)?)))?.collect::<rusqlite::Result<BTreeSet<_>>>()?;
 let primary=r["entry"].as_str().ok_or_else(bad)?;
 let mut expected=BTreeSet::from([(pathkey(&abs(&ctx.root,primary)),"primary".into(),r["entry_identity"]["file_id"].as_str().map(str::to_owned),true,false)]);
 for m in r["maintenance"].as_array().into_iter().flatten(){let path=m["path"].as_str().ok_or_else(bad)?;expected.insert((pathkey(&abs(&ctx.root,path)),"maintenance".into(),m["identity"]["file_id"].as_str().map(str::to_owned),true,false));}
 if actual!=expected{return Err(stale())}
 Ok(Some((aid.clone(),id.clone())))
}
fn candidate_id(c:&Connection,ctx:&Ctx,r:&Value)->R<String>{
 let path=r["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;
   let mut s=c.prepare("SELECT id,proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND review_state='unreviewed' AND tier='auto_recommended' AND change_type IN ('new','updated') AND target_asset_id IS NULL AND json_extract(proposed_asset_json,'$.path')=? AND json_extract(proposed_asset_json,'$.root_id')=? LIMIT 2")?;
   let q=s.query_map(params![ctx.sid,path,ctx.rid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
   let [(cid,raw)]=q.as_slice()else{return Err(stale())};let v:Value=serde_json::from_str(raw).map_err(|_|stale())?;
   if v["kind"]!="app"||v["delivery_form"]!="installed"||v["identity"]!=r["identity"]||!v["owner"].is_null()||!v["manual_decision"].is_null()||!v["entries"].as_array().into_iter().flatten().any(|e|e["path"]==r["entry"]&&e["role"]=="primary"&&e["identity"]==r["entry_identity"]&&e["source_basis"]==r["entry_basis"]){return Err(stale())}
 for m in r["maintenance"].as_array().into_iter().flatten(){
   if !v["entries"].as_array().into_iter().flatten().any(|e|e["path"]==m["path"]&&e["role"]=="maintenance"&&e["identity"]==m["identity"]&&e["source_basis"]=="registry_pe_same_install_maintenance"){return Err(stale())}
 }
 Ok(cid.clone())
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;let ctx=context(&t,p)?;
 let labels=p["include_local_labels"]==true;let mut items=Vec::new();let mut states=BTreeSet::new();
 for r in rows(&ctx)?{let (s,a,d)=match bound(&t,&ctx,r){Ok(None) if candidate_id(&t,&ctx,r).is_ok()=>("unregistered",None,None),Ok(None)=>("conflict",None,None),Ok(Some((a,d)))=>("registered",Some(a),Some(d)),Err(_)=>("conflict",None,None)};states.insert(s);
  items.push(json!({"status":if ctx.available{s}else{"historical_unknown"},"path":if labels{r["path"].clone()}else{Value::Null},"name":if labels{r["name"].clone()}else{Value::Null},"publisher":if labels{r["publisher"].clone()}else{Value::Null},"version":if labels{r["version"].clone()}else{Value::Null},"entry":if labels{r["entry"].clone()}else{Value::Null},"maintenance_count":r["maintenance"].as_array().map_or(0,Vec::len),"scoped_shortcut_count":r["scoped_shortcuts"].as_array().map_or(0,Vec::len),"maintenance":if labels{json!(r["maintenance"].as_array().into_iter().flatten().map(|m|json!({"path":m["path"],"role":"maintenance","requires_review":true})).collect::<Vec<_>>())}else{Value::Null},"scoped_shortcuts":if labels{json!(r["scoped_shortcuts"].as_array().into_iter().flatten().map(|l|json!({"path":l["path"],"target":l["target"],"role":l["role"]})).collect::<Vec<_>>())}else{Value::Null},"asset_id":a,"deployment_id":d,"publisher_authenticated":false}));}
 let mut s=t.prepare("SELECT id,label,publisher,version FROM deployments WHERE json_extract(source_origin_json,'$.source')='explicit_product_versions_v70' AND json_extract(source_origin_json,'$.root_id')=? LIMIT 257")?;
 let history=s.query_map([&ctx.rid],|r|Ok(json!({"deployment_id":r.get::<_,String>(0)?,"label":if labels{r.get::<_,String>(1)?}else{String::new()},"publisher":if labels{r.get::<_,Option<String>>(2)?}else{None},"version":if labels{r.get::<_,Option<String>>(3)?}else{None},"status":"historical_unknown"})))?.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|r|!ctx.available||!items.iter().any(|v|v["deployment_id"]==r["deployment_id"])).collect::<Vec<_>>();
 Ok(json!({"revision":ctx.rev,"items":items,"can_register":ctx.available&&states.contains("unregistered")&&!states.contains("conflict"),"historical":history,"publisher_authenticated":false}))
}
fn fresh(data:&Path,ctx:&Ctx)->R<crate::discovery::ObservedRoot>{
 if !ctx.available{return Err(stale())}
 let o=crate::discovery::observe_root(data,&json!({"root_id":ctx.rid,"confirm":true}),None,crate::scan_jobs::FsBudget{requested_entries:4096,effective_entries:4096,max_ms:5000,batch_clamped:false})?;
 if o.status!="completed"||o.revision!=ctx.rev{return Err(stale())}
 let opts=pandian_m1_session_evidence::Includes{windows_installation_evidence:true,windows_start_menu:ctx.proof["menu_selected"]==true};
 let r=pandian_m1_session_evidence::collect_one(o.evidence_input(),opts).map_err(|_|stale())?;
 if projection(&o.snapshot,&r.recognition,&o.volume,o.depth)!=ctx.proof{return Err(stale())}
 Ok(o)
}
fn group_families(families:BTreeMap<(String,String),Vec<Value>>,merge:bool)->Vec<Vec<Value>>{
 let mut groups=Vec::new();for f in families.into_values(){
   let distinct=f.iter().filter_map(|r|version(&r["version"])).collect::<BTreeSet<_>>().len()==f.len();
   let independent=!f.iter().enumerate().any(|(i,a)|f.iter().skip(i+1).any(|b|a["path"].as_str().zip(b["path"].as_str()).is_some_and(|(x,y)|nested_pair(x,y))));
   if merge&&distinct&&independent{groups.push(f)}else{groups.extend(f.into_iter().map(|r|vec![r]))}
 }groups
}
struct Plan{groups:Vec<Vec<Value>>,preferred:BTreeSet<String>,cids:BTreeMap<String,String>,digest:String,rev:i64}
fn plan(c:&Connection,ctx:&Ctx,p:&Value)->R<Plan>{
 if !ctx.available||p["expected_revision"].as_i64()!=Some(ctx.rev){return Err(stale())}
 let merge=p["group_versions"].as_bool().ok_or_else(bad)?;
 let prefs=p["preferred_paths"].as_array().filter(|v|v.len()<=MAX).ok_or_else(bad)?;
 let preferred=prefs.iter().map(|v|v.as_str().filter(|p|rel(p)).map(str::to_owned).ok_or_else(bad)).collect::<R<BTreeSet<_>>>()?;
 if preferred.len()!=prefs.len(){return Err(bad())}
 let mut families:BTreeMap<(String,String),Vec<Value>>=BTreeMap::new();let mut cids=BTreeMap::new();
 let items=rows(ctx)?;if items.is_empty(){return Err(bad())}
 for r in items{
   let path=r["path"].as_str().ok_or_else(bad)?;if bound(c,ctx,r)?.is_some(){continue}
   let cid=candidate_id(c,ctx,r)?;
   cids.insert(path.to_owned(),cid.clone());families.entry(family(r).ok_or_else(bad)?).or_default().push(r.clone());
 }
 if cids.is_empty()||preferred.iter().any(|p|!cids.contains_key(p)){return Err(bad())}
 let groups=group_families(families,merge);
 if groups.iter().any(|g|g.iter().filter(|r|preferred.contains(r["path"].as_str().unwrap_or(""))).count()>1){return Err(bad())}
 let digest=hash(&json!(["product_versions_v70",ctx.rid,ctx.sid,ctx.rev,ctx.proof,merge,cids,preferred]));
 Ok(Plan{groups,preferred,cids,digest,rev:ctx.rev})
}
pub fn preview(data:&Path,p:&Value)->R<Value>{preview_with(data,p,fresh)}
fn preview_with<T>(data:&Path,p:&Value,check:impl Fn(&Path,&Ctx)->R<T>)->R<Value>{
 keys(p,&["root_id","session_id","group_versions","preferred_paths","expected_revision"])?;let c=connection(data,false)?;let ctx=context(&c,p)?;let plan=plan(&c,&ctx,p)?;drop(c);let _lease=check(data,&ctx)?;
 Ok(json!({"digest":plan.digest,"expected_revision":plan.rev,"new_assets":plan.groups.len(),"deployment_count":plan.cids.len(),"groups":plan.groups,"preferred_paths":plan.preferred,"publisher_authenticated":false,"disk_mutation":false}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{apply_with(data,p,fresh)}
fn apply_with<T>(data:&Path,p:&Value,check:impl Fn(&Path,&Ctx)->R<T>)->R<Value>{
 keys(p,&["root_id","session_id","group_versions","preferred_paths","expected_revision","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","须明确确认软件版本及首选位置"))}
 let c=connection(data,false)?;let ctx=context(&c,p)?;let pre=plan(&c,&ctx,p)?;if p["digest"]!=pre.digest{return Err(stale())}drop(c);
 let restore=catalog_snapshot(data,true)?;let _lease=check(data,&ctx)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let ctx=context(&t,p)?;let current=plan(&t,&ctx,p)?;if p["digest"]!=current.digest{return Err(stale())}
 let restore_ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,ctx.rev],|r|r.get(0))?;if !restore_ok{return Err(stale())}
 if pandian_scanner::observe_item_identity(Path::new(&ctx.root)).as_ref()!=Some(&ctx.proof["root_identity"]){return Err(stale())}
 for r in rows(&ctx)?{for (k,id) in [("path","identity"),("entry","entry_identity")]{if pandian_scanner::observe_item_identity(Path::new(&abs(&ctx.root,r[k].as_str().ok_or_else(bad)?))).as_ref()!=Some(&r[id]){return Err(stale())}}}
 for r in rows(&ctx)?{
   for n in r["directory_chain"].as_array().into_iter().flatten(){let p=n["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;if pandian_scanner::observe_item_identity(Path::new(&abs(&ctx.root,p))).as_ref()!=Some(&n["identity"]){return Err(stale())}}
   for m in r["maintenance"].as_array().into_iter().flatten(){
     let p=m["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;
     if pandian_scanner::observe_item_identity(Path::new(&abs(&ctx.root,p))).as_ref()!=Some(&m["identity"]){return Err(stale())}
   }
   for l in r["scoped_shortcuts"].as_array().into_iter().flatten(){
     let p=l["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;
     let o=pandian_scanner::observe_file_receipt(Path::new(&abs(&ctx.root,p)),1024*1024).ok_or_else(stale)?;
     if o["identity"]!=l["identity"]||o["size"]!=l["size"]||o["sha256"]!=l["sha256"]{return Err(stale())}
   }
 }
 let batch=uid()?;let next=ctx.rev.checked_add(1).ok_or_else(bad)?;let mut assets=Vec::new();let mut changed=Vec::new();
 for group in &current.groups{
   let aid=uid()?;let (name,pubn)=family(group.first().ok_or_else(bad)?).ok_or_else(bad)?;
   t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,'app',datetime('now'),datetime('now'))",params![aid,format!("app-{aid}"),format!("{name} · {pubn}")])?;
   for r in group{
     let path=r["path"].as_str().ok_or_else(bad)?;let full=abs(&ctx.root,path);let did=uid()?;let pref=current.preferred.contains(path);let ver=r["version"].as_str().ok_or_else(bad)?;
     let local_label=format!("{} · {}",ver,Path::new(&full).file_name().and_then(|v|v.to_str()).unwrap_or("版本位置"));
     t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,version,publisher,source_origin_json,is_preferred,last_seen_scan_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'installed',?,?,?,?,?,datetime('now'),datetime('now'))",params![did,aid,local_label,full,full,ctx.volume,r["identity"]["file_id"].as_str(),ver,pubn,detail(&ctx,r).to_string(),pref,ctx.sid])?;
     let ep=abs(&ctx.root,r["entry"].as_str().ok_or_else(bad)?);
     t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,is_preferred,target_file_id,created_at,updated_at) VALUES(?,?,?,'primary','executable',?,1,0,?,datetime('now'),datetime('now'))",params![uid()?,did,Path::new(&ep).file_name().and_then(|v|v.to_str()).unwrap_or("入口"),ep,r["entry_identity"]["file_id"].as_str()])?;
     for m in r["maintenance"].as_array().into_iter().flatten(){
       let path=m["path"].as_str().ok_or_else(bad)?;let ep=abs(&ctx.root,path);
       t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,is_preferred,target_file_id,created_at,updated_at) VALUES(?,?,?,'maintenance','executable',?,1,0,?,datetime('now'),datetime('now'))",params![uid()?,did,Path::new(&ep).file_name().and_then(|v|v.to_str()).unwrap_or("维护入口"),ep,m["identity"]["file_id"].as_str()])?;
     }
     let cid=current.cids.get(path).ok_or_else(stale)?;
     if t.execute("UPDATE discovery_candidates SET review_state='accepted',target_asset_id=? WHERE id=? AND review_state='unreviewed' AND target_asset_id IS NULL",params![aid,cid])?!=1{return Err(stale())}
     changed.push(json!({"candidate_id":cid,"asset_id":aid}));
   }
   assets.push(aid);
 }
 let payload=json!({"operation":"product_versions_v70","assets":assets,"changes":changed});
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,ctx.rev,next,payload.to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'product.versions_confirm',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"new_assets":assets.len(),"deployment_count":current.cids.len(),"disk_mutation":false,"restore_point_id":restore}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认仅撤销软件台账记录"))}
 let id=token(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let r:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if v["operation"]!="product_versions_v70"||undone||after!=r{return Err(stale())}
 for a in v["changes"].as_array().ok_or_else(stale)?{if t.execute("UPDATE discovery_candidates SET review_state='unreviewed',target_asset_id=NULL WHERE id=? AND target_asset_id=? AND review_state='accepted'",params![token(&a["candidate_id"])?,token(&a["asset_id"])?])?!=1{return Err(stale())}}
 for a in v["assets"].as_array().ok_or_else(stale)?{if t.execute("DELETE FROM assets WHERE id=? AND revision=1",[token(a)?])?!=1{return Err(stale())}}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":id,"product_versions":true,"disk_mutation":false}).to_string()])?;t.commit()?;Ok(json!({"global_revision":next,"undone_batch":id,"disk_mutation":false}))
}

#[cfg(test)]
mod r11_contract_tests{
 use super::*;
 static FIXTURE_LOCK:std::sync::Mutex<()>=std::sync::Mutex::new(());
 use std::path::PathBuf;
 fn read(path:&Path)->Value{serde_json::from_slice(&fs::read(path).unwrap()).unwrap()}
 fn fixture_source(base:&Path)->Value{read(&base.join("recognition-test-only.json"))}
 fn test_fresh(data:&Path,ctx:&Ctx,base:&Path)->R<crate::discovery::ObservedRoot>{
  // Explicit test-only provider seam. Checks real filesystem and staged
  // identities, but does not claim the synthetic PE stub has VERSIONINFO.
  let o=crate::discovery::observe_root(data,&json!({"root_id":ctx.rid,"confirm":true}),None,crate::scan_jobs::FsBudget{requested_entries:4096,effective_entries:4096,max_ms:5000,batch_clamped:false})?;
  if o.status!="completed"||o.revision!=ctx.rev||projection(&o.snapshot,&fixture_source(base),&o.volume,o.depth)!=ctx.proof{return Err(stale())}Ok(o)
 }
 fn open_fixture(base:&Path,data:&Path)->(String,String){
  fs::create_dir(data).unwrap();initialize(data).unwrap();
  let rid=crate::discovery::add_root(data,&json!({"path":base.join("tree"),"depth":32})).unwrap()["root_id"].as_str().unwrap().to_owned();
  let sid=publish_fixture(base,data,&rid);(rid,sid)
 }
 fn publish_fixture(base:&Path,data:&Path,rid:&str)->String{
  let o=crate::discovery::observe_root(data,&json!({"root_id":rid,"confirm":true}),None,crate::scan_jobs::FsBudget::defaults()).unwrap();
  let rev=o.revision;let rec=fixture_source(base);let pol=rec["provider_policy_v1"].clone();
  let s=crate::discovery::publish_observed(data,o,None,rev,rec,json!({"test_contract_provider":true}),pol).unwrap();
  assert_eq!(s["status"],"completed", "{s}");
  s["session_id"].as_str().unwrap().into()
 }
 fn counts(data:&Path)->[i64;3]{let c=connection(data,false).unwrap();["assets","deployments","entrypoints"].map(|t|c.query_row(&format!("SELECT count(*) FROM {t}"),[],|r|r.get(0)).unwrap())}
 fn request(data:&Path,rid:&str,sid:&str,group:bool,preferred:&[String])->Value{
  let st=status(data,&json!({"root_id":rid,"session_id":sid,"include_local_labels":true})).unwrap();
  json!({"root_id":rid,"session_id":sid,"group_versions":group,"preferred_paths":preferred,"expected_revision":st["revision"]})
 }
 fn with_digest(mut req:Value,p:&Value,confirm:bool)->Value{req["digest"]=p["digest"].clone();req["confirm"]=json!(confirm);req}
 fn db_rows(data:&Path)->Vec<(String,String,String,String,String,bool,String)>{
  let c=connection(data,false).unwrap();let mut s=c.prepare("SELECT d.id,d.asset_id,d.canonical_path,d.publisher,d.version,d.is_preferred,e.program_path FROM deployments d JOIN entrypoints e ON e.deployment_id=d.id ORDER BY d.canonical_path").unwrap();
  s.query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap()
 }
 #[test]fn v89_nested_root_parent_formal_catalog(){
  let _serial=FIXTURE_LOCK.lock().unwrap();let Some(base)=std::env::var_os("PANDIAN_V89_FORMAL")else{return};let base=PathBuf::from(base);
  for layout in ["en","zh"]{
   let d=base.join(layout);let data=d.join("catalog-v89");fs::create_dir(&data).unwrap();initialize(&data).unwrap();
   let register_scope=|scope:&Path|{let physical=fs::read_to_string(scope.join("scope-root.txt")).unwrap();let rid=crate::discovery::add_root(&data,&json!({"path":physical,"depth":32})).unwrap()["root_id"].as_str().unwrap().to_owned();let sid=publish_fixture(scope,&data,&rid);(rid,sid)};
   let a=d.join("self");let (rid,sid)=register_scope(&a);let q=|rid:&str,sid:&str|json!({"root_id":rid,"session_id":sid,"include_local_labels":true});let fresh_a=|d:&Path,c:&Ctx|test_fresh(d,c,&a);
   let state=status(&data,&q(&rid,&sid)).unwrap();assert_eq!(state["can_register"],true,"{layout} {state}");assert_eq!(state["items"].as_array().unwrap().len(),2);assert!(state["items"].as_array().unwrap().iter().any(|r|r["path"]=="."));
   let pre=request(&data,&rid,&sid,true,&[".".into()]);let receipt=preview_with(&data,&pre,fresh_a).unwrap();assert_eq!(receipt["new_assets"],2);assert_eq!(receipt["deployment_count"],2);assert_eq!(counts(&data),[0,0,0]);
   assert_eq!(apply_with(&data,&with_digest(pre.clone(),&receipt,false),fresh_a).unwrap_err().code,"ERR_CONFIRM_REQUIRED");let mut forged=with_digest(pre.clone(),&receipt,true);forged["digest"]=json!("0".repeat(64));assert_eq!(apply_with(&data,&forged,fresh_a).unwrap_err().code,"ERR_STALE_REVISION");assert_eq!(counts(&data),[0,0,0]);
   // Formal proof is never an ancestor assertion alone. Reject missing and
   // altered chain, forged direct representation, and outer claim in inner root.
   let snap=read(&a.join("snapshot.json"));let source=fixture_source(&a);let vol=snap["observations"].as_array().unwrap().iter().find(|v|v["path"]==".").unwrap()["identity"]["volume_id"].as_str().unwrap();assert_eq!(projection(&snap,&source,vol,32)["state"],"complete");
   for mode in ["missing_chain","wrong_identity","forged_direct","wrong_ancestor"]{let mut rec=source.clone();let rows=rec["product_claims_v70"]["items"].as_array_mut().unwrap();match mode{"missing_chain"=>{rows[0].as_object_mut().unwrap().remove("directory_chain");},"wrong_identity"=>rows[0]["directory_chain"][1]["identity"]["file_id"]=json!("wrong"),"forged_direct"=>{rows[0].as_object_mut().unwrap().remove("registration_basis");rows[0].as_object_mut().unwrap().remove("directory_chain");},"wrong_ancestor"=>{rows[0]["entry"]=rows[1]["entry"].clone();rows[0]["entry_identity"]=rows[1]["entry_identity"].clone();},_=>unreachable!()};assert_eq!(projection(&snap,&rec,vol,32)["state"],"unavailable","{layout} {mode}");}
   // Real intermediate directory replacement retaining the actual EXE's
   // physical identity must fail fresh projection before any registration.
   let root=PathBuf::from(fs::read_to_string(a.join("scope-root.txt")).unwrap());let own=source["product_claims_v70"]["items"].as_array().unwrap().iter().find(|v|v["path"]==".").unwrap();let ep=root.join(own["entry"].as_str().unwrap());let before=pandian_scanner::observe_item_identity(&ep).unwrap();let intermediate=root.join(own["directory_chain"][1]["path"].as_str().unwrap());let moved=d.join("temporarily-old-parent");let child=ep.parent().unwrap().file_name().unwrap().to_owned();fs::rename(&intermediate,&moved).unwrap();fs::create_dir(&intermediate).unwrap();fs::rename(moved.join(&child),intermediate.join(&child)).unwrap();assert_eq!(pandian_scanner::observe_item_identity(&ep).unwrap(),before);assert_eq!(preview_with(&data,&pre,fresh_a).unwrap_err().code,"ERR_STALE_REVISION");assert_eq!(counts(&data),[0,0,0]);fs::rename(intermediate.join(&child),moved.join(&child)).unwrap();fs::remove_dir(&intermediate).unwrap();fs::rename(&moved,&intermediate).unwrap();
   // Scoped shortcut bytes: same physical file, same length, changed bytes.
   let link=root.join(own["scoped_shortcuts"][0]["path"].as_str().unwrap());let bytes=fs::read(&link).unwrap();let id=pandian_scanner::observe_item_identity(&link).unwrap();let mut changed=bytes.clone();changed[0]^=1;fs::write(&link,&changed).unwrap();assert_eq!(pandian_scanner::observe_item_identity(&link).unwrap(),id);assert_eq!(apply_with(&data,&with_digest(pre.clone(),&receipt,true),fresh_a).unwrap_err().code,"ERR_STALE_REVISION");assert_eq!(counts(&data),[0,0,0]);fs::write(&link,&bytes).unwrap();
   // Explicit confirmation, real formal rows, current search and undo.
   let pre=request(&data,&rid,&sid,true,&[".".into()]);let receipt=preview_with(&data,&pre,fresh_a).unwrap();let done=apply_with(&data,&with_digest(pre,&receipt,true),fresh_a).unwrap();assert_eq!(counts(&data),[2,2,2]);let search=invoke(&data,"assets.search",json!({"query":"Example Suite","page":1,"page_size":20})).unwrap();assert_eq!(search["total_assets"],2,"{search}");let c=connection(&data,false).unwrap();assert_eq!(c.query_row("SELECT count(*) FROM entrypoints WHERE role='primary' AND requires_review=1 AND target_file_id IS NOT NULL AND is_preferred=0",[],|r|r.get::<_,i64>(0)).unwrap(),2);assert_eq!(c.query_row("SELECT count(*) FROM deployments WHERE root_path=?",[root.to_string_lossy().as_ref()],|r|r.get::<_,i64>(0)).unwrap(),1);drop(c);
   undo(&data,&json!({"batch_id":done["batch_id"],"expected_revision":done["global_revision"],"confirm":true})).unwrap();assert_eq!(counts(&data),[0,0,0]);assert!(ep.exists());
   let pre=request(&data,&rid,&sid,true,&[".".into()]);let receipt=preview_with(&data,&pre,fresh_a).unwrap();let self_done=apply_with(&data,&with_digest(pre,&receipt,true),fresh_a).unwrap();let old=db_rows(&data);
   // Scan the same physical installations from a broader approved parent.
   // Two already-confirmed roots remain the same assets, a new independent
   // neighboring root can be explicitly registered without rewriting them.
   let b=d.join("parent");let (rid2,sid2)=register_scope(&b);let fresh_b=|d:&Path,c:&Ctx|test_fresh(d,c,&b);let state=status(&data,&q(&rid2,&sid2)).unwrap();assert_eq!(state["can_register"],true,"cross-scope {layout} {state}");assert_eq!(state["items"].as_array().unwrap().iter().filter(|r|r["status"]=="registered").count(),2);assert_eq!(state["items"].as_array().unwrap().iter().filter(|r|r["status"]=="unregistered").count(),1);
   let pre=request(&data,&rid2,&sid2,true,&[]);let receipt=preview_with(&data,&pre,fresh_b).unwrap();assert_eq!(receipt["new_assets"],1);let done=apply_with(&data,&with_digest(pre,&receipt,true),fresh_b).unwrap();assert_eq!(counts(&data),[3,3,3]);assert!(old.iter().all(|r|db_rows(&data).contains(r)));undo(&data,&json!({"batch_id":done["batch_id"],"expected_revision":done["global_revision"],"confirm":true})).unwrap();assert_eq!(counts(&data),[2,2,2]);assert_eq!(db_rows(&data),old);assert_eq!(undo(&data,&json!({"batch_id":self_done["batch_id"],"expected_revision":self_done["global_revision"],"confirm":true})).unwrap_err().code,"ERR_STALE_REVISION");
   let c=connection(&data,false).unwrap();let mut fk=c.prepare("PRAGMA foreign_key_check").unwrap();assert!(!fk.exists([]).unwrap());drop(fk);drop(c);fs::write(d.join("cli-state.json"),json!({"data_dir":data,"parent_root_id":rid2,"parent_session_id":sid2,"self_root_id":rid,"self_session_id":sid}).to_string()).unwrap();println!("V89 {layout}: real scanner DB candidate->review->2 locked assets, root dot + independent inner, chain and shortcut rejected, undo and wider-scope additive third/undo old rows exact");
  }
 }
 #[test]fn duplicated_normalized_versions_do_not_merge(){
    let row=|name:&str,publisher:&str,version:&str|json!({"name":name,"publisher":publisher,"version":version});
    let mut families=BTreeMap::new();
    for r in [row("Sketch","A","1.0"),row("Sketch","A","1.0.0.0"),row("Sketch","A","2.0"),row("Sketch","B","2.0"),row("Another","A","2.0")]{
      families.entry(family(&r).unwrap()).or_insert_with(Vec::new).push(r);
    }
    assert!(group_families(families,true).iter().all(|g|g.len()==1));
    assert!(version(&json!("2.0-beta")).is_none());
 }
 #[test]fn original_r11_formal_catalog_contract(){
  let _serial=FIXTURE_LOCK.lock().unwrap();
  let Some(base)=std::env::var_os("PANDIAN_R11_FIXTURE")else{return};let base=PathBuf::from(base);
  for layout in ["en","zh"]{
   let d=base.join(layout);let data=d.join("catalog");let (rid,sid)=open_fixture(&d,&data);
   let fresh=|data:&Path,ctx:&Ctx|test_fresh(data,ctx,&d);
   let scope=|rid:&str,sid:&str,labels:bool|json!({"root_id":rid,"session_id":sid,"include_local_labels":labels});
   let st=status(&data,&scope(&rid,&sid,true)).unwrap();assert!(st["can_register"]==true&&counts(&data)==[0,0,0],"{st}");
   let expected=read(&d.join("expect.json"));let want=expected["checks"]["deployment_groups"].as_object().unwrap();
   assert_eq!(st["items"].as_array().unwrap().len(),3);
   let v2=st["items"].as_array().unwrap().iter().find(|r|r["publisher"]=="Fictional A"&&r["version"]=="2.0").unwrap()["path"].as_str().unwrap().to_owned();
   let v1=st["items"].as_array().unwrap().iter().find(|r|r["publisher"]=="Fictional A"&&r["version"]=="1.0").unwrap()["path"].as_str().unwrap().to_owned();
   let anon=status(&data,&scope(&rid,&sid,false)).unwrap();assert!(anon["items"].as_array().unwrap().iter().all(|r|r["path"].is_null()&&r["publisher"].is_null()&&r["name"].is_null()&&r["version"].is_null()&&r["entry"].is_null()));
   // A real production preview cannot make native registry+PE claims on Linux,
   // even if a malicious caller or test fixture supplied a saved claim.
   let req=request(&data,&rid,&sid,false,&[]);assert!(preview(&data,&req).is_err());
   let p=preview_with(&data,&req,fresh).unwrap();assert_eq!(p["new_assets"],3);
   assert!(apply_with(&data,&with_digest(req.clone(),&p,false),fresh).is_err());
   let mut fake=with_digest(req.clone(),&p,true);fake["digest"]=json!("0".repeat(64));assert!(apply_with(&data,&fake,fresh).is_err());
   let a=apply_with(&data,&with_digest(req.clone(),&p,true),fresh).unwrap();assert_eq!(counts(&data),[3,3,3]);assert!(db_rows(&data).iter().all(|r|!r.5));assert!(apply_with(&data,&with_digest(req,&p,true),fresh).is_err());
   let u=json!({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":true});undo(&data,&u).unwrap();assert_eq!(counts(&data),[0,0,0]);
   assert!(preview_with(&data,&request(&data,&rid,&sid,true,&[v1.clone(),v2.clone()]),fresh).is_err());
   let req=request(&data,&rid,&sid,true,&[v2.clone()]);let p=preview_with(&data,&req,fresh).unwrap();assert_eq!(p["new_assets"],2);assert_eq!(p["deployment_count"],3);
   let file=d.join("recognition-test-only.json");let original=fs::read(&file).unwrap();let mut modified=fixture_source(&d);modified["product_claims_v70"]["items"][0]["publisher"]=json!("Changed producer witness");
   fs::write(&file,modified.to_string()).unwrap();assert!(apply_with(&data,&with_digest(req.clone(),&p,true),fresh).is_err());assert_eq!(counts(&data),[0,0,0]);fs::write(&file,original).unwrap();
   let a=apply_with(&data,&with_digest(req,&p,true),fresh).unwrap();assert_eq!(counts(&data),[2,3,3]);
   let saved=db_rows(&data);
   let target=d.join("tree");let mut groups:BTreeMap<String,(BTreeSet<String>,BTreeSet<String>)>=BTreeMap::new();
   for (_,aid,canonical,publisher,ver,preferred,entry) in &saved{
     let r=Path::new(canonical).strip_prefix(&target).unwrap().to_string_lossy().replace('\\',"/");
     assert_eq!(*preferred,r==v2);assert!(Path::new(entry).starts_with(canonical)&&Path::new(entry).is_file());
     assert!(matches!(ver.as_str(),"1.0"|"2.0"));let g=groups.entry(publisher.clone()).or_default();g.0.insert(r);g.1.insert(aid.clone());
   }
   assert_eq!(groups.len(),want.len());for (provider,paths) in want{assert_eq!(groups[provider].1.len(),1);assert_eq!(groups[provider].0,paths.as_array().unwrap().iter().map(|v|v.as_str().unwrap().to_owned()).collect());}
   assert_ne!(groups["Fictional A"].1,groups["Fictional B"].1);
   let con=connection(&data,false).unwrap();assert_eq!(con.query_row("SELECT count(*) FROM entrypoints WHERE requires_review=1 AND is_preferred=0",[],|r|r.get::<_,i64>(0)).unwrap(),3);drop(con);
   let aid=groups["Fictional A"].1.iter().next().unwrap();let asset=invoke(&data,"assets.get",json!({"asset_id":aid})).unwrap();assert_eq!(asset["locations"].as_array().unwrap().len(),2);assert!(asset["locations"].as_array().unwrap().iter().all(|l|l["publisher"]=="Fictional A"));
   let sid2=publish_fixture(&d,&data,&rid);let st2=status(&data,&scope(&rid,&sid2,true)).unwrap();assert!(st2["can_register"]==false&&st2["items"].as_array().unwrap().iter().all(|r|r["status"]=="registered"),"{st2}");
   assert_eq!(db_rows(&data),saved);assert!(undo(&data,&json!({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":true})).is_err());
   let cur=st2["revision"].clone();crate::root_exclusions::write(&data,&json!({"root_id":rid,"paths":[v1],"expected_revision":cur,"confirm":true})).unwrap();
   let o=crate::discovery::observe_root(&data,&json!({"root_id":rid,"confirm":true}),None,crate::scan_jobs::FsBudget::defaults()).unwrap();
   let projection=projection(&o.snapshot,&fixture_source(&d),&o.volume,o.depth);assert_eq!(projection["state"],"unavailable");
   let st3=status(&data,&scope(&rid,&sid2,true)).unwrap();assert!(st3["can_register"]==false);assert_eq!(db_rows(&data),saved);
   println!("R11 {layout}: original metadata contract + real SQLite 0→3 standalone→0 undo→2 assets/3 deployments/3 locked entries, original publisher groups, selected preferred V2, exact repeat scan records; anonymous status, forged digest, no confirm, two preferred, changed producer and partial scope rejected. Linux production native preview rejected synthetic receipt.");
  }
 }
 #[test]fn original_r11_safety_controls(){
  let _serial=FIXTURE_LOCK.lock().unwrap();
  let Some(base)=std::env::var_os("PANDIAN_R11_FIXTURE")else{return};let base=PathBuf::from(base);
  for layout in ["en","zh"]{
   let d=base.join(layout);let data=d.join("catalog-safety");let (rid,sid)=open_fixture(&d,&data);let fresh=|data:&Path,ctx:&Ctx|test_fresh(data,ctx,&d);
   let req=request(&data,&rid,&sid,true,&[]);let p=preview_with(&data,&req,fresh).unwrap();
   let ep=fixture_source(&d)["product_claims_v70"]["items"][0]["entry"].as_str().unwrap().to_owned();
   let ep=d.join("tree").join(ep);let bytes=fs::read(&ep).unwrap();let old=d.join("test-fixture-original-exe");
   // Only generated inert fixture files. Real new file identity despite identical bytes.
   fs::rename(&ep,&old).unwrap();fs::write(&ep,&bytes).unwrap();let attempt=apply_with(&data,&with_digest(req.clone(),&p,true),fresh);
   fs::rename(&ep,d.join("test-fixture-replacement-exe")).unwrap();fs::rename(&old,&ep).unwrap();assert!(attempt.is_err());assert_eq!(counts(&data),[0,0,0]);
   // Real user decision pin (test catalog only) with its ordinary public preview
   // and apply contract. Product grouping must never overwrite it on later scan.
   let c=connection(&data,false).unwrap();let cid:String=c.query_row("SELECT id FROM discovery_candidates WHERE scan_id=? AND tier='auto_recommended' ORDER BY id LIMIT 1",[&sid],|r|r.get(0)).unwrap();drop(c);
   let mut pin=json!({"scan_id":sid,"candidate_id":cid,"kind":"app","independent":true,"expected_revision":req["expected_revision"]});
   let preview=crate::manual_pin::preview(&data,&pin).unwrap();pin["digest"]=preview["digest"].clone();pin["confirm"]=json!(true);crate::manual_pin::apply(&data,&pin).unwrap();
   let sid2=publish_fixture(&d,&data,&rid);let req2=request(&data,&rid,&sid2,true,&[]);assert!(preview_with(&data,&req2,fresh).is_err());assert!(status(&data,&json!({"root_id":rid,"session_id":sid2,"include_local_labels":true})).unwrap()["can_register"]==false);assert_eq!(counts(&data),[0,0,0]);
   let c=connection(&data,false).unwrap();assert_eq!(c.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),1);
   assert_eq!(c.query_row("SELECT count(*) FROM discovery_candidates WHERE scan_id=? AND json_extract(proposed_asset_json,'$.manual_decision.state')='retained_same_identity'",[&sid2],|r|r.get::<_,i64>(0)).unwrap(),1);
   println!("R11 {layout}: same-byte replacement physical ID rejected; ordinary user classification lock still exists after rescan and prevents new grouping.");
  }
 }

 #[test]fn original_r01_formal_catalog_contract(){
  let _serial=FIXTURE_LOCK.lock().unwrap();
  let Some(base)=std::env::var_os("PANDIAN_R01_FIXTURE")else{return};let base=PathBuf::from(base);
  for layout in ["en","zh"]{
   let d=base.join(layout);let data=d.join("catalog");let (rid,sid)=open_fixture(&d,&data);
   let fresh=|data:&Path,ctx:&Ctx|test_fresh(data,ctx,&d);
   let scope=|sid:&str,labels:bool|json!({"root_id":rid,"session_id":sid,"include_local_labels":labels});
   let st=status(&data,&scope(&sid,true)).unwrap();assert!(st["can_register"]==true&&counts(&data)==[0,0,0],"{st}");
   assert_eq!(st["items"].as_array().unwrap().len(),1);let r=&st["items"][0];
   assert_eq!(r["maintenance_count"],3);assert_eq!(r["scoped_shortcut_count"],2);
   let anon=status(&data,&scope(&sid,false)).unwrap();assert!(anon["items"][0]["maintenance"].is_null()&&anon["items"][0]["scoped_shortcuts"].is_null());
   let req=request(&data,&rid,&sid,false,&[]);assert!(preview(&data,&req).is_err());
   let p=preview_with(&data,&req,fresh).unwrap();assert_eq!(p["new_assets"],1);
   assert!(apply_with(&data,&with_digest(req.clone(),&p,false),fresh).is_err());
   let mut fake=with_digest(req.clone(),&p,true);fake["digest"]=json!("0".repeat(64));assert!(apply_with(&data,&fake,fresh).is_err());
   let maintenance=r["maintenance"][0]["path"].as_str().unwrap();
   let ep=d.join("tree").join(maintenance);let bytes=fs::read(&ep).unwrap();let old=d.join("test-original-maintenance");
   fs::rename(&ep,&old).unwrap();fs::write(&ep,&bytes).unwrap();
   assert!(apply_with(&data,&with_digest(req.clone(),&p,true),fresh).is_err());assert_eq!(counts(&data),[0,0,0]);
   fs::rename(&ep,d.join("test-replacement-maintenance")).unwrap();fs::rename(&old,&ep).unwrap();
   let link=d.join("tree").join(r["scoped_shortcuts"][0]["path"].as_str().unwrap());let original=fs::read(&link).unwrap();let mut changed=original.clone();changed[0]^=1;fs::write(&link,&changed).unwrap();
   assert!(apply_with(&data,&with_digest(req.clone(),&p,true),fresh).is_err());assert_eq!(counts(&data),[0,0,0]);fs::write(&link,&original).unwrap();
   let a=apply_with(&data,&with_digest(req.clone(),&p,true),fresh).unwrap();assert_eq!(counts(&data),[1,1,4]);
   assert!(apply_with(&data,&with_digest(req,&p,true),fresh).is_err());
   let c=connection(&data,false).unwrap();let aid:String=c.query_row("SELECT id FROM assets",[],|r|r.get(0)).unwrap();
   assert_eq!(c.query_row("SELECT count(*) FROM entrypoints WHERE role='primary' AND requires_review=1 AND is_preferred=0 AND target_file_id IS NOT NULL",[],|r|r.get::<_,i64>(0)).unwrap(),1);
   assert_eq!(c.query_row("SELECT count(*) FROM entrypoints WHERE role='maintenance' AND requires_review=1 AND is_preferred=0 AND target_file_id IS NOT NULL",[],|r|r.get::<_,i64>(0)).unwrap(),3);
   let want=read(&d.join("expect.json"));let asset=invoke(&data,"assets.get",json!({"asset_id":aid})).unwrap();let loc=&asset["locations"][0];assert_eq!(loc["entrypoints"].as_array().unwrap().len(),4);assert_eq!(loc["scoped_shortcuts"].as_array().unwrap().len(),2);
   for e in want["entries"].as_array().unwrap(){let path=d.join("tree").join(e["path"].as_str().unwrap());let full=path.to_string_lossy().replace('\\',"/");let role=if e["role"]=="daily"{"primary"}else{"maintenance"};let fid:String=c.query_row("SELECT target_file_id FROM entrypoints WHERE program_path=? AND role=?",params![full,role],|r|r.get(0)).unwrap();assert_eq!(pandian_scanner::observe_item_identity(&path).unwrap()["file_id"],fid);}
   drop(c);
   undo(&data,&json!({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":true})).unwrap();assert_eq!(counts(&data),[0,0,0]);
   let req=request(&data,&rid,&sid,false,&[]);let p=preview_with(&data,&req,fresh).unwrap();apply_with(&data,&with_digest(req,&p,true),fresh).unwrap();
   let saved=db_rows(&data);let sid2=publish_fixture(&d,&data,&rid);assert_eq!(status(&data,&scope(&sid2,true)).unwrap()["items"][0]["status"],"registered");assert_eq!(db_rows(&data),saved);

   // Ordinary discovery explicit review uses the same native-role identities,
   // not a second hidden registration. Its scope is not a fresh provider audit.
   let generic=d.join("catalog-generic");let (_,gsid)=open_fixture(&d,&generic);
   let c=connection(&generic,false).unwrap();
   let cid:String=c.query_row("SELECT id FROM discovery_candidates WHERE scan_id=? AND json_extract(proposed_asset_json,'$.kind')='app' AND tier='auto_recommended'",[&gsid],|r|r.get(0)).unwrap();
   let rev:i64=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0)).unwrap();
   let prev=pandian_review_commit::preview(&c,&gsid,&[cid.clone()],"accept",rev).unwrap();drop(c);
   let restore=catalog_snapshot(&generic,true).unwrap();let mut c=connection(&generic,true).unwrap();
   let ep=d.join("tree").join(maintenance);let old=d.join("test-original-generic");fs::rename(&ep,&old).unwrap();fs::write(&ep,&bytes).unwrap();
   let stopped=pandian_review_commit::apply(&mut c,&gsid,&[cid.clone()],"accept",rev,prev["digest"].as_str().unwrap(),&restore,pandian_scanner::observe_item_identity).unwrap();assert_eq!(stopped["failed"][0]["reason"],"installed_entry_identity_changed");assert_eq!(counts(&generic),[0,0,0]);
   fs::rename(&ep,d.join("test-replacement-generic")).unwrap();fs::rename(&old,&ep).unwrap();
   let done=pandian_review_commit::apply(&mut c,&gsid,&[cid],"accept",rev,prev["digest"].as_str().unwrap(),&restore,pandian_scanner::observe_item_identity).unwrap();assert_eq!(done["succeeded"].as_array().unwrap().len(),1);assert_eq!(counts(&generic),[1,1,4]);
   assert_eq!(c.query_row("SELECT count(*) FROM entrypoints WHERE requires_review=1 AND is_preferred=0 AND target_file_id IS NOT NULL",[],|r|r.get::<_,i64>(0)).unwrap(),4);
   println!("R01 {layout}: one installed asset, one deployment, 4 exact role/NTFS-independent physical receipts, 2 observed link hashes, no default maintenance or execution; preview/confirm/undo/rescan, source byte and maintenance replacement, forged digest and generic review replacement rejected. Linux test-only provider seam.");
  }
 }
 /// An isolated test runner for the real-browser QA transport. The shipped
 /// binary contains neither this RPC bridge nor the sidecar-based callback.
 #[test]fn v89_browser_fixture_rpc(){
  let Some(base)=std::env::var_os("PANDIAN_V89_BROWSER_CASE")else{return};let base=PathBuf::from(base);let data=base.join("browser-catalog-v89");
  let cmd=std::env::var("PANDIAN_V89_BROWSER_OP").unwrap();let p:Value=serde_json::from_str(&std::env::var("PANDIAN_V89_BROWSER_PARAMS").unwrap()).unwrap();let fresh=|d:&Path,c:&Ctx|test_fresh(d,c,&base);
  let result=match cmd.as_str(){"bootstrap"=>{fs::create_dir(&data).unwrap();initialize(&data).unwrap();let root=fs::read_to_string(base.join("scope-root.txt")).unwrap();let rid=crate::discovery::add_root(&data,&json!({"path":root,"depth":32})).unwrap()["root_id"].as_str().unwrap().to_owned();let sid=publish_fixture(&base,&data,&rid);Ok(json!({"root_id":rid,"session_id":sid}))},"preview"=>preview_with(&data,&p,fresh),"apply"=>apply_with(&data,&p,fresh),_=>Err(bad())};let v=match result{Ok(v)=>json!({"ok":true,"data":v}),Err(e)=>json!({"ok":false,"error":{"code":e.code,"message":e.message}})};println!("V89_FIXTURE_RPC={v}");
 }
 #[test]fn r11_browser_fixture_rpc(){
  let Some(base)=std::env::var_os("PANDIAN_R11_BROWSER_CASE")else{return};
  let base=PathBuf::from(base);let data=base.join("browser-catalog");
  let cmd=std::env::var("PANDIAN_R11_BROWSER_OP").unwrap();let p:Value=serde_json::from_str(&std::env::var("PANDIAN_R11_BROWSER_PARAMS").unwrap()).unwrap();
  let fresh=|data:&Path,ctx:&Ctx|test_fresh(data,ctx,&base);
  let result=match cmd.as_str(){
   "bootstrap"=>{let(rid,sid)=open_fixture(&base,&data);Ok(json!({"root_id":rid,"session_id":sid}))},
   "preview"=>preview_with(&data,&p,fresh),"apply"=>apply_with(&data,&p,fresh),_=>Err(bad())};
  let v=match result{Ok(v)=>json!({"ok":true,"data":v}),Err(e)=>json!({"ok":false,"error":{"code":e.code,"message":e.message}})};
  println!("R11_FIXTURE_RPC={v}");
 }
}

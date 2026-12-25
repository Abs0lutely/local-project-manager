//! V92 explicit metadata-only jpackage Java environment association. Never
//! launches, selects the actual launcher runtime, changes entry binding, or
//! creates a primary Asset. Exact current observation + confirmed parent.
use super::*;
use std::{collections::BTreeSet,path::PathBuf,time::{Instant,Duration}};
const FORM:&str="explicit_jpackage_bundled_v92";
const ADAPTER:&str="windows_jpackage_default_layout_v92";
const CAP:usize=1024*1024;
fn bad()->CoreError{err("ERR_VALIDATION","请选择已登记的独立应用及本轮明确的随附Java结构线索")}
fn stale()->CoreError{err("ERR_STALE_REVISION","环境、父软件、范围或台账已变化，请重新完整核对")}
fn unknown()->CoreError{err("ERR_JAVA_SCOPE_UNKNOWN","随附Java结构证据或实际父入口不足；未登记、未运行")}
fn conflict()->CoreError{err("ERR_JAVA_RELATION_CONFLICT","存在其他运行时、独立登记、人工决定或历史关系；不自动改变归属")}
fn tok(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn s<'a>(v:&'a Value,k:&str)->R<&'a str>{v[k].as_str().filter(|s|!s.is_empty()).ok_or_else(bad)}
fn keys(p:&Value,ks:&[&str])->R<()>{if p.as_object().is_none_or(|m|m.len()!=ks.len()||m.keys().any(|k|!ks.contains(&k.as_str()))){Err(bad())}else{Ok(())}}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","无法生成记录编号"))?;Ok(b.iter().map(|x|format!("{x:02x}")).collect())}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(json!([FORM,v]).to_string().as_bytes()))}
fn spelling(p:&str)->String{p.replace('\\',"/")}
fn compare(p:&str)->String{if cfg!(windows){spelling(p).to_lowercase()}else{p.into()}}
fn inside(p:&str,r:&str)->bool{let(p,r)=(compare(p),compare(r));p==r||p.strip_prefix(r.trim_end_matches('/')).is_some_and(|x|x.starts_with('/'))}
fn overlap(a:&str,b:&str)->bool{inside(a,b)||inside(b,a)}
fn rel(p:&str)->bool{p=="."||pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&p.len()<=32760}
fn join(a:&str,b:&str)->String{if a=="."{b.into()}else{format!("{a}/{b}")}}
fn at(root:&str,p:&str)->R<PathBuf>{if !rel(p)||!Path::new(root).is_absolute(){return Err(bad())}Ok(if p=="."{PathBuf::from(root)}else{Path::new(root).join(p)})}
fn absolute(root:&str,p:&str)->R<String>{Ok(spelling(at(root,p)?.to_str().ok_or_else(bad)?))}
fn valid_identity(id:&Value,vol:&str)->bool{id["volume_id"]==vol&&id["file_id"].as_str().is_some_and(|x|!x.is_empty()&&x.len()<=256)}
fn no_scan(c:&Connection)->R<()>{if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{Err(stale())}else{Ok(())}}
struct Scope{rid:String,sid:String,root:String,volume:String,depth:u8,proof:Value,product:Value}
fn scope(data:&Path,c:&Connection,p:&Value)->R<Scope>{
 no_scan(c)?;let rid=tok(&p["root_id"])?;let sid=tok(&p["session_id"])?;
 let(root,vol,depth,base,ex):(String,Option<String>,u8,Option<String>,String)=c.query_row("SELECT path,volume_id,max_depth,last_baseline_scan_id,exclude_patterns_json FROM scan_roots WHERE id=? AND is_enabled=1",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(unknown)?;
 let volume=vol.ok_or_else(unknown)?;if base.as_deref()!=Some(sid)||!serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty()){return Err(unknown())}
 let newest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;if newest.as_deref()!=Some(sid){return Err(stale())}
 if !c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status='completed') AND NOT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=?1 AND root_id=?2 AND status!='completed')",params![sid,rid],|r|r.get::<_,bool>(0))?{return Err(unknown())}
 if c.query_row("SELECT EXISTS(SELECT 1 FROM recognition_rule_packs WHERE is_enabled=1)",[],|r|r.get::<_,bool>(0))?{return Err(unknown())}
 let exe=std::env::current_exe().map_err(|_|bad())?;if !Path::new(&root).is_absolute(){return Err(unknown())}
 for x in [data,exe.parent().ok_or_else(bad)?]{if overlap(&root,x.to_str().ok_or_else(bad)?){return Err(unknown())}}
 let(raw,prod):(Option<String>,Option<String>)=c.query_row("SELECT CASE WHEN length(CAST(json_extract(summary_json,'$.jpackage_runtime_evidence_v92') AS BLOB))<=1048576 THEN json_extract(summary_json,'$.jpackage_runtime_evidence_v92') END, CASE WHEN length(CAST(json_extract(summary_json,'$.product_evidence_v70') AS BLOB))<=262144 THEN json_extract(summary_json,'$.product_evidence_v70') END FROM scan_sessions WHERE id=? AND status='completed' AND json_extract(summary_json,'$.baseline_advanced')=1",[sid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(unknown)?;
 let proof:Value=serde_json::from_str(&raw.ok_or_else(unknown)?).map_err(|_|unknown())?;
 let product=prod.map(|p|serde_json::from_str::<Value>(&p)).transpose().map_err(|_|unknown())?.unwrap_or(Value::Null);
 if proof["adapter"]!=ADAPTER||proof["state"]!="observed"||proof["scan_depth"]!=depth||!valid_identity(&proof["root_identity"],&volume)||pandian_scanner::observe_item_identity(Path::new(&root)).as_ref()!=Some(&proof["root_identity"])||proof["items"].as_array().is_none_or(|v|v.len()>64){return Err(unknown())}
 Ok(Scope{rid:rid.into(),sid:sid.into(),root,volume,depth,proof,product})
}
struct Budget{used:usize,start:Instant}
impl Budget{
 fn new()->Self{Self{used:0,start:Instant::now()}}
 fn check(&self)->R<()>{if self.used>CAP||self.start.elapsed()>Duration::from_secs(1){return Err(unknown())}Ok(())}
 fn charge(&mut self,n:usize)->R<()>{self.used=self.used.saturating_add(n);self.check()}
}
fn file(sc:&Scope,row:&Value,path:&str,b:&Budget)->R<PathBuf>{
 b.check()?;let p=at(&sc.root,path)?;
 if row["path"]!=path||!valid_identity(&row["identity"],&sc.volume)||row["link_count"]!=1||!row["size_bytes"].as_u64().is_some_and(|v|v>0){return Err(unknown())}
 let now=pandian_scanner::observe_resource_stamp(&p).ok_or_else(unknown)?;
 if now["identity"]!=row["identity"]||now["link_count"]!=1||now["size_bytes"]!=row["size_bytes"]{return Err(stale())}b.check()?;Ok(p)
}
fn recheck(sc:&Scope,row:&Value,b:&mut Budget)->R<()>{
 if row["standard_layout_only"]!=true||row["runtime_verified"]!=false||row["launcher_runtime_selection_known"]!=false||row["configuration_contents_read"]!=false{return Err(unknown())}
 let base=s(row,"image_root")?;let runtime=join(base,"runtime");if row["runtime"]!=runtime{return Err(unknown())}
 let guards=row["directory_guards"].as_array().filter(|x|(3..=17).contains(&x.len())).ok_or_else(unknown)?;
 let mut seen=BTreeSet::new();
 for g in guards{let path=s(g,"path")?;if path!=base&&!(path.rsplit_once('/').map_or(base==".",|(parent,_)|parent==base))&&![join(&runtime,"bin"),join(&runtime,"bin/server"),join(&runtime,"lib")].iter().any(|x|x==path){return Err(unknown())}if !seen.insert(path){return Err(unknown())}
  b.check()?;if pandian_scanner::jpackage_runtime::directory_names_receipt(&at(&sc.root,path)?).as_ref()!=Some(&g["receipt"]){return Err(stale())}
 }
 if !seen.contains(base)||!seen.contains(join(base,"app").as_str())||!seen.contains(runtime.as_str())||![join(&runtime,"bin"),join(&runtime,"bin/server"),join(&runtime,"lib")].iter().all(|p|seen.contains(p.as_str())){return Err(unknown())}
 let ds=row["directories"].as_array().filter(|v|v.len()==6).ok_or_else(unknown)?;
 for(p,v)in [base.to_owned(),join(base,"app"),runtime.clone(),join(&runtime,"bin"),join(&runtime,"bin/server"),join(&runtime,"lib")].iter().zip(ds){
  b.check()?;if v["path"]!=*p||!valid_identity(&v["identity"],&sc.volume)||pandian_scanner::observe_item_identity(&at(&sc.root,p)?).as_ref()!=Some(&v["identity"]){return Err(stale())}
 }
 if ds[0]["identity"]!=row["image_identity"]||ds[2]["identity"]!=row["runtime_identity"]{return Err(unknown())}
 for(k,suffix)in [("jli","bin/jli.dll"),("jvm","bin/server/jvm.dll"),("modules","lib/modules")]{file(sc,&row[k],&join(&runtime,suffix),b)?;}
 let launchers=row["launchers"].as_array().filter(|v|(1..=8).contains(&v.len())).ok_or_else(unknown)?;
 for x in launchers{
  let ep=s(&x["entry"],"path")?;let name=ep.rsplit('/').next().ok_or_else(unknown)?;let stem=name.strip_suffix(".exe").ok_or_else(unknown)?;
  if !rel(stem)||stem.contains('/')||ep!=join(base,name){return Err(unknown())}
  file(sc,&x["entry"],ep,b)?;file(sc,&x["configuration_metadata"],&join(&join(base,"app"),&format!("{stem}.cfg")),b)?;
 }
 let opt=row["optional_members"].as_array().filter(|v|v.len()<=3).ok_or_else(unknown)?;let mut selected=BTreeSet::new();
 for m in opt{let p=s(m,"path")?;if !["bin/java.exe","bin/javaw.exe","bin/keytool.exe"].iter().any(|n|join(&runtime,n)==p)||!selected.insert(p){return Err(unknown())}file(sc,m,p,b)?;}
 let relp=join(&runtime,"release");let rr=&row["release"]["file"];let p=file(sc,rr,&relp,b)?;
 let size=rr["size_bytes"].as_u64().filter(|s|*s<=16384).ok_or_else(unknown)? as usize;b.charge(size.max(1).saturating_add(1))?;
 let hash=pandian_scanner::observe_file_receipt(&p,size.max(1)).ok_or_else(stale)?;
 if hash["identity"]!=rr["identity"]||hash["size"]!=rr["size_bytes"]||hash["sha256"]!=rr["sha256"]||row["release"]["fields"]["java_base"]!=true{return Err(stale())}
 if pandian_scanner::observe_item_identity(Path::new(&sc.root)).as_ref()!=Some(&sc.proof["root_identity"]){return Err(stale())}b.check()
}
fn proposal(sc:&Scope,row:&Value)->String{hash(&json!([ADAPTER,sc.rid,sc.sid,sc.root,sc.proof["root_identity"],row]))}
fn entry_fields(c:&Connection,aid:&str,did:&str)->R<Vec<Value>>{
 let mut q=c.prepare("SELECT e.id,e.program_path,e.target_file_id,e.requires_review,e.kind,e.role FROM entrypoints e JOIN deployments d ON e.deployment_id=d.id WHERE d.asset_id=? AND d.id=? AND e.role='primary' ORDER BY e.id LIMIT 9")?;
 let v=q.query_map(params![aid,did],|r|Ok(json!({"entrypoint_id":r.get::<_,String>(0)?,"path":r.get::<_,String>(1)?,"file_id":r.get::<_,Option<String>>(2)?,"locked":r.get::<_,bool>(3)?,"kind":r.get::<_,String>(4)?,"role":r.get::<_,String>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;Ok(v)
}
fn anchor(c:&Connection,sc:&Scope,row:&Value)->R<Value>{
 let base=absolute(&sc.root,s(row,"image_root")?)?;let id=&row["image_identity"];
 let mut q=c.prepare("SELECT a.id,a.display_name,a.kind,a.revision,d.id,d.canonical_path,d.volume_id,d.root_dir_file_id,d.delivery_form,d.revision,d.health_status FROM deployments d JOIN assets a ON a.id=d.asset_id WHERE d.canonical_path IS NOT NULL AND (replace(d.canonical_path,char(92),'/')=?1 COLLATE NOCASE OR (d.volume_id=?2 AND d.root_dir_file_id=?3)) AND a.archive_status='active' AND d.is_archived=0 LIMIT 3")?;
 let v=q.query_map(params![base,sc.volume,s(id,"file_id")?],|r|Ok(json!({"asset_id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"asset_kind":r.get::<_,String>(2)?,"asset_revision":r.get::<_,i64>(3)?,"deployment_id":r.get::<_,String>(4)?,"path":r.get::<_,String>(5)?,"volume_id":r.get::<_,Option<String>>(6)?,"file_id":r.get::<_,Option<String>>(7)?,"delivery":r.get::<_,String>(8)?,"deployment_revision":r.get::<_,i64>(9)?,"health":r.get::<_,String>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let [app]=v.as_slice()else{return Err(if v.is_empty(){unknown()}else{conflict()})};
 if spelling(s(app,"path")?)!=base||app["volume_id"]!=sc.volume||app["file_id"]!=id["file_id"]||!matches!(app["asset_kind"].as_str(),Some("app"|"portable"))||!matches!(app["delivery"].as_str(),Some("installed"|"portable"))||matches!(app["health"].as_str(),Some("offline"|"not_deployed"|"partial_missing"|"suspected_remnant"|"entry_broken")){return Err(conflict())}
 let aid=s(app,"asset_id")?;let did=s(app,"deployment_id")?;
 if c.query_row("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE target_asset_id=? AND relation_type IN ('parent_child','bundled_component'))",[aid],|r|r.get::<_,bool>(0))?{return Err(conflict())}
 let entries=entry_fields(c,aid,did)?;let [entry]=entries.as_slice()else{return Err(unknown())};
 if entry["kind"]!="executable"||entry["locked"]!=true{return Err(unknown())}
 let selected:Vec<_>=row["launchers"].as_array().ok_or_else(unknown)?.iter().filter(|v|v["entry"]["identity"]["file_id"]==entry["file_id"]&&v["entry"]["path"].as_str().and_then(|p|absolute(&sc.root,p).ok()).as_deref()==s(entry,"path").ok().map(spelling).as_deref()).collect();
 let [layout]=selected.as_slice()else{return Err(unknown())};
 if layout["entry"]["identity"]["volume_id"]!=sc.volume{return Err(unknown())}
 let basis=if app["delivery"]=="installed"{
  let p=&sc.product;if p["version"]!=1||p["state"]!="complete"||p["root_identity"]!=sc.proof["root_identity"]||p["depth"]!=sc.depth{return Err(unknown())}
  let rows=p["items"].as_array().filter(|v|v.len()<=64).ok_or_else(unknown)?;
  let matches:Vec<_>=rows.iter().filter(|claim|claim["path"]==row["image_root"]&&claim["identity"]==row["image_identity"]&&claim["entry"]==layout["entry"]["path"]&&claim["entry_identity"]==layout["entry"]["identity"]&&claim["basis"]=="local_registry_pe_concordance"&&matches!(claim["entry_basis"].as_str(),Some("app_paths_exact"|"start_menu_exact"|"explicit_static_shortcut"|"registry_pe_unique_under_complete_scope"))).collect();
  let [claim]=matches.as_slice()else{return Err(unknown())};
  let runtime=s(row,"runtime")?;if rows.iter().any(|other|other["identity"]!=row["image_identity"]&&other["path"].as_str().is_some_and(|p|p==runtime||p.strip_prefix(runtime).is_some_and(|v|v.starts_with('/')))){return Err(conflict())}
  json!({"source":"same_scan_installed_registry_pe_anchor","entry_basis":claim["entry_basis"],"publisher_authenticated":false})
 }else{json!({"source":"explicit_registered_portable_locked_entry","publisher_authenticated":false})};
 let mut out=app.clone();out["entrypoint"]=entry.clone();out["entry_proof"]=layout["entry"].clone();out["anchor_basis"]=basis;Ok(out)
}
fn runtime_ids(row:&Value)->R<BTreeSet<String>>{
 let mut ids=BTreeSet::new();
 for x in row["directories"].as_array().filter(|v|v.len()==6).ok_or_else(unknown)?.iter().skip(2).chain([&row["release"]["file"],&row["jli"],&row["jvm"],&row["modules"]]).chain(row["optional_members"].as_array().ok_or_else(unknown)?.iter()){
  ids.insert(s(&x["identity"],"file_id")?.to_owned());
 }Ok(ids)
}
fn conflicts(c:&Connection,sc:&Scope,row:&Value,parent:&Value)->R<()>{
 if row["other_runtime_layouts"].as_array().is_none_or(|v|!v.is_empty()){return Err(conflict())}
 let rt=absolute(&sc.root,s(row,"runtime")?)?;let ids=runtime_ids(row)?;let aid=s(parent,"asset_id")?;let did=s(parent,"deployment_id")?;
 let mut q=c.prepare("SELECT id,asset_id,canonical_path,volume_id,root_dir_file_id FROM deployments WHERE canonical_path IS NOT NULL AND is_archived=0 LIMIT 4097")?;
 let d=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if d.len()>4096{return Err(unknown())}for(id,a,path,v,f)in d{
  if id==did&&a==aid{continue}
  if inside(&path,&rt)||v.as_deref()==Some(sc.volume.as_str())&&f.as_ref().is_some_and(|x|ids.contains(x)){return Err(conflict())}
 }
 let mut q=c.prepare("SELECT e.program_path,e.target_file_id,d.volume_id FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.is_archived=0 LIMIT 8193")?;
 let v=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if v.len()>8192{return Err(unknown())}for(path,id,vol)in v{if inside(&path,&rt)||vol.as_deref()==Some(sc.volume.as_str())&&id.as_ref().is_some_and(|x|ids.contains(x)){return Err(conflict())}}
 let mut q=c.prepare("SELECT scope_type,scope_value,CASE WHEN length(CAST(payload_json AS BLOB))<=262144 THEN payload_json END FROM user_overrides LIMIT 4097")?;
 let v=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if v.len()>4096{return Err(unknown())}
 for(k,key,raw)in v{
  let p:Value=serde_json::from_str(&raw.ok_or_else(unknown)?).map_err(|_|unknown())?;
  if k=="canonical_path"&&inside(&key,&rt)||p["path"].as_str().is_some_and(|x|inside(x,&rt))||p["identity"]["volume_id"]==sc.volume&&p["identity"]["file_id"].as_str().is_some_and(|x|ids.contains(x)){return Err(conflict())}
 }
 Ok(())
}
fn environment_rows(c:&Connection)->R<Vec<Value>>{
 let mut q=c.prepare("SELECT id,name,root_path,env_type,managed_by,version,interpreter_path,needs_rebuild,CASE WHEN length(CAST(metadata_json AS BLOB))<=262144 THEN metadata_json END,created_at,updated_at FROM environments ORDER BY id LIMIT 4097")?;
 let v=q.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,"managed_by":r.get::<_,String>(4)?,"version":r.get::<_,Option<String>>(5)?,"interpreter":r.get::<_,Option<String>>(6)?,"needs_rebuild":r.get::<_,i64>(7)?,"metadata_raw":r.get::<_,Option<String>>(8)?,"created_at":r.get::<_,String>(9)?,"updated_at":r.get::<_,String>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if v.len()>4096{return Err(unknown())}Ok(v)
}
fn same_layout(a:&Value,b:&Value)->bool{let(mut a,mut b)=(a.clone(),b.clone());if let Some(x)=a.as_object_mut(){x.remove("directory_guards");}if let Some(x)=b.as_object_mut(){x.remove("directory_guards");}a==b}
fn existing(c:&Connection,sc:&Scope,row:&Value,parent:&Value)->R<Option<Value>>{
 let rt=absolute(&sc.root,s(row,"runtime")?)?;let mut found=None;
 for e in environment_rows(c)?{
  let meta:Value=serde_json::from_str(e["metadata_raw"].as_str().ok_or_else(unknown)?).map_err(|_|unknown())?;
  if !overlap(s(&e,"path")?,&rt)&&meta["directory_identity"]!=row["runtime_identity"]{continue}
  if found.is_some()||spelling(s(&e,"path")?)!=rt||e["kind"]!="java"||e["managed_by"]!="bundled"||meta["source"]!=FORM||meta["directory_identity"]!=row["runtime_identity"]||meta["parent_asset_id"]!=parent["asset_id"]||meta["parent_deployment_id"]!=parent["deployment_id"]||!same_layout(&meta["layout"],row){return Err(conflict())}
  let links:i64=c.query_row("SELECT count(*) FROM asset_relations WHERE target_env_id=? AND source_asset_id=? AND relation_type='uses_env' AND link_mechanism='explicit' AND created_by='user' AND json_extract(evidence_json,'$.format')=? AND json_extract(evidence_json,'$.parent_deployment_id')=?",params![s(&e,"id")?,parent["asset_id"].as_str(),FORM,parent["deployment_id"].as_str()],|r|r.get(0))?;
  if links!=1{return Err(conflict())}found=Some(e)
 }Ok(found)
}
pub fn status(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;if p["include_local_labels"]!=true{return Err(bad())}let c=connection(data,false)?;let t=c.unchecked_transaction()?;let revision=rev(&t)?;
 let Ok(sc)=scope(data,&t,p)else{return Ok(json!({"revision":revision,"state":"unknown_scope","items":[],"runtime_verified":false,"launcher_runtime_selection_known":false}))};
 let mut b=Budget::new();let mut items=Vec::new();
 for r in sc.proof["items"].as_array().ok_or_else(unknown)?{
  let mut x=json!({"proposal_id":proposal(&sc,r),"image_path":absolute(&sc.root,s(r,"image_root")?)?,"runtime_path":absolute(&sc.root,s(r,"runtime")?)?,"layout":r,"state":"structure_only","can_confirm":false,"runtime_verified":false,"launcher_runtime_selection_known":false});
  match recheck(&sc,r,&mut b){
   Err(_)=>x["state"]=json!("unknown_changed"),
   Ok(_)=>match anchor(&t,&sc,r){
    Err(_)=>{if r["other_runtime_layouts"].as_array().is_some_and(|v|!v.is_empty()){x["state"]=json!("conflict")}},
    Ok(parent)=>{x["parent"]=parent.clone();if conflicts(&t,&sc,r,&parent).is_err(){x["state"]=json!("conflict")}else{match existing(&t,&sc,r,&parent){
     Err(_)=>x["state"]=json!("conflict"),
     Ok(Some(e))=>{x["state"]=json!("registered");x["environment_id"]=e["id"].clone()},
     Ok(None)=>{x["state"]=json!("can_confirm");x["can_confirm"]=json!(true)}
    }}}
   }
  }items.push(x);b.check()?;
 }
 Ok(json!({"revision":revision,"state":"observed","items":items,"unknown_count":sc.proof["unknown"],"read_budget_reserved_bytes":b.used,"runtime_verified":false,"launcher_runtime_selection_known":false}))
}
fn load_pair(c:&Connection,id:&str)->R<Value>{
 let row=c.query_row("SELECT id,source_asset_id,target_env_id,evidence_json,created_at FROM asset_relations WHERE id=? AND relation_type='uses_env' AND target_env_id IS NOT NULL AND link_mechanism='explicit' AND created_by='user'",[id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"asset_id":r.get::<_,String>(1)?,"env_id":r.get::<_,String>(2)?,"raw":r.get::<_,String>(3)?,"created_at":r.get::<_,String>(4)?}))).optional()?.ok_or_else(stale)?;
 let raw:Value=serde_json::from_str(s(&row,"raw")?).map_err(|_|stale())?;if raw["format"]!=FORM||raw["parent_asset_id"]!=row["asset_id"]||raw["environment_id"]!=row["env_id"]{return Err(stale())}
 let env=environment_rows(c)?.into_iter().find(|e|e["id"]==row["env_id"]).ok_or_else(stale)?;
 let meta:Value=serde_json::from_str(s(&env,"metadata_raw")?).map_err(|_|stale())?;
 if env["kind"]!="java"||env["managed_by"]!="bundled"||meta["source"]!=FORM||meta["parent_asset_id"]!=row["asset_id"]||meta["parent_deployment_id"]!=raw["parent_deployment_id"]{return Err(stale())}
 Ok(json!({"relation":row,"environment":env}))
}
fn unreferenced(c:&Connection,env:&str,expected:i64)->R<()>{let links:i64=c.query_row("SELECT count(*) FROM asset_relations WHERE target_env_id=?",[env],|r|r.get(0))?;
 let used:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM entrypoints WHERE env_id=?) OR EXISTS(SELECT 1 FROM entry_runtime_intent WHERE expected_env_id=?)",params![env,env],|r|r.get(0))?;
 if links!=expected||used{return Err(conflict())}Ok(())}
fn plan(data:&Path,c:&Connection,p:&Value,apply:bool)->R<Value>{
 let action=s(p,"action")?;let mut ks=if action=="attach"{vec!["action","root_id","session_id","proposal_id","asset_id","deployment_id","entrypoint_id","expected_revision"]}else if action=="detach"{vec!["action","relation_id","expected_revision"]}else{return Err(bad())};if apply{ks.extend(["digest","confirm"])}keys(p,&ks)?;
 no_scan(c)?;let revision=rev(c)?;if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 if action=="detach"{let pair=load_pair(c,tok(&p["relation_id"])?)?;unreferenced(c,s(&pair["environment"],"id")?,1)?;return Ok(json!({"action":action,"revision":revision,"pair":pair}))}
 let sc=scope(data,c,p)?;let id=s(p,"proposal_id")?;let rows:Vec<_>=sc.proof["items"].as_array().ok_or_else(unknown)?.iter().filter(|x|proposal(&sc,x)==id).collect();let [row]=rows.as_slice()else{return Err(stale())};
 let mut budget=Budget::new();recheck(&sc,row,&mut budget)?;
 let parent=anchor(c,&sc,row)?;
 if tok(&p["asset_id"])?!=s(&parent,"asset_id")?||tok(&p["deployment_id"])?!=s(&parent,"deployment_id")?||tok(&p["entrypoint_id"])?!=s(&parent["entrypoint"],"entrypoint_id")?{return Err(stale())}
 conflicts(c,&sc,row,&parent)?;if existing(c,&sc,row,&parent)?.is_some(){return Err(conflict())}
 Ok(json!({"action":action,"revision":revision,"scope":{"root_id":sc.rid,"session_id":sc.sid,"root_path":sc.root,"root_identity":sc.proof["root_identity"]},"runtime_path":absolute(&sc.root,s(row,"runtime")?)?,"layout":row,"parent":parent,"proposal_id":id,"runtime_verified":false,"launcher_runtime_selection_known":false}))
}
pub fn preview(data:&Path,p:&Value)->R<Value>{let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(data,&t,p,false)?;Ok(json!({"digest":hash(&x),"expected_revision":x["revision"],"action":x["action"],"parent":x["parent"],"runtime_path":x["runtime_path"],"java_version":x["layout"]["release"]["fields"]["java_version"],"pair":x["pair"],"runtime_verified":false,"launcher_runtime_selection_known":false,"disk_mutation":false}))}
fn insert_env(c:&Connection,e:&Value)->R<()>{c.execute("INSERT INTO environments(id,name,env_type,root_path,interpreter_path,version,managed_by,needs_rebuild,metadata_json,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![s(e,"id")?,s(e,"name")?,s(e,"kind")?,s(e,"path")?,e["interpreter"].as_str(),e["version"].as_str(),s(e,"managed_by")?,e["needs_rebuild"].as_i64().ok_or_else(stale)?,s(e,"metadata_raw")?,s(e,"created_at")?,s(e,"updated_at")?])?;Ok(())}
fn insert_rel(c:&Connection,r:&Value)->R<()>{c.execute("INSERT INTO asset_relations(id,source_asset_id,target_env_id,relation_type,link_mechanism,evidence_json,created_by,created_at) VALUES(?,?,?,'uses_env','explicit',?,'user',?)",params![s(r,"id")?,s(r,"asset_id")?,s(r,"env_id")?,s(r,"raw")?,s(r,"created_at")?])?;Ok(())}
fn remove_pair(c:&Connection,pair:&Value)->R<()>{
 let r=&pair["relation"];let e=&pair["environment"];let id=s(r,"id")?;let eid=s(e,"id")?;
 if load_pair(c,id)?!=*pair{return Err(stale())}unreferenced(c,eid,1)?;
 if c.execute("DELETE FROM asset_relations WHERE id=? AND evidence_json=?",params![id,s(r,"raw")?])?!=1||c.execute("DELETE FROM environments WHERE id=? AND metadata_json=?",params![eid,s(e,"metadata_raw")?])?!=1{return Err(stale())}Ok(())
}
fn fresh_pair(c:&Connection,x:&Value)->R<Value>{
 let aid=s(&x["parent"],"asset_id")?;let did=s(&x["parent"],"deployment_id")?;let eid=uid()?;let rid=uid()?;let now:String=c.query_row("SELECT datetime('now')",[],|r|r.get(0))?;
 let meta=json!({"source":FORM,"parent_asset_id":aid,"parent_deployment_id":did,"entrypoint_id":x["parent"]["entrypoint"]["entrypoint_id"],"scope":x["scope"],"directory_identity":x["layout"]["runtime_identity"],"layout":x["layout"],"explicit_user_confirmation":true,"runtime_verified":false,"launcher_runtime_selection_known":false,"interpreter_bound":false});
 let name=format!("{} · 随附 Java {}",s(&x["parent"],"name")?,s(&x["layout"]["release"]["fields"],"java_version")?);
 let e=json!({"id":eid,"name":name,"path":x["runtime_path"],"kind":"java","managed_by":"bundled","version":x["layout"]["release"]["fields"]["java_version"],"interpreter":null,"needs_rebuild":0,"metadata_raw":meta.to_string(),"created_at":now,"updated_at":now});
 let evidence=json!({"format":FORM,"parent_asset_id":aid,"parent_deployment_id":did,"entrypoint_id":x["parent"]["entrypoint"]["entrypoint_id"],"environment_id":eid,"parent_identity":{"volume_id":x["parent"]["volume_id"],"file_id":x["parent"]["file_id"]},"entry_identity":x["parent"]["entry_proof"]["identity"],"anchor_basis":x["parent"]["anchor_basis"],"scope":x["scope"],"runtime_identity":x["layout"]["runtime_identity"],"release_receipt":x["layout"]["release"]["file"],"basis":"explicit_user_confirmation","runtime_verified":false,"launcher_runtime_selection_known":false,"binding_intent_changed":false});
 let r=json!({"id":rid,"asset_id":aid,"env_id":eid,"raw":evidence.to_string(),"created_at":now});insert_env(c,&e)?;insert_rel(c,&r)?;Ok(json!({"environment":e,"relation":r}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请在预览后明确确认随附环境关系；不会启动或绑定实际解释器"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let x=plan(data,&t,p,true)?;if p["digest"]!=hash(&x){return Err(stale())}drop(t);drop(c);
 let backup=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let x=plan(data,&t,p,true)?;if p["digest"]!=hash(&x){return Err(stale())}
 let r=x["revision"].as_i64().ok_or_else(stale)?;let next=r.checked_add(1).ok_or_else(stale)?;
 if !t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![backup,r],|v|v.get::<_,bool>(0))?{return Err(stale())}
 let pair=if x["action"]=="attach"{fresh_pair(&t,&x)?}else{let pair=x["pair"].clone();remove_pair(&t,&pair)?;pair};let batch=uid()?;
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,r,next,json!({"operation":FORM,"action":x["action"],"pair":pair}).to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'java_runtime.adjust',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,backup,json!({"batch_id":batch,"relation_id":pair["relation"]["id"],"disk_mutation":false,"binding_intent_changed":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"relation_id":pair["relation"]["id"],"environment_id":pair["environment"]["id"],"runtime_verified":false,"launcher_runtime_selection_known":false,"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请明确确认撤销台账关系"))}
 let batch=tok(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;no_scan(&t)?;let revision=rev(&t)?;if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 let(after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if after!=revision||undone||v["operation"]!=FORM{return Err(stale())}
 let pair=&v["pair"];if v["action"]=="attach"{remove_pair(&t,pair)?}
 else if v["action"]=="detach"{
  let e=&pair["environment"];let rel=&pair["relation"];unreferenced(&t,s(e,"id")?,0)?;
  if environment_rows(&t)?.into_iter().any(|x|x["id"]==e["id"]||s(&x,"path").is_ok_and(|p|overlap(p,s(e,"path").unwrap_or("")))){return Err(stale())}
  if !t.query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE id=?)",[s(rel,"asset_id")?],|r|r.get::<_,bool>(0))?{return Err(stale())}
  insert_env(&t,e)?;insert_rel(&t,rel)?;
 }else{return Err(stale())}
 let next=revision.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;t.commit()?;
 Ok(json!({"undone_batch":batch,"global_revision":next,"disk_mutation":false}))
}
pub(crate) fn attach(c:&Connection,id:&str,a:&mut Value)->R<()>{
 let mut q=c.prepare("SELECT r.id,e.id,e.name,e.root_path,e.version,json_extract(r.evidence_json,'$.parent_deployment_id'),json_extract(e.metadata_json,'$.layout.optional_members') FROM asset_relations r JOIN environments e ON e.id=r.target_env_id WHERE r.source_asset_id=? AND r.relation_type='uses_env' AND e.env_type='java' AND e.managed_by='bundled' AND json_extract(r.evidence_json,'$.format')=? ORDER BY r.id LIMIT 101")?;
 let rows=q.query_map(params![id,FORM],|r|Ok(json!({"relation_id":r.get::<_,String>(0)?,"environment_id":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,"path":r.get::<_,String>(3)?,"version":r.get::<_,Option<String>>(4)?,"deployment_id":r.get::<_,Option<String>>(5)?,"optional_members":r.get::<_,Option<String>>(6)?.and_then(|raw|serde_json::from_str::<Value>(&raw).ok()).unwrap_or(json!([])),"historical":true,"runtime_verified":false,"launcher_runtime_selection_known":false})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 a["bundled_java_environments"]=json!(rows.iter().take(100).collect::<Vec<_>>());a["bundled_java_truncated"]=json!(rows.len()>100);Ok(())
}

/// Reverse lookup from one registered environment. Historical ledger only,
/// never scans or reads a launcher configuration, and never implies a
/// runtime binding or actual process usage.
pub fn environment(data:&Path,p:&Value)->R<Value>{
 keys(p,&["environment_id","include_local_labels"])?;if p["include_local_labels"]!=true{return Err(bad())}
 let id=tok(&p["environment_id"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;
 let env=t.query_row("SELECT name,root_path,version,CASE WHEN length(CAST(metadata_json AS BLOB))<=262144 THEN metadata_json END FROM environments WHERE id=? AND env_type='java' AND managed_by='bundled'",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?))).optional()?.ok_or_else(unknown)?;
 let m:Value=serde_json::from_str(&env.3.ok_or_else(unknown)?).map_err(|_|unknown())?;if m["source"]!=FORM{return Err(unknown())}
 let mut q=t.prepare("SELECT r.id,r.source_asset_id,a.display_name,a.archive_status,d.id,d.canonical_path,d.is_archived FROM asset_relations r JOIN assets a ON a.id=r.source_asset_id LEFT JOIN deployments d ON d.asset_id=a.id AND d.id=json_extract(r.evidence_json,'$.parent_deployment_id') WHERE r.target_env_id=?1 AND r.relation_type='uses_env' AND r.created_by='user' AND r.link_mechanism='explicit' AND json_extract(r.evidence_json,'$.format')=?2 AND json_extract(r.evidence_json,'$.environment_id')=?1 ORDER BY r.id LIMIT 17")?;
 let mut rows=q.query_map(params![id,FORM],|r|Ok(json!({"relation_id":r.get::<_,String>(0)?,"asset_id":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,"archive_status":r.get::<_,String>(3)?,"deployment_id":r.get::<_,Option<String>>(4)?,"deployment_path":r.get::<_,Option<String>>(5)?,"deployment_archived":r.get::<_,Option<bool>>(6)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>16{return Err(unknown())}
 for x in &mut rows{if x["asset_id"]!=m["parent_asset_id"]||x["deployment_id"]!=m["parent_deployment_id"]{x["state"]=json!("historical_unknown")}else{x["state"]=json!("historical_confirmed")}}
 Ok(json!({"environment_id":id,"name":env.0,"path":env.1,"version":env.2,"parents":rows,"runtime_verified":false,"launcher_runtime_selection_known":false,"binding_intent_changed":false,"historical":true}))
}

// V121 opt-in read-only field probe, separate from scanned V92 evidence
// and all registration methods. No durable config receipt is created.
pub fn config_probe(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","proposal_id","launcher_path","expected_revision","include_local_labels","confirm_read_runtime_field"])?;
 if p["include_local_labels"]!=true||p["confirm_read_runtime_field"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","仅在你明确选择配置并要求读取运行时声明后核对"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let revision=rev(&t)?;
 if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 let sc=scope(data,&t,p)?;let id=s(p,"proposal_id")?;
 let rows=sc.proof["items"].as_array().ok_or_else(unknown)?.iter().filter(|row|proposal(&sc,row)==id).collect::<Vec<_>>();
 let [row]=rows.as_slice()else{return Err(stale())};
 let selected=s(p,"launcher_path")?;
 if !rel(selected)||selected=="."{return Err(bad())}
 let candidates=row["launchers"].as_array().filter(|v|(1..=8).contains(&v.len())).ok_or_else(unknown)?.iter().filter(|x|x["entry"]["path"]==selected).collect::<Vec<_>>();
 let [launcher]=candidates.as_slice()else{return Err(bad())};
 let mut b=Budget::new();recheck(&sc,row,&mut b)?;
 let ds=row["directories"].as_array().filter(|d|d.len()==6).ok_or_else(unknown)?;
 let mut out=pandian_scanner::jpackage_runtime::inspect_config_declaration(Path::new(&sc.root),&sc.proof["root_identity"],s(row,"image_root")?,&ds[2],&ds[1],&launcher["entry"],&launcher["configuration_metadata"]).unwrap_or_else(||json!({"state":"unknown_unreadable","configuration_contents_read":null,"runtime_verified":false,"launcher_runtime_selection_known":false,"raw_config_retained":false,"other_config_values_retained":false}));
 recheck(&sc,row,&mut b)?;
 // This describes the selected current file's static declaration, never
 // that the launcher is authentic, which config it actually loaded, or
 // that the private Java succeeded in running.
 out["proposal_id"]=json!(id);out["launcher_path"]=json!(absolute(&sc.root,selected)?);out["configuration_path"]=json!(absolute(&sc.root,s(&launcher["configuration_metadata"],"path")?)?);
 out["static_referenced_runtime"]=if out["state"]=="explicit_same_image"{json!(absolute(&sc.root,s(row,"runtime")?)?)}else{Value::Null};
 out["basis"]=json!("explicit_current_local_configuration_probe_v121");out["actual_launcher_authenticated"]=json!(false);out["automatic_registration"]=json!(false);out["disk_mutation"]=json!(false);out["catalog_mutation"]=json!(false);out["revision"]=json!(revision);
 Ok(out)
}

//! R10: bounded local Git observations and explicitly chosen project grouping.
//! Never invokes Git, reads external config, fetches, executes, or modifies worktrees.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX:usize=64;
fn bad()->CoreError{err("ERR_VALIDATION","Git工作区登记范围或参数无效")}
fn stale()->CoreError{err("ERR_STALE_REVISION","工作区、范围或台账发生变化，请重新完整扫描及预览")}
fn uid()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn rel(p:&str)->bool{pandian_native_catalog_bridge::relation_evidence::relation_path(p)&&p.len()<=2048}
fn ident(v:&Value,volume:&str)->bool{v["volume_id"]==volume&&v["file_id"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)}
fn token(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))).ok_or_else(bad)}
fn keys(p:&Value,k:&[&str])->R<()>{if p.as_object().is_none_or(|v|v.len()!=k.len()||v.keys().any(|k2|!k.contains(&k2.as_str()))){Err(bad())}else{Ok(())}}
fn abs(root:&str,p:&str)->String{(if p=="."{Path::new(root).to_path_buf()}else{Path::new(root).join(p)}).to_string_lossy().replace('\\',"/")}
fn pathkey(p:&str)->String{if cfg!(windows){p.replace('\\',"/").to_lowercase()}else{p.into()}}
fn name(path:&str)->String{Path::new(path).file_name().and_then(|s|s.to_str()).unwrap_or("Git 项目").to_owned()}
pub(crate) fn projection(snapshot:&Value,volume:&str,depth:u8)->Value{
 let mut out=json!({"version":1,"state":"unavailable","items":[],"root_identity":null,"depth":depth});
 if snapshot["run"]["status"]!="completed"{return out}
 let Some(obs)=snapshot["observations"].as_array()else{return out};let Some(cov)=snapshot["coverage"].as_array()else{return out};
 // The Git object-store boundary is an intentional non-traversal policy;
 // only explicit bounded Git reads above supply metadata. Other gaps remain unknown.
 if !cov.iter().all(|r|r["status"]=="completed"||(r["status"]=="excluded"&&r["reason"]=="git_objects_not_traversed")){return out}
 let covered=pandian_native_catalog_bridge::relation_evidence::Coverage::new(cov);
 let Some(anchor)=obs.iter().find(|o|o["path"]==".").map(|o|o["identity"].clone()).filter(|v|ident(v,volume))else{return out};
 out["root_identity"]=anchor;let mut rows=Vec::new();let mut withheld=0usize;
 for o in obs.iter().filter(|o|o["signals"].as_array().is_some_and(|v|v.contains(&json!("git_repo")))){
  let g=&o["details"]["git"];let m=&g["ledger"];let Some(path)=o["path"].as_str().filter(|p|rel(p)&&covered.contains(p))else{withheld+=1;continue};
  let (Some(common),Some(local))=(m["common_relative"].as_str().filter(|p|rel(p)),m["local_relative"].as_str().filter(|p|rel(p)))else{withheld+=1;continue};
  if rows.len()>=MAX||!ident(&o["identity"],volume)||!ident(&m["common_identity"],volume)||!ident(&m["local_identity"],volume){withheld+=1;continue}
  let wt=g["kind"]=="in_root_worktree_metadata";let owner=o["references"].as_array().into_iter().flatten().find(|e|e["relation"]=="worktree_of").and_then(|e|e["target"].as_str()).filter(|p|rel(p));
  if wt!=owner.is_some()||wt&&common==local||!wt&&(common!=local||m["common_identity"]!=m["local_identity"])||m["head_commit"].as_str().is_none_or(|v|!matches!(v.len(),40|64)||!v.bytes().all(|c|c.is_ascii_hexdigit())){withheld+=1;continue}
  let dirty=if g["dirty"].is_boolean(){g["dirty"].clone()}else{json!("unknown")};
  rows.push(json!({"path":path,"identity":o["identity"],"common_relative":common,"local_relative":local,"common_identity":m["common_identity"],"local_identity":m["local_identity"],"branch":g["branch"],"dirty":dirty,"status_basis":g["status_basis"],"head_commit":m["head_commit"],"remote_url":m["remote_url"],"is_worktree":wt,"owner":owner,"upstream":"unknown"}))
 }
 rows.sort_by_key(|r|r["path"].as_str().unwrap_or("").to_owned());
 if rows.iter().any(|w|w["is_worktree"]==true&&!rows.iter().any(|r|r["path"]==w["owner"]&&r["is_worktree"]==false&&r["common_relative"]==w["common_relative"]&&r["common_identity"]==w["common_identity"])){withheld+=1}
 out["state"]=json!(if withheld==0{"complete"}else{"partial"});out["withheld"]=json!(withheld);out["items"]=json!(rows);out
}
struct Ctx{rid:String,sid:String,root:String,volume:String,rev:i64,proof:Value,available:bool}
fn context(c:&Connection,p:&Value)->R<Ctx>{
 let rid=token(&p["root_id"])?;let sid=token(&p["session_id"])?;
 let (root,volume,enabled,baseline,depth,ex):(String,Option<String>,bool,Option<String>,u8,String)=c.query_row("SELECT path,volume_id,is_enabled,last_baseline_scan_id,max_depth,exclude_patterns_json FROM scan_roots WHERE id=?",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(bad)?;
 let (status,raw):(String,Option<String>)=c.query_row("SELECT s.status,CASE WHEN length(CAST(json_extract(s.summary_json,'$.git_evidence_v69') AS BLOB))<=262144 THEN json_extract(s.summary_json,'$.git_evidence_v69') END FROM scan_sessions s WHERE s.id=?1 AND EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?2)",params![sid,rid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(bad)?;
 let proof=match raw{Some(v)=>serde_json::from_str(&v).map_err(|_|bad())?,None=>Value::Null};let volume=volume.unwrap_or_default();
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=s.id AND root_id=?) ORDER BY s.rowid DESC LIMIT 1",[rid],|r|r.get(0)).optional()?;
 let rev=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 let active:i64=c.query_row("SELECT count(*) FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling')",[],|r|r.get(0))?;
 let rules:i64=c.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get(0))?;
 let available=enabled&&active==0&&rules==0&&Path::new(&root).is_absolute()&&baseline.as_deref()==Some(sid)&&latest.as_deref()==Some(sid)&&status=="completed"&&proof["version"]==1&&proof["state"]=="complete"&&proof["depth"]==depth&&ident(&proof["root_identity"],&volume)&&serde_json::from_str::<Vec<String>>(&ex).is_ok_and(|v|v.is_empty());
 Ok(Ctx{rid:rid.into(),sid:sid.into(),root,volume,rev,proof,available})
}
fn rows(ctx:&Ctx)->R<&[Value]>{if ctx.proof.is_null(){return Ok(&[])}ctx.proof["items"].as_array().filter(|r|r.len()<=MAX).map(|r|r.as_slice()).ok_or_else(bad)}
fn detail(ctx:&Ctx,row:&Value)->Value{json!({"source":"explicit_git_workspace_v69","root_id":ctx.rid,"session_id":ctx.sid,"root_identity":ctx.proof["root_identity"],"relative_path":row["path"],"identity":row["identity"],"common_identity":row["common_identity"],"local_identity":row["local_identity"],"local_relative":row["local_relative"],"owner_relative":row["owner"],"dirty":row["dirty"],"status_basis":row["status_basis"],"remote_verified_online":false,"may_have_local_only_work":true})}
#[derive(Clone)]struct Bound{asset:String,deployment:String,repo:String,old:Value}
fn bound(c:&Connection,ctx:&Ctx,row:&Value)->R<Option<Bound>>{
 let path=row["path"].as_str().filter(|p|rel(p)).ok_or_else(bad)?;let canonical=abs(&ctx.root,path);let fid=row["identity"]["file_id"].as_str().ok_or_else(bad)?;
 let mut q=c.prepare("SELECT d.id,d.asset_id,d.canonical_path,d.volume_id,d.root_dir_file_id,g.id,g.common_git_dir,g.is_worktree,g.current_branch,g.head_commit,g.remote_url,g.sync_state,g.has_local_only_work,g.local_work_detail_json,g.last_fetched_at FROM deployments d LEFT JOIN git_repos g ON g.deployment_id=d.id WHERE d.canonical_path=?1 OR (d.volume_id=?2 AND d.root_dir_file_id=?3) LIMIT 2")?;
 let v=q.query_map(params![canonical,ctx.volume,fid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,Option<String>>(6)?,r.get::<_,Option<bool>>(7)?,r.get::<_,Option<String>>(8)?,r.get::<_,Option<String>>(9)?,r.get::<_,Option<String>>(10)?,r.get::<_,Option<String>>(11)?,r.get::<_,Option<bool>>(12)?,r.get::<_,Option<String>>(13)?,r.get::<_,Option<String>>(14)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if v.is_empty(){
 let mut q=c.prepare("SELECT canonical_path FROM deployments WHERE canonical_path IS NOT NULL LIMIT 4097")?;
 let known=q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if known.len()>4096||known.iter().any(|p|pathkey(p)==pathkey(&canonical)){return Err(stale())}
 return Ok(None)
}
 let [(did,aid,Some(cp),Some(vol),Some(file),Some(repo),Some(common),Some(wt),branch,head,remote,Some(sync),Some(work),Some(raw),fetched)]=v.as_slice()else{return Err(stale())};
 let meta:Value=serde_json::from_str(raw).map_err(|_|stale())?;
 if cp!=&canonical||vol!=&ctx.volume||file!=fid||meta["source"]!="explicit_git_workspace_v69"||meta["identity"]!=row["identity"]||meta["common_identity"]!=row["common_identity"]||meta["local_identity"]!=row["local_identity"]||meta["root_id"]!=ctx.rid||meta["root_identity"]!=ctx.proof["root_identity"]||meta["owner_relative"]!=row["owner"]||meta["local_relative"]!=row["local_relative"]||common!=&abs(&ctx.root,row["common_relative"].as_str().ok_or_else(bad)?)||json!(wt)!=row["is_worktree"]||sync!="unknown"||fetched.is_some(){return Err(stale())}
 Ok(Some(Bound{asset:aid.clone(),deployment:did.clone(),repo:repo.clone(),old:json!({"branch":branch,"head":head,"remote":remote,"dirty":meta["dirty"],"status_basis":meta["status_basis"],"detail":meta,"has_local_only_work":work})}))
}
fn same(b:&Bound,r:&Value)->bool{b.old["branch"]==r["branch"]&&b.old["head"]==r["head_commit"]&&b.old["remote"]==r["remote_url"]&&b.old["dirty"]==r["dirty"]&&b.old["status_basis"]==r["status_basis"]}
pub fn scope(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","include_local_labels"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;let ctx=context(&t,p)?;let labels=p["include_local_labels"]==true&&Path::new(&ctx.root).is_absolute();let mut items=Vec::new();let mut state=BTreeSet::new();
 for row in rows(&ctx)?{let b=bound(&t,&ctx,row);let (s,aid,did)=match b{Ok(None)=>("unregistered",None,None),Ok(Some(b))=>(if same(&b,row){"registered"}else{"changed"},Some(b.asset),Some(b.deployment)),Err(_)=>("conflict",None,None)};state.insert(s);
   items.push(json!({"status":if ctx.available{s}else{"historical"},"display_name":if labels{row["path"].as_str().map(|p|name(&abs(&ctx.root,p)))}else{None},"path":if labels{row["path"].clone()}else{Value::Null},"branch":if labels{row["branch"].clone()}else{Value::Null},"remote_url":if labels{row["remote_url"].clone()}else{Value::Null},"dirty":row["dirty"],"is_worktree":row["is_worktree"],"owner":if labels{row["owner"].clone()}else{Value::Null},"asset_id":aid,"deployment_id":did,"sync_state":"unknown"}));}
 let mut q=t.prepare("SELECT d.id,d.label,g.current_branch,g.local_work_detail_json FROM git_repos g JOIN deployments d ON d.id=g.deployment_id WHERE json_extract(g.local_work_detail_json,'$.source')='explicit_git_workspace_v69' AND json_extract(g.local_work_detail_json,'$.root_id')=?")?;
 let history=q.query_map([&ctx.rid],|r|Ok(json!({"deployment_id":r.get::<_,String>(0)?,"label":if labels{r.get::<_,Option<String>>(1)?}else{None},"branch":if labels{r.get::<_,Option<String>>(2)?}else{None},"status":"historical_unknown"})))?.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|r|!ctx.available||!items.iter().any(|v|v["deployment_id"]==r["deployment_id"])).collect::<Vec<_>>();
 Ok(json!({"revision":ctx.rev,"items":items,"can_register":ctx.available&&state==BTreeSet::from(["unregistered"]),"can_refresh":ctx.available&&state.contains("changed")&&state.iter().all(|v|matches!(*v,"registered"|"changed")),"historical":history,"network_used":false,"upstream":"unknown"}))
}
pub(crate) fn safe_remote(v:Option<String>)->Option<String>{v.filter(|s|s.strip_prefix("https://").is_some_and(|r|!r.is_empty()&&r.len()<=512&&r.contains('/')&&!r.contains(['@','?','#','\\','"'])&&!r.chars().any(|c|c.is_control()||c.is_whitespace())))}
pub fn inspect(data:&Path,p:&Value)->R<Value>{
 if p.as_object().is_none_or(|m|m.keys().any(|k|k!="deployment_id")){return Err(bad())}
 let id=p["deployment_id"].as_str();let c=connection(data,false)?;let mut q=c.prepare("SELECT g.deployment_id,d.asset_id,g.common_git_dir,g.is_worktree,g.current_branch,g.head_commit,g.remote_url,g.sync_state,g.has_local_only_work,g.local_work_detail_json FROM git_repos g JOIN deployments d ON d.id=g.deployment_id WHERE (?1 IS NULL OR d.id=?1) ORDER BY d.id LIMIT 257")?;
 let results=q.query_map([id],|r|{let raw:String=r.get(9)?;let d:Value=serde_json::from_str(&raw).unwrap_or(Value::Null);Ok(json!({"deployment_id":r.get::<_,String>(0)?,"asset_id":r.get::<_,String>(1)?,"common_git_dir":r.get::<_,String>(2)?,"is_worktree":r.get::<_,bool>(3)?,"branch":r.get::<_,Option<String>>(4)?,"head_commit":r.get::<_,Option<String>>(5)?,"remote_url":safe_remote(r.get::<_,Option<String>>(6)?),"sync_state":r.get::<_,String>(7)?,"has_local_only_work":r.get::<_,bool>(8)?,"dirty":d["dirty"],"status_basis":d["status_basis"],"observation_session":d["session_id"],"historical_observation_not_live":true}))})?.collect::<rusqlite::Result<Vec<_>>>()?;
 if results.len()>256{return Err(bad())}Ok(json!({"items":results,"network_used":false,"runtime_verified":false}))
}
fn fresh(data:&Path,ctx:&Ctx)->R<()>{
 if !ctx.available{return Err(stale())}
 // Explicit user Git registration/refresh only. A bounded read-only re-observation
 // of this same configured root; no task/new baseline, no external providers.
 let o=crate::discovery::observe_root(data,&json!({"root_id":ctx.rid,"confirm":true}),None,crate::scan_jobs::FsBudget{requested_entries:4096,effective_entries:4096,max_ms:5000,batch_clamped:false})?;
 if o.status!="completed"||o.revision!=ctx.rev||projection(&o.snapshot,&o.volume,o.depth)!=ctx.proof{return Err(stale())}
 Ok(())
}
#[derive(Clone)]struct Plan{ctx_rev:i64,action:String,grouping:bool,groups:Vec<Vec<Value>>,old:Vec<Bound>,candidate_ids:Vec<String>,digest:String}
fn plan(c:&Connection,ctx:&Ctx,p:&Value)->R<Plan>{
 if !ctx.available||p["expected_revision"].as_i64()!=Some(ctx.rev){return Err(stale())}let action=p["action"].as_str().filter(|v|matches!(*v,"register"|"refresh")).ok_or_else(bad)?;let grouping=p["merge_same_origin"].as_bool().ok_or_else(bad)?;
 let items=rows(ctx)?;if items.is_empty(){return Err(bad())}
 let mut grouped:BTreeMap<String,Vec<Value>>=BTreeMap::new();let mut old=Vec::new();let mut cids=Vec::new();
 for row in items{
   let path=row["path"].as_str().ok_or_else(bad)?;
   match action{
    "register"=>{
     if bound(c,ctx,row)?.is_some(){return Err(stale())}
     let mut st=c.prepare("SELECT id,proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND review_state='unreviewed' AND tier='auto_recommended' AND change_type='new' AND json_extract(proposed_asset_json,'$.path')=? LIMIT 2")?;
     let q=st.query_map(params![ctx.sid,path],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
     let [(cid,raw)]=q.as_slice()else{return Err(stale())};let candidate:Value=serde_json::from_str(raw).map_err(|_|bad())?;
     if candidate["kind"]!="project"||candidate["identity"]!=row["identity"]||!candidate["owner"].is_null(){return Err(stale())}
     cids.push(cid.clone());let key=if row["is_worktree"]==true{row["owner"].as_str().ok_or_else(bad)?}else{path};
     let leader=items.iter().find(|r|r["path"]==key&&r["is_worktree"]==false).ok_or_else(bad)?;
     let key=if grouping{leader["remote_url"].as_str().map(|url|format!("confirmed-origin:{url}")).unwrap_or_else(||format!("checkout:{key}"))}else{format!("checkout:{key}")};
     grouped.entry(key).or_default().push(row.clone())
    },
    "refresh"=>{if grouping{return Err(bad())}old.push(bound(c,ctx,row)?.ok_or_else(stale)?);grouped.insert(path.into(),vec![row.clone()]);},
    _=>return Err(bad())
   }
 }
 if action=="refresh"&&old.iter().zip(items).all(|(old,row)|same(old,row)){return Err(err("ERR_VALIDATION","本轮已登记的Git状态没有变化"))}
 let groups:Vec<_>=grouped.into_values().collect();let d=hash(&json!(["git_ledger_v69",ctx.rev,ctx.rid,ctx.sid,ctx.proof,action,grouping,cids,old.iter().map(|b|json!([b.asset,b.deployment,b.repo,b.old])).collect::<Vec<_>>()]));
 Ok(Plan{ctx_rev:ctx.rev,action:action.into(),grouping,groups,old,candidate_ids:cids,digest:d})
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","action","merge_same_origin","expected_revision"])?;let c=connection(data,false)?;let ctx=context(&c,p)?;let plan=plan(&c,&ctx,p)?;drop(c);fresh(data,&ctx)?;
 Ok(json!({"digest":plan.digest,"expected_revision":plan.ctx_rev,"new_assets":if plan.action=="register"{plan.groups.len()}else{0},"deployment_count":plan.groups.iter().map(Vec::len).sum::<usize>(),"groups":plan.groups.iter().map(|g|g.iter().map(|r|json!({"path":r["path"],"branch":r["branch"],"is_worktree":r["is_worktree"],"dirty":r["dirty"]})).collect::<Vec<_>>()).collect::<Vec<_>>(),"network_used":false,"disk_mutation":false}))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 keys(p,&["root_id","session_id","action","merge_same_origin","expected_revision","digest","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","用户须明确确认Git项目与部署的登记或状态刷新"))}
 let c=connection(data,false)?;let ctx=context(&c,p)?;let pre=plan(&c,&ctx,p)?;if p["digest"]!=pre.digest{return Err(stale())}drop(c);
 let restore=catalog_snapshot(data,true)?;fresh(data,&ctx)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let ctx=context(&t,p)?;let current=plan(&t,&ctx,p)?;if p["digest"]!=current.digest{return Err(stale())}
 let restore_ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,ctx.rev],|r|r.get(0))?;if !restore_ok{return Err(stale())}
 for row in rows(&ctx)?{for (relative,key) in [("path","identity"),("common_relative","common_identity"),("local_relative","local_identity")]{let full=abs(&ctx.root,row[relative].as_str().ok_or_else(bad)?);if pandian_scanner::observe_item_identity(Path::new(&full)).as_ref()!=Some(&row[key]){return Err(stale())}}}
 let batch=uid()?;let next=ctx.rev.checked_add(1).ok_or_else(bad)?;let mut assets=Vec::new();let mut changed=Vec::new();let mut undo=Vec::new();
 if current.action=="register"{
   for group in &current.groups{let aid=uid()?;let rep=group.iter().find(|r|r["is_worktree"]==false).ok_or_else(bad)?;let label=name(&abs(&ctx.root,rep["path"].as_str().ok_or_else(bad)?));
     t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,'project',datetime('now'),datetime('now'))",params![aid,format!("git-{aid}"),label])?;
     for row in group{let did=uid()?;let gid=uid()?;let path=row["path"].as_str().ok_or_else(bad)?;let full=abs(&ctx.root,path);let common=abs(&ctx.root,row["common_relative"].as_str().ok_or_else(bad)?);let label=name(&full);let details=detail(&ctx,row);
       t.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,volume_id,root_dir_file_id,delivery_form,source_origin_json,last_seen_scan_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'dev_repo',?,?,datetime('now'),datetime('now'))",params![did,aid,label,full,full,ctx.volume,row["identity"]["file_id"].as_str(),json!({"source":"explicit_git_workspace_v69","session":ctx.sid,"user_grouped_origin":current.grouping}).to_string(),ctx.sid])?;
       t.execute("INSERT INTO git_repos(id,deployment_id,common_git_dir,is_worktree,current_branch,head_commit,remote_url,sync_state,has_local_only_work,local_work_detail_json) VALUES(?,?,?,?,?,?,?,'unknown',?,?)",params![gid,did,common,row["is_worktree"].as_bool(),row["branch"].as_str(),row["head_commit"].as_str(),row["remote_url"].as_str(),true,details.to_string()])?;
       let (cid,raw):(String,String)=t.query_row("SELECT id,proposed_asset_json FROM discovery_candidates WHERE scan_id=? AND review_state='unreviewed' AND json_extract(proposed_asset_json,'$.path')=?",params![ctx.sid,path],|r|Ok((r.get(0)?,r.get(1)?)))?;if !current.candidate_ids.contains(&cid){return Err(stale())}
       let candidate:Value=serde_json::from_str(&raw).map_err(|_|bad())?;
       for ep in candidate["entries"].as_array().into_iter().flatten().take(64){
          let Some(r)=ep["path"].as_str().filter(|p|rel(p))else{continue};let entry=abs(&ctx.root,r);let entrypath=Path::new(&entry);
          if !entrypath.starts_with(Path::new(&full))||!entrypath.is_file(){continue}
          let Some(id)=pandian_scanner::observe_item_identity(entrypath).filter(|v|ident(v,&ctx.volume))else{continue};
          let ext=entrypath.extension().and_then(|v|v.to_str()).unwrap_or("").to_ascii_lowercase();
          let kind=match ext.as_str(){"exe"|"com"=>"executable","py"|"js"|"sh"|"cmd"|"bat"|"ps1"=>"script",_=>continue};
          let Some(role)=ep["role"].as_str().filter(|s|matches!(*s,"primary"|"secondary"|"api"|"cli"|"train"|"maintenance"|"uninstall"|"installer"|"doc"))else{continue};
          t.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,is_preferred,target_file_id,created_at,updated_at) VALUES(?,?,?,?,?,?,1,0,?,datetime('now'),datetime('now'))",params![uid()?,did,name(&entry),role,kind,entry,id["file_id"].as_str()])?;
       }

       if t.execute("UPDATE discovery_candidates SET review_state='accepted',target_asset_id=? WHERE id=? AND review_state='unreviewed' AND target_asset_id IS NULL",params![aid,cid])?!=1{return Err(stale())}
       changed.push(json!({"candidate_id":cid,"asset_id":aid}));}
     assets.push(aid);
   }
 }else{
   for (row,b) in rows(&ctx)?.iter().zip(&current.old){let details=detail(&ctx,row);if t.execute("UPDATE git_repos SET current_branch=?,head_commit=?,remote_url=?,has_local_only_work=1,local_work_detail_json=? WHERE id=? AND deployment_id=? AND sync_state='unknown' AND last_fetched_at IS NULL",params![row["branch"].as_str(),row["head_commit"].as_str(),row["remote_url"].as_str(),details.to_string(),b.repo,b.deployment])?!=1{return Err(stale())}
      undo.push(json!({"repo_id":b.repo,"old":b.old,"after":details}));}
 }
 let payload=json!({"operation":"git_workspace_v69","action":current.action,"assets":assets,"changes":changed,"refresh_undo":undo});
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,ctx.rev,next,payload.to_string()])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'git.workspace_confirm',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"action":current.action,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"global_revision":next,"new_assets":assets.len(),"deployment_count":current.groups.iter().map(Vec::len).sum::<usize>(),"disk_mutation":false,"restore_point_id":restore}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认仅撤销Git台账记录"))}
 let id=token(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let r:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;if p["expected_revision"].as_i64()!=Some(r){return Err(stale())}
 let (after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;if v["operation"]!="git_workspace_v69"||undone||after!=r{return Err(stale())}
 if v["action"]=="register"{
  for a in v["changes"].as_array().ok_or_else(stale)?{if t.execute("UPDATE discovery_candidates SET review_state='unreviewed',target_asset_id=NULL WHERE id=? AND target_asset_id=? AND review_state='accepted'",params![token(&a["candidate_id"])?,token(&a["asset_id"])?])?!=1{return Err(stale())}}
  for a in v["assets"].as_array().ok_or_else(stale)?{let id=token(a)?;if t.execute("DELETE FROM assets WHERE id=? AND revision=1",[id])?!=1{return Err(stale())}}
 }else if v["action"]=="refresh"{
  for a in v["refresh_undo"].as_array().ok_or_else(stale)?{let o=&a["old"];if t.execute("UPDATE git_repos SET current_branch=?,head_commit=?,remote_url=?,has_local_only_work=?,local_work_detail_json=? WHERE id=? AND local_work_detail_json=? AND sync_state='unknown'",params![o["branch"].as_str(),o["head"].as_str(),o["remote"].as_str(),o["has_local_only_work"].as_bool(),o["detail"].to_string(),token(&a["repo_id"])?,a["after"].to_string()])?!=1{return Err(stale())}}
 }else{return Err(stale())}
 let next=r.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[id])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[next])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":id,"git_workspace":true,"disk_mutation":false}).to_string()])?;t.commit()?;Ok(json!({"global_revision":next,"undone_batch":id,"disk_mutation":false}))
}

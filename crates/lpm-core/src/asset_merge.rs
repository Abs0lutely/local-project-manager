//! REQ-LIB-05: limited explicit merge of two already registered same-kind
//! assets; no filesystem mutation or automatic grouping. Complex relations
//! and incompatible metadata are deliberately withheld.
use super::*;
use std::collections::BTreeSet;
use rusqlite::types::ValueRef;
const FORMAT:&str="explicit_asset_merge_v119";
const TOKEN_OP:&str="merge_assets";
fn token_hash(token:&str)->String{format!("{:x}",Sha256::digest(token.as_bytes()))}
fn bad(msg:&str)->CoreError{err("ERR_VALIDATION",msg)}
fn stale()->CoreError{err("ERR_STALE_REVISION","项目、文件身份或台账已变化；原记录保留，请刷新")}
fn blocked(msg:&str)->CoreError{err("ERR_DEPENDENCY_CONFLICT",msg)}
fn uid()->R<String>{let mut b=[0u8;32];getrandom::getrandom(&mut b).map_err(|_|stale())?;Ok(b.iter().map(|x|format!("{x:02x}")).collect())}
fn hash(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn text(v:&Value)->R<&str>{v.as_str().filter(|s|!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)).ok_or_else(||bad("无效条目标识"))}
fn key(v:&Value)->R<&str>{text(v).and_then(|s|if s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b)){Ok(s)}else{Err(bad("无效条目标识"))})}
fn catalog_identity(data:&Path)->R<Value>{pandian_scanner::observe_regular_identity(&data.join("catalog.sqlite3")).ok_or_else(stale)}
fn revision(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn norm(s:&str)->String{if cfg!(windows){s.replace('\\',"/").to_lowercase()}else{s.to_owned()}}
fn inside(a:&str,b:&str)->bool{let(a,b)=(norm(a),norm(b));a==b||a.strip_prefix(b.trim_end_matches('/')).is_some_and(|x|x.starts_with('/'))}
fn overlaps(a:&str,b:&str)->bool{inside(a,b)||inside(b,a)}
fn rows(c:&Connection,query:&str,a:&str,b:&str,limit:usize)->R<Vec<Value>>{
 let mut s=c.prepare(query)?;let names=s.column_names().iter().map(|x|x.to_string()).collect::<Vec<_>>();let mut it=s.query(params![a,b])?;let mut out=vec![];let mut bytes=0usize;
 while let Some(r)=it.next()?{if out.len()>=limit{return Err(blocked("关系记录超出安全核验预算"))}
  let mut o=serde_json::Map::new();for(i,name)in names.iter().enumerate(){let v=match r.get_ref(i)?{ValueRef::Null=>Value::Null,ValueRef::Integer(x)=>json!(x),ValueRef::Real(x)=>json!(x),ValueRef::Text(x)=>json!(std::str::from_utf8(x).map_err(|_|stale())?),ValueRef::Blob(_)=>return Err(blocked("不支持的关联记录内容"))};o.insert(name.clone(),v);}
  let v=Value::Object(o);bytes+=v.to_string().len();if bytes>4*1024*1024{return Err(blocked("详情证据超出安全核验预算"))}out.push(v)
 }Ok(out)
}
fn capture(c:&Connection,a:&str,b:&str)->R<Value>{
 Ok(json!({"assets":rows(c,"SELECT * FROM assets WHERE id IN (?1,?2) ORDER BY id",a,b,2)?,
 "deployments":rows(c,"SELECT * FROM deployments WHERE asset_id IN (?1,?2) ORDER BY id",a,b,32)?,
 "entries":rows(c,"SELECT e.* FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id IN (?1,?2) ORDER BY e.id",a,b,128)?,
 "candidates":rows(c,"SELECT * FROM discovery_candidates WHERE target_asset_id IN (?1,?2) ORDER BY id",a,b,256)?}))
}
fn list<'a>(v:&'a Value,k:&str)->R<&'a Vec<Value>>{v[k].as_array().ok_or_else(stale)}
fn asset<'a>(state:&'a Value,id:&str)->R<&'a Value>{list(state,"assets")?.iter().find(|v|v["id"]==id).ok_or_else(stale)}
fn guard_refs(c:&Connection,a:&str,b:&str,state:&Value)->R<()>{
 // Reject every known asset-level dependency or knowledge link; deployment
 // IDs are retained, but do not reassign their semantic context speculatively.
 let queries=[
 ("SELECT EXISTS(SELECT 1 FROM asset_relations WHERE source_asset_id IN (?1,?2) OR target_asset_id IN (?1,?2))","已有主从/依赖关系，需要单独处理"),
 ("SELECT EXISTS(SELECT 1 FROM quarantine_records WHERE asset_id IN (?1,?2))","存在隔离记录，暂不合并"),
 ("SELECT EXISTS(SELECT 1 FROM kb_documents WHERE asset_id IN (?1,?2) OR deployment_id IN (SELECT id FROM deployments WHERE asset_id IN (?1,?2)) OR entrypoint_id IN (SELECT e.id FROM entrypoints e JOIN deployments d ON e.deployment_id=d.id WHERE d.asset_id IN (?1,?2)))","已有知识文档，需要先决定归属"),
 ("SELECT EXISTS(SELECT 1 FROM git_repos WHERE deployment_id IN (SELECT id FROM deployments WHERE asset_id IN (?1,?2)))","Git工作副本需要专用流程"),
 ("SELECT EXISTS(SELECT 1 FROM update_channels WHERE deployment_id IN (SELECT id FROM deployments WHERE asset_id IN (?1,?2)))","存在更新渠道，需要单独核对"),
 ("SELECT EXISTS(SELECT 1 FROM archive_package_details WHERE linked_deployment_id IN (SELECT id FROM deployments WHERE asset_id IN (?1,?2)))","存在已关联恢复包，需要单独核对"),
 ("SELECT EXISTS(SELECT 1 FROM launch_group_steps g JOIN entrypoints e ON e.id=g.entrypoint_id JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id IN (?1,?2))","已配置组合启动，需要保留其语义"),
 ("SELECT EXISTS(SELECT 1 FROM runtime_instances i JOIN entrypoints e ON e.id=i.entrypoint_id JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id IN (?1,?2) AND i.status NOT IN ('exited','failed'))","存在未结束的运行实例")
 ];
 for (q,msg)in queries{if c.query_row(q,params![a,b],|r|r.get::<_,bool>(0))?{return Err(blocked(msg))}}
 // Workflows and saved views may contain non-FK JSON references. Refuse
 // unknown or oversized content rather than leaving a dangling old asset.
 let ids=list(state,"assets")?.iter().chain(list(state,"deployments")?).chain(list(state,"entries")?).map(|v|key(&v["id"])).collect::<R<Vec<_>>>()?;
 for sql in ["SELECT steps_json FROM kb_workflows LIMIT 1025","SELECT filter_json FROM saved_views LIMIT 1025","SELECT layout_json FROM saved_views LIMIT 1025"]{
  let mut q=c.prepare(sql)?;let mut it=q.query([])?;let(mut count,mut bytes)=(0usize,0usize);
  while let Some(r)=it.next()?{count+=1;let raw:String=r.get(0)?;bytes+=raw.len();if count>1024||bytes>2*1024*1024{return Err(blocked("工作流/视图引用核验预算不足"))}
   let parsed:Value=serde_json::from_str(&raw).map_err(|_|blocked("工作流/视图引用不可核实"))?;let normalized=parsed.to_string();if ids.iter().any(|id|raw.contains(id)||normalized.contains(id)){return Err(blocked("工作流或保存视图引用该条目，须先单独核对"))}
  }
 }
 // Override checks include physical IDs and paths. All other rules remain untouched.
 let pins=c.prepare("SELECT scope_type,scope_value,payload_json FROM user_overrides LIMIT 4097")?.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if pins.len()>4096{return Err(blocked("人工锁预算不足"))}
 let endpoints=list(state,"deployments")?.iter().map(|r|(r["volume_id"].as_str(),r["root_dir_file_id"].as_str(),r["canonical_path"].as_str())).chain(list(state,"entries")?.iter().map(|r|{let vol=list(state,"deployments").ok().and_then(|ds|ds.iter().find(|d|d["id"]==r["deployment_id"])).and_then(|d|d["volume_id"].as_str());(vol,r["target_file_id"].as_str(),r["program_path"].as_str())})).collect::<Vec<_>>();
 for (ty,val,raw)in pins{
  let p:Value=serde_json::from_str(&raw).map_err(|_|blocked("人工锁记录不可核实"))?;
  if ty=="asset"&&(val==a||val==b)||endpoints.iter().any(|(v,f,path)|v.zip(*f).is_some_and(|(v,f)|val==format!("{v}:{f}"))||path.is_some_and(|q|(ty=="canonical_path"&&overlaps(q,&val))||p["path"].as_str().is_some_and(|x|overlaps(q,x)))){return Err(blocked("存在明确人工分类/独立管理决定，不会覆盖"))}
 }
 Ok(())
}
fn validate_physical(data:&Path,state:&Value)->R<()>{
 let ds=list(state,"deployments")?;if ds.len()<2{return Err(blocked("两个主项均需有实际部署"))}
 let mut ids=BTreeSet::new();let mut paths=vec![];let mut publishers=BTreeSet::new();
 for d in ds{
  let (Some(p),Some(r),Some(v),Some(f))=(d["canonical_path"].as_str(),d["root_path"].as_str(),d["volume_id"].as_str(),d["root_dir_file_id"].as_str())else{return Err(blocked("有部署位置或物理身份未知"))};
  if d["is_archived"]!=0||norm(r)!=norm(p)||!Path::new(p).is_absolute()||overlaps(p,data.to_str().ok_or_else(stale)?)||!ids.insert((v,f))||paths.iter().any(|o:&&str|overlaps(p,o)){return Err(blocked("位置重叠、归档或物理身份相同"))}
  // Old explicit group receipts must remain bound to the original asset.
  let origin:Value=serde_json::from_str(d["source_origin_json"].as_str().ok_or_else(stale)?).map_err(|_|blocked("部署来源不可核验"))?;
  if origin.as_object().is_none_or(|o|!o.is_empty()&&!matches!(origin["source"].as_str(),Some("local_affirmative_readme_v111"|"manual_single_file_v67"))){return Err(blocked("旧组或其他来源需要独立的迁移证明，不会改写"))}
  if let Some(p)=d["publisher"].as_str().filter(|p|!p.is_empty()){publishers.insert(p);}
  if pandian_scanner::observe_item_identity(Path::new(p))!=Some(json!({"volume_id":v,"file_id":f})){return Err(stale())}
  paths.push(p);
 }
 if publishers.len()>1{return Err(blocked("发布方字段存在分歧，保持独立"))}
 let mut entries=BTreeSet::new();
 for e in list(state,"entries")?{
   let d=ds.iter().find(|d|d["id"]==e["deployment_id"]).ok_or_else(stale)?;let q=d["canonical_path"].as_str().unwrap();let (Some(p),Some(f),Some(v))=(e["program_path"].as_str(),e["target_file_id"].as_str(),d["volume_id"].as_str())else{return Err(blocked("入口身份尚未核实"))};
   if !matches!(e["kind"].as_str(),Some("executable"|"script"))||!inside(p,q)||!entries.insert((v,f))||pandian_scanner::observe_regular_identity(Path::new(p))!=Some(json!({"volume_id":v,"file_id":f})){return Err(blocked("存在范围外、同身份或身份变化的入口"))}
 }
 Ok(())
}
fn pick(a:&Value,b:&Value,k:&str)->R<Value>{ // selected target's nonempty value wins only when equal or source empty
 let av=a[k].as_str().filter(|x|!x.is_empty());let bv=b[k].as_str().filter(|x|!x.is_empty());
 if av.is_some()&&bv.is_some()&&av!=bv{return Err(blocked("两主项现有备注/用途/说明/图标不同，须先人工解决冲突"))}
 Ok(bv.or(av).map(|v|json!(v)).unwrap_or(Value::Null))
}
fn metadata(a:&Value,b:&Value)->R<Value>{
 let purpose=pick(a,b,"primary_purpose")?.as_str().unwrap_or("").to_owned();
 let purpose_source=if a["primary_purpose"]!=""&&b["primary_purpose"]!=""&&a["purpose_source"]!=b["purpose_source"]{return Err(blocked("用途证据来源不同，不能静默舍弃"))}else if b["primary_purpose"]!=""{b["purpose_source"].clone()}else if a["primary_purpose"]!=""{a["purpose_source"].clone()}else{b["purpose_source"].clone()};
 let tags_a:Value=serde_json::from_str(a["tags_json"].as_str().ok_or_else(stale)?).map_err(|_|stale())?;let tags_b:Value=serde_json::from_str(b["tags_json"].as_str().ok_or_else(stale)?).map_err(|_|stale())?;
 let mut tags=pandian_m1_library_query::normalize_asset_tags(&tags_b).map_err(|_|blocked("目标标签不可核实"))?;let source=pandian_m1_library_query::normalize_asset_tags(&tags_a).map_err(|_|blocked("源标签不可核实"))?;let mut known=tags.iter().map(|s|s.to_ascii_lowercase()).collect::<BTreeSet<_>>();for tag in source{if known.insert(tag.to_ascii_lowercase()){tags.push(tag)}}if tags.len()>32{return Err(blocked("合并标签超过可保存范围"))}
 Ok(json!({"primary_purpose":purpose,"purpose_source":purpose_source,"description":pick(a,b,"description")?.as_str().unwrap_or(""),"quick_note":pick(a,b,"quick_note")?.as_str().unwrap_or(""),"icon_attachment_id":pick(a,b,"icon_attachment_id")?,"is_favorite":(a["is_favorite"]==1||b["is_favorite"]==1) as i64,"is_pinned":(a["is_pinned"]==1||b["is_pinned"]==1) as i64,"tags_json":json!(tags).to_string()}))
}
fn plan(data:&Path,c:&Connection,p:&Value,apply:bool)->R<Value>{
 let keys=["action","source_asset_id","target_asset_id","preferred_deployment_id","expected_revision"];
 if p.as_object().is_none_or(|o|o.len()!=keys.len()+if apply{2}else{0}||o.keys().any(|k|!keys.contains(&k.as_str())&&!(apply&&["confirm_token","confirm"].contains(&k.as_str()))))||p["action"]!="merge_assets"{return Err(bad("请选择两个已登记软件和明确首选位置"))}
 let a=key(&p["source_asset_id"])?;let b=key(&p["target_asset_id"])?;let rev=revision(c)?;
 if a==b||p["expected_revision"].as_i64()!=Some(rev){return Err(stale())}
 if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{return Err(blocked("有进行中的任务，暂不调整主项"))}
 let state=capture(c,a,b)?;let(s,t)=(asset(&state,a)?,asset(&state,b)?);
 if s["kind"]!=t["kind"]||!matches!(s["kind"].as_str(),Some("app"|"portable"|"cli_tool"))||s["archive_status"]!="active"||t["archive_status"]!="active"{return Err(blocked("仅支持同类活动软件/CLI主项"))}
 let ds=list(&state,"deployments")?;
 if ![a,b].iter().all(|id|ds.iter().any(|d|d["asset_id"]==*id))||!p["preferred_deployment_id"].is_null()&&!ds.iter().any(|d|d["id"]==p["preferred_deployment_id"]){return Err(bad("首选位置或部署范围无效"))}
 if list(&state,"candidates")?.iter().any(|r|r["review_state"]!="accepted"){return Err(blocked("有尚未解决的发现候选关联"))}
 guard_refs(c,a,b,&state)?;validate_physical(data,&state)?;
 let merged=metadata(s,t)?;
 Ok(json!({"format":FORMAT,"catalog_identity":catalog_identity(data)?,"revision":rev,"source":a,"target":b,"preferred":p["preferred_deployment_id"],"before":state,"metadata":merged}))
}
pub fn choices(data:&Path,p:&Value)->R<Value>{
 if p.as_object().is_none_or(|o|o.len()!=1||!o.contains_key("source_asset_id")){return Err(bad("请选择源软件"))}
 let c=connection(data,false)?;let rev=revision(&c)?;let a=key(&p["source_asset_id"])?;let(kind,name):(String,String)=c.query_row("SELECT kind,display_name FROM assets WHERE id=? AND archive_status='active'",[a],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
 if !matches!(kind.as_str(),"app"|"portable"|"cli_tool"){return Ok(json!({"revision":rev,"supported":false,"items":[]}))}
 let mut q=c.prepare("SELECT id,display_name FROM assets WHERE kind=? AND archive_status='active' AND id<>? ORDER BY display_name,id LIMIT 101")?;
 let targets=q.query_map(params![kind,a],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let loc=|id:&str|->R<Vec<Value>>{let mut q=c.prepare("SELECT id,label,root_path,is_preferred FROM deployments WHERE asset_id=? ORDER BY id LIMIT 33")?;let rows=q.query_map([id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"label":r.get::<_,String>(1)?,"path":r.get::<_,Option<String>>(2)?,"preferred":r.get::<_,bool>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;if rows.len()>32{return Err(blocked("部署数量超预算"))}Ok(rows)};
 let mut out=vec![];for mut x in targets.iter().take(100).cloned(){x["locations"]=json!(loc(x["id"].as_str().unwrap())?);out.push(x);}
 Ok(json!({"revision":rev,"supported":true,"source_name":name,"source_locations":loc(a)?,"items":out,"withheld":targets.len()>100,"requires_explicit_confirmation":true}))
}
pub fn preview(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let v=plan(data,&t,p,false)?;
 let token=issue(&t,TOKEN_OP,&v,actor)?;let rev=v["revision"].as_i64().ok_or_else(stale)?;
 let a=asset(&v["before"],v["source"].as_str().unwrap())?;let b=asset(&v["before"],v["target"].as_str().unwrap())?;
 let result=json!({"confirm_token":token,"expires_in_seconds":900,"expected_revision":rev,"source_name":a["display_name"],"retained_name":b["display_name"],"metadata_preserved":true,"final_tags":serde_json::from_str::<Value>(v["metadata"]["tags_json"].as_str().unwrap()).unwrap_or(Value::Null),"note_preserved":!v["metadata"]["quick_note"].as_str().unwrap_or("").is_empty(),"locations":list(&v["before"],"deployments")?.iter().map(|d|json!({"id":d["id"],"label":d["label"],"path":d["canonical_path"],"preferred":d["id"]==v["preferred"]})).collect::<Vec<_>>(),"source_asset_record_removed_after_move":true,"physical_files_merged":false,"disk_mutation":false});
 t.commit()?;Ok(result)
}
fn token_summary(v:&Value)->Value{json!({"format":v["format"],"catalog_identity":v["catalog_identity"],"revision":v["revision"],"digest":hash(v)})}
fn issue(c:&Connection,op:&str,v:&Value,actor:ActorKind)->R<String>{
 let token=uid()?;let rev=v["revision"].as_i64().ok_or_else(stale)?;
 c.execute("INSERT INTO confirm_tokens(token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,created_at) VALUES(?,?,?,?,?,?,?,datetime('now','+900 seconds'),datetime('now'))",params![token_hash(&token),op,actor.as_str(),std::process::id(),hash(v),rev,token_summary(v).to_string()])?;Ok(token)
}
fn receipt(c:&Connection,p:&Value,op:&str)->R<(String,String,i64,Value)>{
 let tk=p["confirm_token"].as_str().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(||err("ERR_CONFIRM_REQUIRED","须确认有效预览"))?;
 let id=token_hash(tk);
 // REQ-API-05: issuer kind/pid is audit, not an authorization boundary.
 // The same exact plan in the same physical catalog may be confirmed by GUI or CLI.
 let v:Option<(String,i64,String)>=c.query_row("SELECT payload_hash,preview_revision,preview_summary_json FROM confirm_tokens WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now') AND created_at<=datetime('now') AND expires_at=datetime(created_at,'+900 seconds') AND length(CAST(preview_summary_json AS BLOB))<=4096",params![id,op],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
 let (digest,rev,raw)=v.ok_or_else(||err("ERR_CONFIRM_REQUIRED","预览已过期、使用或操作类型不同"))?;
 Ok((id,digest,rev,serde_json::from_str(&raw).map_err(|_|stale())?))
}
fn verified(r:&(String,String,i64,Value),plan:&Value)->R<()>{if Some(r.2)!=plan["revision"].as_i64()||r.1!=hash(plan)||r.3!=token_summary(plan){return Err(stale())}Ok(())}
fn consume_token(c:&Connection,r:&(String,String,i64,Value),op:&str)->R<()>{
 if c.execute("UPDATE confirm_tokens SET consumed_at=datetime('now') WHERE token_hash=? AND operation_type=? AND consumed_at IS NULL AND expires_at>datetime('now')",params![r.0,op])?!=1{return Err(err("ERR_CONFIRM_REQUIRED","预览已过期或已使用"))}Ok(())
}
fn set_metadata(c:&Connection,id:&str,v:&Value)->R<()>{if c.execute("UPDATE assets SET primary_purpose=?,purpose_source=?,description=?,quick_note=?,icon_attachment_id=?,is_favorite=?,is_pinned=?,tags_json=?,revision=revision+1,updated_at=datetime('now') WHERE id=?",params![v["primary_purpose"].as_str(),v["purpose_source"].as_str(),v["description"].as_str(),v["quick_note"].as_str(),v["icon_attachment_id"].as_str(),v["is_favorite"].as_i64(),v["is_pinned"].as_i64(),v["tags_json"].as_str(),id])?!=1{return Err(stale())}Ok(())}
pub fn apply(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认仅合并软件台账"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let v=plan(data,&t,p,true)?;verified(&receipt(&t,p,TOKEN_OP)?,&v)?;drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let token=receipt(&t,p,TOKEN_OP)?;consume_token(&t,&token,TOKEN_OP)?;let v=plan(data,&t,p,true)?;verified(&token,&v)?;let (a,b)=(v["source"].as_str().unwrap(),v["target"].as_str().unwrap());let old=v["revision"].as_i64().ok_or_else(stale)?;let new=old.checked_add(1).ok_or_else(stale)?;
 let ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,old],|r|r.get(0))?;if !ok{return Err(stale())}
 let batch=uid()?.get(..32).unwrap().to_owned();set_metadata(&t,b,&v["metadata"])?;
 t.execute("UPDATE deployments SET is_preferred=0 WHERE asset_id IN (?,?)",params![a,b])?;
 for d in list(&v["before"],"deployments")?{if t.execute("UPDATE deployments SET asset_id=?,is_preferred=?,revision=revision+1,updated_at=datetime('now') WHERE id=? AND asset_id=?",params![b,d["id"]==v["preferred"],key(&d["id"])?,key(&d["asset_id"])?])?!=1{return Err(stale())}}
 for q in list(&v["before"],"candidates")?.iter().filter(|q|q["target_asset_id"]==a){if t.execute("UPDATE discovery_candidates SET target_asset_id=? WHERE id=? AND target_asset_id=? AND review_state='accepted'",params![b,key(&q["id"])?,a])?!=1{return Err(stale())}}
 if t.query_row("SELECT EXISTS(SELECT 1 FROM deployments WHERE asset_id=?)",[a],|r|r.get::<_,bool>(0))?||t.execute("DELETE FROM assets WHERE id=?",[a])?!=1{return Err(stale())}
 let after=capture(&t,a,b)?;
 let undo=json!({"operation":FORMAT,"source":a,"target":b,"before":v["before"],"after":after});
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,old,new,undo.to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[new])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'asset.merge_assets',?,1,'completed',?,datetime('now'),datetime('now'))",params![batch,restore,json!({"batch_id":batch,"source_asset_id":a,"target_asset_id":b,"confirmed_actor":actor.as_str(),"confirmed_pid":std::process::id(),"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"retained_asset_id":b,"global_revision":new,"deployment_count":list(&after,"deployments")?.len(),"source_record_removed":true,"disk_mutation":false,"restore_point_id":restore}))
}
fn insert_source(c:&Connection,v:&Value)->R<()>{
 let r=v["revision"].as_i64().and_then(|r|r.checked_add(1)).ok_or_else(stale)?;
 if c.execute("INSERT INTO assets(id,slug,display_name,kind,primary_purpose,purpose_source,description,icon_attachment_id,is_favorite,is_pinned,archive_status,tags_json,quick_note,revision,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,datetime('now'))",params![v["id"].as_str(),v["slug"].as_str(),v["display_name"].as_str(),v["kind"].as_str(),v["primary_purpose"].as_str(),v["purpose_source"].as_str(),v["description"].as_str(),v["icon_attachment_id"].as_str(),v["is_favorite"].as_i64(),v["is_pinned"].as_i64(),v["archive_status"].as_str(),v["tags_json"].as_str(),v["quick_note"].as_str(),r,v["created_at"].as_str()])?!=1{return Err(stale())}Ok(())
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认仅撤销合并台账"))}
 let batch=key(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let revision=revision(&t)?;
 if p["expected_revision"].as_i64()!=Some(revision){return Err(stale())}
 let(after,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;let (a,b)=(key(&v["source"])?,key(&v["target"])?);
 if v["operation"]!=FORMAT||undone||after!=revision||capture(&t,a,b)?!=v["after"]{return Err(stale())}
 guard_refs(&t,a,b,&v["after"])?;
 insert_source(&t,asset(&v["before"],a)?)?;set_metadata(&t,b,asset(&v["before"],b)?)?;
 t.execute("UPDATE deployments SET is_preferred=0 WHERE asset_id IN (?,?)",params![a,b])?;
 for d in list(&v["before"],"deployments")?{if t.execute("UPDATE deployments SET asset_id=?,is_preferred=?,revision=revision+1,updated_at=datetime('now') WHERE id=? AND asset_id=?",params![key(&d["asset_id"])?,d["is_preferred"].as_i64(),key(&d["id"])?,b])?!=1{return Err(stale())}}
 for q in list(&v["before"],"candidates")?.iter().filter(|q|q["target_asset_id"]==a){if t.execute("UPDATE discovery_candidates SET target_asset_id=? WHERE id=? AND target_asset_id=? AND review_state='accepted'",params![a,key(&q["id"])?,b])?!=1{return Err(stale())}}
 let new=revision.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[new])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"undone_batch":batch,"restored_source_asset_id":a,"global_revision":new,"disk_mutation":false}))
}

// REQ-LIB-05 §3.2: explicit independent deployment split. A limited
// same-kind case; never derive a new personal classification rule.
const SPLIT:&str="explicit_deployment_split_v120";
const SPLIT_OP:&str="split_deployment";
pub fn split_choices(data:&Path,p:&Value)->R<Value>{
 if p.as_object().is_none_or(|o|o.len()!=1||!o.contains_key("source_asset_id")){return Err(bad("请选择主项"))}
 let a=key(&p["source_asset_id"])?;let c=connection(data,false)?;let state=capture(&c,a,a)?;let asset=asset(&state,a)?;
 let ds=list(&state,"deployments")?;
 Ok(json!({"revision":revision(&c)?,"supported":matches!(asset["kind"].as_str(),Some("app"|"portable"|"cli_tool"))&&asset["archive_status"]=="active"&&ds.len()>=2,
  "source_name":asset["display_name"],"kind":asset["kind"],"source_metadata":{"primary_purpose":asset["primary_purpose"],"purpose_source":asset["purpose_source"],"description":asset["description"],"quick_note":asset["quick_note"],"tags_json":asset["tags_json"],"is_favorite":asset["is_favorite"],"is_pinned":asset["is_pinned"],"icon_present":!asset["icon_attachment_id"].is_null()},
  "locations":ds.iter().map(|d|json!({"id":d["id"],"label":d["label"],"path":d["canonical_path"],"preferred":d["is_preferred"]==1})).collect::<Vec<_>>() }))
}
fn candidate_deployment(c:&Connection,r:&Value,ds:&Vec<Value>)->R<String>{
 if r["review_state"]!="accepted"{return Err(blocked("存在尚未解决的候选关联"))}
 let p:Value=serde_json::from_str(r["proposed_asset_json"].as_str().ok_or_else(stale)?).map_err(|_|blocked("候选关联历史不可核实"))?;
 let vol=p["identity"]["volume_id"].as_str().ok_or_else(||blocked("候选缺失物理身份"))?;
 let fid=p["identity"]["file_id"].as_str().ok_or_else(||blocked("候选缺失物理身份"))?;
 let matching=ds.iter().filter(|d|d["volume_id"]==vol&&d["root_dir_file_id"]==fid).collect::<Vec<_>>();
 let [d]=matching.as_slice()else{return Err(blocked("候选不能唯一归属某个部署"))};
 let rid=key(&p["root_id"])?;let sid=key(&r["scan_id"])?;
 let root:Option<String>=c.query_row("SELECT path FROM scan_roots WHERE id=?",[rid],|r|r.get(0)).optional()?;
 let root=root.ok_or_else(||blocked("历史扫描根未知"))?;
 let path=p["path"].as_str().ok_or_else(stale)?;
 let rel=Path::new(path);
 if path!="."&&(path.is_empty()||rel.components().any(|k|!matches!(k,std::path::Component::Normal(_)))){return Err(blocked("候选相对路径不可核实"))}
 let joined=if path=="."{root.clone()}else{Path::new(&root).join(rel).to_str().ok_or_else(stale)?.to_owned()};
 if norm(&joined)!=norm(d["canonical_path"].as_str().ok_or_else(stale)?)||!c.query_row("SELECT EXISTS(SELECT 1 FROM scan_coverage WHERE scan_id=? AND root_id=? AND target_path=? AND status='completed')",params![sid,rid,root],|r|r.get::<_,bool>(0))?{return Err(blocked("候选原根和部署路径不能相互核验"))}
 Ok(key(&d["id"])?.to_owned())
}
fn split_plan(data:&Path,c:&Connection,p:&Value,apply:bool)->R<Value>{
 let keys=["action","source_asset_id","deployment_id","new_name","remaining_preferred_deployment_id","metadata_policy","expected_revision"];
 if p.as_object().is_none_or(|o|o.len()!=keys.len()+if apply{2}else{0}||o.keys().any(|k|!keys.contains(&k.as_str())&&!(apply&&["confirm_token","confirm"].contains(&k.as_str()))))||p["action"]!="split_deployment"||p["metadata_policy"]!="keep_on_source"{return Err(bad("明确选择单一部署和资料保留方式"))}
 let a=key(&p["source_asset_id"])?;let did=key(&p["deployment_id"])?;let rev=revision(c)?;
 let name=text(&p["new_name"])?;if name.trim()!=name||name.trim().is_empty(){return Err(bad("新主项名称不能为空或带首尾空白"))}
 if p["expected_revision"].as_i64()!=Some(rev){return Err(stale())}
 if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE status IN ('queued','running','paused','canceling'))",[],|r|r.get::<_,bool>(0))?{return Err(blocked("有进行中的任务，暂不拆分"))}
 let state=capture(c,a,a)?;let source=asset(&state,a)?;
 if !matches!(source["kind"].as_str(),Some("app"|"portable"|"cli_tool"))||source["archive_status"]!="active"{return Err(blocked("仅支持活动的独立软件/CLI"))}
 if source["display_name"]==name{return Err(bad("新主项应明确命名，与原名称区分"))}
 let ds=list(&state,"deployments")?;
 if ds.len()<2||!ds.iter().any(|d|d["id"]==did)||!p["remaining_preferred_deployment_id"].is_null()&&!ds.iter().any(|d|d["id"]!=did&&d["id"]==p["remaining_preferred_deployment_id"]){return Err(bad("原主项须保留部署，并明确剩余首选位置或暂无首选"))}
 if !list(&state,"entries")?.iter().any(|e|e["deployment_id"]==did){return Err(blocked("所选部署尚无已保存入口"))}
 guard_refs(c,a,a,&state)?;validate_physical(data,&state)?;
 let mut moved=vec![];for r in list(&state,"candidates")?{if candidate_deployment(c,r,ds)?==did{moved.push(r["id"].clone())}}
 Ok(json!({"format":SPLIT,"catalog_identity":catalog_identity(data)?,"revision":rev,"source":a,"deployment":did,"name":name,"preferred":p["remaining_preferred_deployment_id"],"metadata_policy":"keep_on_source","candidate_ids":moved,"before":state}))
}
pub fn split_preview(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let v=split_plan(data,&t,p,false)?;let token=issue(&t,SPLIT_OP,&v,actor)?;
 let a=asset(&v["before"],v["source"].as_str().unwrap())?;let ds=list(&v["before"],"deployments")?;
 let d=ds.iter().find(|d|d["id"]==v["deployment"]).ok_or_else(stale)?;
 let response=json!({"confirm_token":token,"expires_in_seconds":900,"expected_revision":v["revision"],"source_name":a["display_name"],"new_name":v["name"],"moved_location":d["canonical_path"],"preserved_locations":ds.iter().filter(|d|d["id"]!=v["deployment"]).map(|d|json!({"id":d["id"],"path":d["canonical_path"],"preferred":d["id"]==v["preferred"]})).collect::<Vec<_>>(),"new_location_preferred":true,"metadata_policy":"keep_on_source","metadata":{"purpose":a["primary_purpose"],"purpose_source":a["purpose_source"],"tags_json":a["tags_json"],"note":a["quick_note"],"description":a["description"],"favorite":a["is_favorite"],"pinned":a["is_pinned"],"icon_present":!a["icon_attachment_id"].is_null()},"candidate_history_count":list(&v,"candidate_ids")?.len(),"new_asset_metadata_empty":true,"disk_mutation":false,"personal_rule_created":false});
 t.commit()?;Ok(response)
}
pub fn split_apply(data:&Path,p:&Value,actor:ActorKind)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认仅拆分台账主项"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let v=split_plan(data,&t,p,true)?;verified(&receipt(&t,p,SPLIT_OP)?,&v)?;drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let token=receipt(&t,p,SPLIT_OP)?;consume_token(&t,&token,SPLIT_OP)?;let v=split_plan(data,&t,p,true)?;verified(&token,&v)?;
 let a=key(&v["source"])?;let did=key(&v["deployment"])?;let new_asset=uid()?.get(..32).ok_or_else(stale)?.to_owned();let batch=uid()?.get(..32).ok_or_else(stale)?.to_owned();let old=v["revision"].as_i64().ok_or_else(stale)?;let new=old.checked_add(1).ok_or_else(stale)?;
 let ok:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,old],|r|r.get(0))?;if !ok{return Err(stale())}
 let source=asset(&v["before"],a)?;
 t.execute("INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES(?,?,?,?,datetime('now'),datetime('now'))",params![new_asset,format!("item-{new_asset}"),v["name"].as_str(),source["kind"].as_str()])?;
 if t.execute("UPDATE assets SET revision=revision+1,updated_at=datetime('now') WHERE id=?",[a])?!=1{return Err(stale())}
 t.execute("UPDATE deployments SET is_preferred=0 WHERE asset_id=?",[a])?;
 for d in list(&v["before"],"deployments")?{let id=key(&d["id"])?;let moving=id==did;let preferred=moving||d["id"]==v["preferred"];
  if t.execute("UPDATE deployments SET asset_id=?,is_preferred=?,revision=revision+1,updated_at=datetime('now') WHERE id=? AND asset_id=?",params![if moving{new_asset.as_str()}else{a},preferred,id,a])?!=1{return Err(stale())}
 }
 for q in list(&v,"candidate_ids")?{if t.execute("UPDATE discovery_candidates SET target_asset_id=? WHERE id=? AND target_asset_id=? AND review_state='accepted'",params![new_asset,key(q)?,a])?!=1{return Err(stale())}}
 let after=capture(&t,a,&new_asset)?;let undo=json!({"operation":SPLIT,"source":a,"target":new_asset,"before":v["before"],"after":after});
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,old,new,undo.to_string()])?;
 t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[new])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'asset.split_deployment',?,1,'completed',?,datetime('now'),datetime('now'))",params![batch,restore,json!({"batch_id":batch,"source_asset_id":a,"target_asset_id":new_asset,"deployment_id":did,"confirmed_actor":actor.as_str(),"confirmed_pid":std::process::id(),"disk_mutation":false,"personal_rule_created":false}).to_string()])?;
 t.commit()?;Ok(json!({"batch_id":batch,"source_asset_id":a,"new_asset_id":new_asset,"global_revision":new,"deployment_id":did,"disk_mutation":false,"personal_rule_created":false,"restore_point_id":restore}))
}
pub fn split_undo(data:&Path,p:&Value)->R<Value>{
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","确认撤销本次台账拆分"))}
 let batch=key(&p["batch_id"])?;let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let rev=revision(&t)?;
 if p["expected_revision"].as_i64()!=Some(rev){return Err(stale())}
 let(after_rev,undone,raw):(i64,bool,String)=t.query_row("SELECT after_global_revision,is_undone,undo_payload_json FROM review_batches WHERE id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;let(a,b)=(key(&v["source"])?,key(&v["target"])?);
 if v["operation"]!=SPLIT||undone||after_rev!=rev||capture(&t,a,b)?!=v["after"]{return Err(stale())}
 guard_refs(&t,a,b,&v["after"])?;validate_physical(data,&v["after"])?;
 t.execute("UPDATE deployments SET is_preferred=0 WHERE asset_id IN (?,?)",params![a,b])?;
 for d in list(&v["before"],"deployments")?{let id=key(&d["id"])?;if t.execute("UPDATE deployments SET asset_id=?,is_preferred=?,revision=revision+1,updated_at=datetime('now') WHERE id=?3 AND asset_id IN (?1,?4)",params![a,d["is_preferred"].as_i64(),id,b])?!=1{return Err(stale())}}
 for q in list(&v["before"],"candidates")?{if t.execute("UPDATE discovery_candidates SET target_asset_id=? WHERE id=? AND target_asset_id IN (?1,?3) AND review_state='accepted'",params![a,key(&q["id"])?,b])?!=1{return Err(stale())}}
 if t.query_row("SELECT EXISTS(SELECT 1 FROM deployments WHERE asset_id=?)",[b],|r|r.get::<_,bool>(0))?||t.execute("DELETE FROM assets WHERE id=?",[b])?!=1{return Err(stale())}
 if t.execute("UPDATE assets SET revision=revision+1,updated_at=datetime('now') WHERE id=?",[a])?!=1{return Err(stale())}
 let new=rev.checked_add(1).ok_or_else(stale)?;t.execute("UPDATE review_batches SET is_undone=1 WHERE id=?",[batch])?;t.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",[new])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"disk_mutation":false}).to_string()])?;
 t.commit()?;Ok(json!({"undone_batch":batch,"restored_source_asset_id":a,"global_revision":new,"disk_mutation":false}))
}

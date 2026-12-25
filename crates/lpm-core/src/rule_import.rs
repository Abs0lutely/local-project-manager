//! Import-only boundary. No target file execution or scan, and no active
//! recognition-engine change. Existing safety guards remain in force.
use super::*;
const MAX_BYTES:usize=512*1024;
const MAX_PACKS:i64=64;
const MAX_STORE:i64=8*1024*1024;
fn validate_args(p:&Value,apply:bool)->R<&str>{
 let m=p.as_object().ok_or_else(||err("ERR_VALIDATION","请求须为对象"))?;
 let fields=if apply{&["yaml_content","expected_revision","digest","confirm"][..]}else{&["yaml_content"][..]};
 if m.keys().any(|k|!fields.contains(&k.as_str())){return Err(err("ERR_VALIDATION","未知规则导入参数"))}
 p["yaml_content"].as_str().filter(|s|!s.is_empty()&&s.len()<=MAX_BYTES).ok_or_else(||err("ERR_VALIDATION","规则包为空或超过512KiB"))
}
fn sha(s:&str)->String{format!("{:x}",Sha256::digest(s.as_bytes()))}
fn current(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn plan(c:&Connection,raw:&str,meta:&pandian_recognize_m1_dev::ImportMetadata)->R<Value>{
 let rev=current(c)?;
 let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM recognition_rule_packs WHERE pack_id=? AND version=?)",params![meta.pack_id,meta.version],|r|r.get(0))?;
 if exists{return Err(err("ERR_VALIDATION","同一规则包及版本已存在；不会覆盖，须使用不同版本"))}
 let (n,bytes):(i64,i64)=c.query_row("SELECT count(*),coalesce(sum(length(CAST(manifest_yaml AS BLOB))),0) FROM recognition_rule_packs",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if n>=MAX_PACKS||bytes.saturating_add(raw.len() as i64)>MAX_STORE{return Err(err("ERR_VALIDATION","规则包台账容量已达上限"))}
 let mut receipt=json!({"metadata":meta,"manifest_sha256":sha(raw),"manifest_bytes":raw.len(),"expected_revision":rev,"source_type":"imported","effective_priority":"pack","is_enabled":false,"scanned":false,"applied":false,"activation_supported":true});
 receipt["digest"]=json!(sha(&receipt.to_string()));Ok(receipt)
}
pub fn list(c:&Connection,p:&Value)->R<Value>{
 if p!=&json!({}){return Err(err("ERR_VALIDATION","规则列表不接受参数"))}
 let tx=c.unchecked_transaction()?;let rev=current(&tx)?;
 let mut st=tx.prepare("SELECT id,pack_id,version,name,author,source_type,is_enabled,length(CAST(manifest_yaml AS BLOB)),installed_at FROM recognition_rule_packs ORDER BY pack_id,version,id LIMIT 65")?;
 let items=st.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"pack_id":r.get::<_,String>(1)?,"version":r.get::<_,String>(2)?,"name":r.get::<_,String>(3)?,"author":r.get::<_,String>(4)?,"source_type":r.get::<_,String>(5)?,"is_enabled":r.get::<_,bool>(6)?,"manifest_bytes":r.get::<_,i64>(7)?,"installed_at":r.get::<_,String>(8)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if items.len()>MAX_PACKS as usize{return Err(err("ERR_VALIDATION","既有规则包超出安全列表上限；不会隐去条目"))}
 drop(st);tx.commit()?;Ok(json!({"catalog_revision":rev,"items":items,"activation_supported":true,"activation_scope":"ordinary_scan_only","builtin_available":true}))
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 let raw=validate_args(p,false)?;
 let m=pandian_recognize_m1_dev::validate_import(raw.as_bytes()).map_err(|e|err("ERR_VALIDATION",e))?;
 let c=connection(data,false)?;let tx=c.unchecked_transaction()?;let r=plan(&tx,raw,&m)?;tx.commit()?;Ok(r)
}
pub fn import(data:&Path,p:&Value)->R<Value>{
 let raw=validate_args(p,true)?;
 // Parse before opening any DB; malformed content is ERR_VALIDATION even
 // without confirmation. No task, journal, or catalog write in parser.
 let m=pandian_recognize_m1_dev::validate_import(raw.as_bytes()).map_err(|e|err("ERR_VALIDATION",e))?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","先预览并确认仅导入为禁用规则包"))}
 let mut c=connection(data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let rev=current(&tx)?;
 if p["expected_revision"].as_i64()!=Some(rev){return Err(err("ERR_STALE_REVISION","台账已改变，请重新预览"))}
 let r=plan(&tx,raw,&m)?;
 if p["digest"]!=r["digest"]{return Err(err("ERR_STALE_REVISION","预览内容或清单指纹不一致"))}
 let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','paused','canceling'))",[],|r|r.get(0))?;
 if busy{return Err(err("ERR_STALE_REVISION","已有扫描任务，请结束后重新预览导入"))}
 let id=migration::fresh_id()?;
 tx.execute("INSERT INTO recognition_rule_packs(id,pack_id,version,name,author,source_type,is_enabled,manifest_yaml,installed_at) VALUES(?,?,?,?,?,'imported',0,?,datetime('now'))",params![id,m.pack_id,m.version,m.name,m.author,raw])?;
 let next=rev.checked_add(1).ok_or_else(||err("ERR_DB_INCOMPATIBLE","无法推进台账修订号"))?;
 tx.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",params![next])?;
 tx.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'rules.import_pack',1,'completed',?,datetime('now'),datetime('now'))",params![migration::fresh_id()?,json!({"rule_pack_id":id,"pack_id":m.pack_id,"version":m.version,"manifest_sha256":r["manifest_sha256"],"enabled":false,"scanned":false}).to_string()])?;
 tx.commit()?;Ok(json!({"id":id,"metadata":m,"is_enabled":false,"source_type":"imported","effective_priority":"pack","manifest_sha256":r["manifest_sha256"],"catalog_revision":next,"scanned":false,"applied":false,"activation_supported":true}))
}
/// Only explicit local package input. Read a bounded ordinary file; never
/// execute it or read a candidate referenced by its contents.
pub fn read_file(path:&Path)->R<String>{
 use std::io::Read;
 if path.ancestors().any(|p|!p.as_os_str().is_empty()&&link_like(p)){return Err(err("ERR_VALIDATION","规则包不能通过链接或重解析路径读取"))}
 let mut opts=fs::OpenOptions::new();opts.read(true);
 #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);}
 #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;opts.share_mode(1).custom_flags(0x00200000);}
 let f=opts.open(path).map_err(|_|err("ERR_VALIDATION","不能读取所选规则包"))?;
 let meta=f.metadata().map_err(|_|err("ERR_VALIDATION","不能确认规则包文件"))?;
 #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err(err("ERR_VALIDATION","拒绝重解析文件"))}}
 if !meta.is_file()||meta.len()>MAX_BYTES as u64{return Err(err("ERR_VALIDATION","需普通规则包文件且不超过512KiB"))}
 let mut buf=vec![];f.take(MAX_BYTES as u64+1).read_to_end(&mut buf).map_err(|_|err("ERR_VALIDATION","规则包读取失败"))?;
 if buf.len()>MAX_BYTES{return Err(err("ERR_VALIDATION","规则包超过512KiB"))}
 String::from_utf8(buf).map_err(|_|err("ERR_VALIDATION","规则包必须UTF-8"))
}

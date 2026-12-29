//! M0 isolation trial only. Never replaces a catalog or touches project files.
use super::*;
use std::io::{Read,Write};
use std::path::PathBuf;
fn io(e:std::io::Error)->CoreError{err("ERR_IO_PERMISSION",&format!("还原点文件操作失败 ({:?})",e.kind()))}
fn validate_id(v:&str)->R<()>{if v.len()!=32||!v.chars().all(|c|c.is_ascii_hexdigit()) {return Err(err("ERR_VALIDATION","无效的还原点编号"))}Ok(())}
fn fresh_id()->R<String>{let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;Ok(b.iter().map(|v|format!("{v:02x}")).collect())}
fn fields(p:&Value,allowed:&[&str])->R<()>{let o=p.as_object().ok_or_else(||err("ERR_VALIDATION","请求必须是对象"))?;if o.keys().any(|k|!allowed.contains(&k.as_str())){return Err(err("ERR_VALIDATION","不接受路径、扩展字段或覆盖模式"))}Ok(())}
fn snap(dir:&Path,id:&str)->R<PathBuf>{
 validate_id(id)?;let c=connection(dir,false)?;let stored:Option<String>=c.query_row("SELECT p.snapshot_path FROM restore_points p JOIN backup_records b ON b.id=p.id AND b.target_path=p.snapshot_path AND b.backup_scope='catalog' WHERE p.id=?",[id],|r|r.get(0)).optional()?;
 let parent=dir.join("restore-points");let file=parent.join(format!("{id}.sqlite3"));
 if stored.as_deref()!=file.to_str()||link_like(&parent)||link_like(&file)||!file.is_file(){return Err(err("ERR_NOT_FOUND","找不到已登记的本地还原点"))}
 for tail in ["-wal","-shm","-journal"]{let mut name=file.as_os_str().to_os_string();name.push(tail);if fs::symlink_metadata(PathBuf::from(name)).is_ok(){return Err(err("ERR_STALE_REVISION","快照不再是封存的单个文件"))}}
 Ok(file)
}
fn reader(path:&Path)->R<fs::File>{
 #[cfg(windows)]{return lpm_os_win::open_guarded_reader(path).map_err(|_|err("ERR_IO_PERMISSION","无法读取受保护的本地快照"))}
 #[cfg(unix)]{
 use std::{ffi::CString,os::unix::{ffi::OsStrExt,io::{AsRawFd,FromRawFd}},path::Component};
 if !path.is_absolute(){return Err(err("ERR_VALIDATION","必须是绝对路径"))}
 let mut dir=fs::File::open("/").map_err(io)?;let mut parts=path.components().peekable();
 while let Some(c)=parts.next(){let name=match c{Component::RootDir=>continue,Component::Normal(n)=>CString::new(n.as_bytes()).map_err(|_|err("ERR_VALIDATION","无效路径"))?,_=>return Err(err("ERR_VALIDATION","不接受父级路径"))};
 let flags=libc::O_CLOEXEC|libc::O_NOFOLLOW|libc::O_NONBLOCK|libc::O_RDONLY|if parts.peek().is_some(){libc::O_DIRECTORY}else{0};
 let fd=unsafe{libc::openat(dir.as_raw_fd(),name.as_ptr(),flags)};if fd<0{return Err(io(std::io::Error::last_os_error()))}dir=unsafe{fs::File::from_raw_fd(fd)};
 }Ok(dir)}
 #[cfg(not(any(unix,windows)))]{let _=path;Err(err("ERR_IO_PERMISSION","此平台无法安全读取文件"))}
}
pub(super)fn file_stamp(f:&fs::File)->R<Value>{
 let m=f.metadata().map_err(io)?;if !m.is_file(){return Err(err("ERR_STALE_REVISION","需要普通文件"))}
 let ts=m.modified().map_err(io)?.duration_since(std::time::UNIX_EPOCH).map_err(|_|err("ERR_STALE_REVISION","时间无效"))?.as_nanos().to_string();
 #[cfg(unix)]{use std::os::unix::fs::MetadataExt;return Ok(json!({"volume":m.dev(),"id":m.ino(),"mtime":ts,"length":m.len()}))}
 #[cfg(windows)]{let i=lpm_os_win::open_identity(f).map_err(|_|err("ERR_IO_PERMISSION","不能验证打开文件的身份"))?;
 if i.is_reparse_point||i.is_directory{return Err(err("ERR_STALE_REVISION","拒绝链接与目录"))}return Ok(json!({"volume":i.volume_serial,"id":i.file_index,"mtime":ts,"length":m.len()}))}
 #[cfg(not(any(unix,windows)))]{let _=ts;Err(err("ERR_IO_PERMISSION","无法验证文件身份"))}
}
pub(super) fn source_identity(path:&Path)->R<Value>{file_stamp(&reader(path)?)}
pub(super)fn digest_bound(p:&Path,out:Option<&mut fs::File>,expected:Option<&Value>)->R<(u64,String,Value)>{
 let mut r=reader(p)?;let begin=file_stamp(&r)?;if expected.is_some_and(|s|s!=&begin){return Err(err("ERR_STALE_REVISION","快照物理身份变化，不读取替换文件"))}
 let mut out=out;let mut buf=[0u8;65536];let mut h=Sha256::new();let mut size=0;
 loop{let n=r.read(&mut buf).map_err(io)?;if n==0{break}h.update(&buf[..n]);if let Some(w)=out.as_deref_mut(){w.write_all(&buf[..n]).map_err(io)?}size+=n as u64;}
 if begin!=file_stamp(&r)?||begin!=source_identity(p)?{return Err(err("ERR_STALE_REVISION","打开的文件或路径绑定在核验期间改变"))}
 Ok((size,format!("{:x}",h.finalize()),begin))}
/// Bounded exact receipt for selected launch files: no external execution.
pub(super)fn digest_launch_file(p:&Path,max:u64)->R<Value>{
 let mut r=reader(p)?;let begin=file_stamp(&r)?;let size=begin["length"].as_u64().filter(|n|*n<=max).ok_or_else(||err("ERR_VALIDATION","启动文件超过当前核验大小上限"))?;
 let mut hash=Sha256::new();let mut buffer=[0u8;65536];let mut total=0u64;loop{let n=r.read(&mut buffer).map_err(io)?;if n==0{break}total+=n as u64;if total>size||total>max{return Err(err("ERR_STALE_REVISION","文件在核验期间增长"))}hash.update(&buffer[..n]);}
 if total!=size||begin!=file_stamp(&r)?||begin!=source_identity(p)?{return Err(err("ERR_STALE_REVISION","启动文件在核验期间变化"))}
 Ok(json!({"stamp":begin,"sha256":format!("{:x}",hash.finalize()),"bytes":total}))
}

fn observe(dir:&Path,id:&str,job:&str)->R<Value>{
 let src=snap(dir,id)?;validate_id(job)?;let dest=dir.join("restore-trials");
 if link_like(&dest)||dest.join(job).exists(){return Err(err("ERR_STALE_REVISION","试恢复位置已变化"))}
 let seal:String=connection(dir,false)?.query_row("SELECT detail_json FROM operation_journal WHERE id=? AND operation_type='snapshot' AND status='completed'",[id],|r|r.get(0))?;
 let seal:Value=serde_json::from_str(&seal).map_err(|_|err("ERR_DB_INCOMPATIBLE","快照封存校验无效"))?;
 let(n,h,identity)=digest_bound(&src,None,Some(&seal["identity"]))?;
 if seal["identity"]!=identity||seal["sha256"].as_str()!=Some(&h)||seal["bytes"].as_u64()!=Some(n){return Err(err("ERR_STALE_REVISION","原快照内容与封存校验不符，请重新生成"))}Ok(json!({"backup_id":id,"mode":"isolated_trial","job_id":job,"bytes":n,"sha256":h,"identity":identity}))
}
fn mark(dir:&Path,job:&str,status:&str,note:&str)->R<()>{let mut c=connection(dir,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;t.execute("UPDATE operation_journal SET status=?,error_message=?,updated_at=datetime('now') WHERE id=? AND operation_type='isolated_trial_restore' AND status IN ('pending','in_progress')",params![status,note,job])?;
 if status=="completed"{t.execute("UPDATE backup_records SET trial_restore_ok=1 WHERE backup_scope='catalog' AND id=(SELECT restore_point_id FROM operation_journal WHERE id=?)",[job])?;}t.commit()?;Ok(())}
fn materialize(dir:&Path,plan:&Value)->R<()>{
 let id=plan["backup_id"].as_str().ok_or_else(||err("ERR_VALIDATION","缺少还原点"))?;let job=plan["job_id"].as_str().ok_or_else(||err("ERR_VALIDATION","缺少任务"))?;
 validate_id(job)?;let source=snap(dir,id)?;let parent=dir.join("restore-trials");
 if link_like(&parent){return Err(err("ERR_IO_PERMISSION","试恢复目录不可为链接"))}if !parent.exists(){fs::create_dir(&parent).map_err(io)?}
 let trial=parent.join(job);fs::create_dir(&trial).map_err(io)?;let path=trial.join(DB);let mut dst=fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(io)?;
 if source_identity(&source)?!=plan["identity"]{return Err(err("ERR_STALE_REVISION","快照身份已变化"))}let(n,h,_)=digest_bound(&source,Some(&mut dst),Some(&plan["identity"]))?;dst.sync_all().map_err(io)?;drop(dst);
 if source_identity(&source)?!=plan["identity"]||plan["bytes"].as_u64()!=Some(n)||plan["sha256"].as_str()!=Some(&h){return Err(err("ERR_STALE_REVISION","快照在复制期间改变；试件不会作为有效还原点"))}
 let c=connection(&trial,false)?;c.pragma_update(None,"trusted_schema",false)?;let result:String=c.pragma_query_value(None,"quick_check",|r|r.get(0))?;
 if result!="ok"{return Err(err("ERR_DB_INCOMPATIBLE","试恢复库自检失败"))}Ok(())
}
fn unsealed_database(file:&Path)->bool{
 for suffix in ["-wal","-journal","-shm"]{let mut n=file.as_os_str().to_os_string();n.push(suffix);let path=PathBuf::from(n);
   if link_like(&path){return true}match fs::metadata(path){Ok(meta)=>{if !meta.is_file()||(suffix!="-shm"&&meta.len()>0){return true}},Err(e)if e.kind()==std::io::ErrorKind::NotFound=>{},Err(_)=>return true}}
 false
}
fn inspect(dir:&Path,job:&str)->R<Value>{
 validate_id(job)?;let c=connection(dir,false)?;let found=c.query_row("SELECT status,detail_json FROM operation_journal WHERE id=? AND operation_type='isolated_trial_restore'",[job],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","未找到隔离试恢复任务"))?;
 let recorded:Value=serde_json::from_str(&found.1).map_err(|_|err("ERR_DB_INCOMPATIBLE","异常的恢复记录"))?;
 let parent=dir.join("restore-trials");let trial=parent.join(job);let file=trial.join(DB);
 let evidence=if link_like(&parent)||link_like(&trial)||link_like(&file){"untrusted_location"}
 else if !file.exists(){"no_trial_copy"}
 else if unsealed_database(&file){"partial_or_changed"}
 else if file.is_file(){let(n,h,_)=digest_bound(&file,None,None)?;
 if recorded["bytes"].as_u64()!=Some(n)||recorded["sha256"].as_str()!=Some(&h){"partial_or_changed"}
 else {let reader=connection(&trial,false)?;let check:String=reader.pragma_query_value(None,"quick_check",|r|r.get(0))?;if check=="ok"{"verified_copy"}else{"invalid_copy"}}}
 else{"untrusted_location"};
 Ok(json!({"job_id":job,"recorded_status":found.0,"disk_evidence":evidence,"can_finalize":matches!(found.0.as_str(),"pending"|"in_progress")&&evidence=="verified_copy","auto_rerun":false,"touches_live_assets":false}))
}
mod upgrade;
pub fn dispatch(dir:&Path,method:&str,p:&Value,actor:ActorKind)->R<Value>{
 // Serialize long Windows operations across processes using a separately locked file.
 #[cfg(windows)]
 let _long_op=if matches!(method,"backup.create"|"backup.execute_restore"|"journal.finalize_trial"){
   let _=connection(dir,false)?;Some(lpm_os_win::try_operation_lock(dir).map_err(|_|err("ERR_IO_PERMISSION","其他进程正处理该台账或无法安全取得操作锁"))?)
 }else{None};
 match method {
 "backup.verify_upgrade" if matches!(actor,ActorKind::Cli)=>{fields(p,&["backup_id"])?;upgrade::verify(dir,p["backup_id"].as_str().unwrap_or(""))},
 "backup.create"=>{fields(p,&["scope"])?;if p["scope"]!="catalog"{return Err(err("ERR_VALIDATION","只支持本台账受管快照"))}let id=catalog_snapshot(dir,true)?;Ok(json!({"backup_id":id,"scope":"catalog"}))},
 "backup.list"=>{fields(p,&[])?;let c=connection(dir,false)?;let mut st=c.prepare("SELECT id,created_at,size_bytes,trial_restore_ok FROM backup_records WHERE backup_scope='catalog' ORDER BY created_at DESC,id")?;let items=st.query_map([],|r|Ok(json!({"backup_id":r.get::<_,String>(0)?,"created_at":r.get::<_,String>(1)?,"bytes":r.get::<_,i64>(2)?,"trial_restore_ok":r.get::<_,bool>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;Ok(json!({"items":items}))},
 "backup.preview_restore"=>{fields(p,&["backup_id","mode"])?;if p["mode"]!="isolated_trial"{return Err(err("ERR_VALIDATION","M0仅支持隔离试恢复，不覆盖活动库"))}let id=p["backup_id"].as_str().ok_or_else(||err("ERR_VALIDATION","缺少还原点编号"))?;
 let plan=observe(dir,id,&fresh_id()?)?;let tk=issue_with_plan(dir,"restore",actor.as_str(),&plan,&plan)?;Ok(json!({"confirm_token":tk,"preview":plan,"expires_in_seconds":900,"replaces_active_catalog":false}))},
 "backup.execute_restore"=>{fields(p,&["confirm_token"])?;let tk=p["confirm_token"].as_str().filter(|s|s.len()==64).ok_or_else(||err("ERR_CONFIRM_REQUIRED","缺少有效确认令牌"))?;
 let h=format!("{:x}",Sha256::digest(tk.as_bytes()));let raw:Option<String>=connection(dir,false)?.query_row("SELECT preview_summary_json FROM confirm_tokens WHERE token_hash=? AND operation_type='restore' AND consumed_at IS NULL AND expires_at>datetime('now')",[h],|r|r.get(0)).optional()?;let plan:Value=serde_json::from_str(&raw.ok_or_else(||err("ERR_CONFIRM_REQUIRED","确认令牌不可用"))?).map_err(|_|err("ERR_DB_INCOMPATIBLE","损坏的预览记录"))?;
 if plan["mode"]!="isolated_trial"||plan.as_object().is_none_or(|o|o.len()!=6||!["backup_id","mode","job_id","bytes","sha256","identity"].iter().all(|k|o.contains_key(*k))){return Err(err("ERR_CONFIRM_REQUIRED","令牌不是本台账隔离试恢复；不适用于成果文件试验"))}
 let id=plan["backup_id"].as_str().ok_or_else(||err("ERR_CONFIRM_REQUIRED","令牌不适用于试恢复"))?;let job=plan["job_id"].as_str().ok_or_else(||err("ERR_CONFIRM_REQUIRED","令牌无任务"))?;
 let observed=observe(dir,id,job)?;
 consume(dir,"restore",tk,&observed,|t|{t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'isolated_trial_restore',?,1,'pending',?,datetime('now'),datetime('now'))",params![job,id,observed.to_string()])?;Ok(())})?;
 mark(dir,job,"in_progress","")?;
 if let Err(e)=materialize(dir,&observed){mark(dir,job,"failed",e.code)?;return Err(e)}
 mark(dir,job,"completed","")?;Ok(json!({"job_id":job,"mode":"isolated_trial","verified":true,"replaces_active_catalog":false}))},
 "journal.inspect_trial"=>{fields(p,&["job_id"])?;inspect(dir,p["job_id"].as_str().unwrap_or(""))},
 "journal.finalize_trial"=>{fields(p,&["job_id","confirm"])?;let job=p["job_id"].as_str().unwrap_or("");if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","请明确确认仅补记日志，不重新执行"))}
 let result=inspect(dir,job)?;if result["can_finalize"]!=true{return Err(err("ERR_STALE_REVISION","没有完整且待补记的试恢复副本；不重做、不覆盖"))}
 let mut c=connection(dir,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;if t.execute("UPDATE operation_journal SET status='completed',error_message='reconciled_verified_copy',updated_at=datetime('now') WHERE id=? AND operation_type='isolated_trial_restore' AND status IN ('pending','in_progress')",[job])?!=1{return Err(err("ERR_STALE_REVISION","任务状态已改变"))}
 t.execute("UPDATE backup_records SET trial_restore_ok=1 WHERE backup_scope='catalog' AND id=(SELECT restore_point_id FROM operation_journal WHERE id=?)",[job])?;t.commit()?;
 Ok(json!({"job_id":job,"finalized":true,"replayed":false}))},
 "journal.list"=>{fields(p,&[])?;let c=connection(dir,false)?;let mut st=c.prepare("SELECT id,operation_type,status,error_message FROM operation_journal ORDER BY created_at DESC,id")?;let jobs=st.query_map([],|r|{let status:String=r.get(2)?;Ok(json!({"id":r.get::<_,String>(0)?,"operation":r.get::<_,String>(1)?,"status":status,"needs_review":status=="pending"||status=="in_progress","error":r.get::<_,Option<String>>(3)?}))})?.collect::<rusqlite::Result<Vec<_>>>()?;Ok(json!({"jobs":jobs,"automatic_retry":false}))},
 _=>Err(err("ERR_VALIDATION","没有开放这个恢复操作"))}
}

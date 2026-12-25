//! Cross-process single metadata worker lease. Same physical ordinary catalog,
//! cooperating builds, authenticated Windows SID / local effective Unix uid.
//! Never inspects or stops arbitrary processes.
use super::*;
#[must_use]
pub struct Guard {
 #[cfg(windows)] _os:lpm_os_win::RuntimeGuard,
 #[cfg(target_os="linux")] _file:std::fs::File,
 digest:String
}
impl Guard{pub fn digest(&self)->&str{&self.digest}}
pub fn busy_error()->CoreError {err("ERR_METADATA_BUSY_OR_UNKNOWN","已有扫描/空间统计/成果备份工作，或工作锁无法核实；不会启动另一项。")}
pub fn acquire(data:&Path)->R<Guard>{
 let _c=connection(data,false)?;
 #[cfg(windows)]{
   let os=lpm_os_win::try_metadata_guard(data).map_err(|_|busy_error())?;
   let digest=os.lease_digest().to_owned();Ok(Guard{_os:os,digest})
 }
 #[cfg(target_os="linux")]{
   use std::os::unix::fs::{MetadataExt,OpenOptionsExt};
   let db=data.join(DB);
   let before=pandian_scanner::observe_item_identity(&db).ok_or_else(busy_error)?;
   let fd=std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_CLOEXEC).open(&db).map_err(|_|busy_error())?;
   let a=fd.metadata().map_err(|_|busy_error())?;
   let ident=json!({"volume_id":format!("dev-{:x}",a.dev()),"file_id":format!("{:x}",a.ino())});
   if !a.is_file()||a.nlink()!=1||ident!=before{return Err(busy_error())}
   // Rust File::try_lock uses the platform file lock on Linux, same as
   // existing segmented scan; does not take SQLite's transactional lock.
   fd.try_lock().map_err(|_|busy_error())?;
   if pandian_scanner::observe_item_identity(&db).as_ref()!=Some(&ident)||fd.metadata().map_err(|_|busy_error())?.nlink()!=1{return Err(busy_error())}
   let mut h=Sha256::new();h.update(b"Pandian metadata worker Linux protocol v1\0");h.update(unsafe{libc::geteuid()}.to_le_bytes());h.update(a.dev().to_le_bytes());h.update(a.ino().to_le_bytes());
   Ok(Guard{_file:fd,digest:format!("{:x}",h.finalize())})
 }
 #[cfg(not(any(target_os="linux",windows)))]{Err(busy_error())}
}
pub fn reject_space(c:&Connection)->R<()>{
 if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type IN ('space_analyze','backup') AND status IN ('queued','running','canceling','paused'))",[],|r|r.get::<_,bool>(0))?{Err(busy_error())}else{Ok(())}
}
pub fn reject_scan(c:&Connection)->R<()>{
 if c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_type='scan' AND status IN ('queued','running','canceling','paused'))",[],|r|r.get::<_,bool>(0))?{Err(busy_error())}else{Ok(())}
}

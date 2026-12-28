use super::{ProbeError,Path};

#[derive(Debug)]
pub enum LockError {
    UnsupportedPlatform,
    Busy,
    InvalidDataDirectory,
    Probe(ProbeError),
    Io(std::io::Error),
}
impl std::fmt::Display for LockError {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        match self {
            Self::UnsupportedPlatform=>f.write_str("Windows locking is unavailable on this platform"),
            Self::Busy=>f.write_str("another process already holds this lock"),
            Self::InvalidDataDirectory=>f.write_str("existing ordinary local directory required; lock file cannot be a link"),
            Self::Probe(e)=>write!(f,"could not verify data directory: {e}"),
            Self::Io(e)=>write!(f,"Windows lock failed: {e}"),
        }
    }
}
impl std::error::Error for LockError {}

#[must_use="the application handle keeps the singleton lock alive"]
pub struct InstanceGuard {
    #[cfg(windows)]
    pub(crate) desktop_identity: DesktopIdentity,
    #[cfg(windows)]
    handle:isize,
    #[cfg(not(windows))]
    _private:(),
}
#[must_use="retain this guard for the full long-operation transaction"]
pub struct OperationGuard {
    #[cfg(windows)]
    handle:isize,
    #[cfg(not(windows))]
    _private:(),
}

/// One per authenticated Windows user and physical data directory, across its sessions.
/// The guard owns a named mutex handle without taking thread-bound mutex ownership.
pub fn try_instance_mutex(directory:&Path)->Result<InstanceGuard,LockError> {
    #[cfg(windows)] {win::instance(directory)}
    #[cfg(not(windows))] {let _=directory;Err(LockError::UnsupportedPlatform)}
}

/// First-start default desktop window lock independent of any on-disk catalog.
pub fn try_default_window_mutex()->Result<InstanceGuard,LockError>{
    #[cfg(windows)] {win::default_instance(false)}
    #[cfg(not(windows))] {Err(LockError::UnsupportedPlatform)}
}

/// The normal package has a separate prospective window from qualification.
pub fn try_normal_default_window_mutex()->Result<InstanceGuard,LockError>{
    #[cfg(windows)] {win::default_instance(true)}
    #[cfg(not(windows))] {Err(LockError::UnsupportedPlatform)}
}

/// Immediate OS byte-range lock on a dedicated sentinel, not on SQLite or readers.
pub fn try_operation_lock(directory:&Path)->Result<OperationGuard,LockError> {
    #[cfg(windows)] {win::operation(directory)}
    #[cfg(not(windows))] {let _=directory;Err(LockError::UnsupportedPlatform)}
}

/// Catalogue-wide single foreground supervisor/reconciliation guard. The same
/// physical DB key is shared across all future versions and Windows sessions.
/// Retain through prepare, resume, wait, cleanup and the final DB transaction.
#[must_use]
pub struct RuntimeGuard {
    #[cfg(windows)] _instance:InstanceGuard,
    #[cfg(windows)] _directory:Vec<crate::native::ReadHandle>,
    #[cfg(windows)] _db:crate::native::ReadHandle,
    #[cfg(not(windows))] _private:(),
}
/// Independent long metadata scan/space lease; no thread ownership or
/// process handles to other applications. Key binds current SID and ordinary
/// physical catalog file, not a path or application version.
pub fn try_metadata_guard(directory:&Path)->Result<RuntimeGuard,LockError>{
    #[cfg(windows)] {win::metadata(directory)}
    #[cfg(not(windows))] {let _=directory;Err(LockError::UnsupportedPlatform)}
}
impl RuntimeGuard {
    pub fn lease_digest(&self)->&str{
        #[cfg(windows)] {&self._instance.desktop_identity.digest}
        #[cfg(not(windows))] {""}
    }
}
pub fn try_runtime_guard(directory:&Path)->Result<RuntimeGuard,LockError>{
    #[cfg(windows)] {win::runtime(directory)}
    #[cfg(not(windows))] {let _=directory;Err(LockError::UnsupportedPlatform)}
}

#[cfg(windows)]
pub(crate) struct DesktopIdentity{pub(crate) sid:String,pub(crate) digest:String}
#[cfg(windows)]
pub(crate) fn desktop_identity(dir:&Path)->Result<DesktopIdentity,LockError>{win::identity(dir)}
#[cfg(windows)]
pub(crate) fn default_window_identity(normal:bool)->Result<DesktopIdentity,LockError>{win::default_identity(normal)}
#[cfg(windows)]
pub(crate) fn peer_sid(pid:u32)->Result<String,LockError>{win::peer_sid(pid)}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::native::{guarded,ReadHandle};
    use sha2::{Digest,Sha256};
    use std::{io,mem::{size_of,zeroed},ptr::{null,null_mut}};
    use windows_sys::Win32::Foundation::{CloseHandle,GetLastError,LocalFree,SetLastError,
        ERROR_ALREADY_EXISTS,ERROR_LOCK_VIOLATION,ERROR_SHARING_VIOLATION,GENERIC_READ,GENERIC_WRITE,INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::{GetTokenInformation,TokenUser,TOKEN_QUERY,TOKEN_USER,SECURITY_ATTRIBUTES};
    use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW,ConvertStringSecurityDescriptorToSecurityDescriptorW};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW,GetFileInformationByHandle,LockFileEx,
        UnlockFileEx,BY_HANDLE_FILE_INFORMATION,FILE_ATTRIBUTE_DIRECTORY,FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT,FILE_SHARE_READ,FILE_SHARE_WRITE,FILE_READ_ATTRIBUTES,OPEN_EXISTING,LOCKFILE_EXCLUSIVE_LOCK,LOCKFILE_FAIL_IMMEDIATELY,OPEN_ALWAYS};
    use windows_sys::Win32::System::IO::OVERLAPPED;
    use windows_sys::Win32::System::{Threading::{CreateMutexW,GetCurrentProcess,GetCurrentProcessId,OpenProcess,OpenProcessToken,PROCESS_QUERY_LIMITED_INFORMATION},RemoteDesktop::ProcessIdToSessionId};

    fn err()->LockError {LockError::Io(io::Error::last_os_error())}
    fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
    struct Local(*mut core::ffi::c_void);
    impl Drop for Local {fn drop(&mut self){unsafe{LocalFree(self.0);}}}

    fn current_sid()->Result<String,LockError> {sid_for_handle(unsafe{GetCurrentProcess()})}
    pub(super) fn peer_sid(pid:u32)->Result<String,LockError>{
        // This PID comes only from the authenticated named-pipe endpoint query.
        let h=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid)};
        if h.is_null(){return Err(err());}
        sid_for_handle(ReadHandle(h).0)
    }
    fn sid_for_handle(process:windows_sys::Win32::Foundation::HANDLE)->Result<String,LockError> {
        let mut raw=null_mut();
        if unsafe{OpenProcessToken(process,TOKEN_QUERY,&mut raw)}==0{return Err(err());}
        let token=ReadHandle(raw);
        let mut needed=0;
        unsafe{GetTokenInformation(token.0,TokenUser,null_mut(),0,&mut needed);}
        if !(size_of::<TOKEN_USER>() as u32..=65_536).contains(&needed) {return Err(err());}
        // Allocate aligned storage for TOKEN_USER and its embedded SID.
        let mut buffer=vec![0usize;(needed as usize).div_ceil(size_of::<usize>())];
        if unsafe{GetTokenInformation(token.0,TokenUser,buffer.as_mut_ptr().cast(),needed,&mut needed)}==0 {return Err(err());}
        let info=unsafe{&*buffer.as_ptr().cast::<TOKEN_USER>()};
        let mut s=null_mut();
        if unsafe{ConvertSidToStringSidW(info.User.Sid,&mut s)}==0{return Err(err());}
        let _free=Local(s.cast());
        let mut end=0;
        while end<192 && unsafe{*s.add(end)}!=0{end+=1;}
        let text=String::from_utf16(unsafe{std::slice::from_raw_parts(s,end)}).map_err(|_|LockError::InvalidDataDirectory)?;
        if !text.starts_with("S-") || !text.as_bytes().iter().skip(2).all(|x|x.is_ascii_digit()||*x==b'-'){
            return Err(LockError::InvalidDataDirectory);
        }
        Ok(text)
    }

    pub(super) fn identity(dir:&Path)->Result<DesktopIdentity,LockError> {
        let (id,_parents,_,volume)=guarded(dir,true).map_err(LockError::Probe)?;
        if !id.is_directory||id.is_reparse_point||id.file_index==0{return Err(LockError::InvalidDataDirectory);}
        let sid=current_sid()?;
        let mut hash=Sha256::new();hash.update(b"Pandian M0 desktop singleton\0");
        hash.update(sid.as_bytes());hash.update([0]);hash.update(id.file_index.to_le_bytes());
        for c in volume.into_iter().take_while(|x|*x!=0){hash.update(c.to_le_bytes());}
        let digest=format!("{:x}",hash.finalize());
        Ok(DesktopIdentity{sid,digest})
    }
    pub(super) fn default_identity(normal:bool)->Result<DesktopIdentity,LockError>{
        let sid=current_sid()?;
        let mut session=0u32;
        if unsafe{ProcessIdToSessionId(GetCurrentProcessId(),&mut session)}==0{return Err(err());}
        let mut hash=Sha256::new();
        hash.update(if normal { b"Pandian normal default desktop window identity v1\0".as_slice() }
                    else { b"Pandian native V90 qualification default desktop window identity\0".as_slice() });
        hash.update(sid.as_bytes());hash.update([0]);hash.update(session.to_le_bytes());
        Ok(DesktopIdentity{sid,digest:format!("{:x}",hash.finalize())})
    }
    pub(super) fn default_instance(normal:bool)->Result<InstanceGuard,LockError>{
        let i=default_identity(normal)?;
        let name=format!(r"Local\LocalProjectManager-DefaultWindow-{}",i.digest);
        create_instance(i,&name)
    }
    pub(super) fn instance(dir:&Path)->Result<InstanceGuard,LockError> {
        let i=identity(dir)?;
        let name=format!(r"Global\LocalProjectManager-{}",i.digest);
        create_instance(i,&name)
    }
    fn create_instance(desktop_identity:DesktopIdentity, name:&str)->Result<InstanceGuard,LockError>{
        let name=wide(name);
        let sddl=wide(&format!("D:P(A;;GA;;;{})",desktop_identity.sid));
        let mut raw_descriptor=null_mut();
        if unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(),1,&mut raw_descriptor,null_mut())}==0{return Err(err());}
        let _free=Local(raw_descriptor);
        let security=SECURITY_ATTRIBUTES{nLength:size_of::<SECURITY_ATTRIBUTES>() as u32,
                                         lpSecurityDescriptor:raw_descriptor,bInheritHandle:0};
        unsafe{SetLastError(0)};
        let h=unsafe{CreateMutexW(&security,0,name.as_ptr())};
        if h.is_null(){return Err(err());}
        if unsafe{GetLastError()}==ERROR_ALREADY_EXISTS {
            unsafe{CloseHandle(h)};return Err(LockError::Busy);
        }
        Ok(InstanceGuard{handle:h as isize,desktop_identity})
    }
    pub(super) fn runtime(dir:&Path)->Result<RuntimeGuard,LockError>{physical(dir,false)}
    pub(super) fn metadata(dir:&Path)->Result<RuntimeGuard,LockError>{physical(dir,true)}
    fn physical(dir:&Path,metadata:bool)->Result<RuntimeGuard,LockError>{
        let (directory,anchors,mut path,volume)=guarded(dir,true).map_err(LockError::Probe)?;
        if !directory.is_directory||directory.is_reparse_point{return Err(LockError::InvalidDataDirectory)}
        if path.last()!=Some(&(b'\\' as u16)){path.push(b'\\' as u16);}
        path.extend(wide("catalog.sqlite3"));
        // Keep the exact ordinary DB handle without DELETE sharing so nobody
        // can replace this path while the lease is held. READ/WRITE sharing
        // permits SQLite's own normal content transactions.
        let raw=unsafe{CreateFileW(path.as_ptr(),FILE_READ_ATTRIBUTES,FILE_SHARE_READ|FILE_SHARE_WRITE,null(),OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT,null_mut())};
        if raw==INVALID_HANDLE_VALUE{return Err(err())}
        let db=ReadHandle(raw);
        let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{zeroed()};
        if unsafe{GetFileInformationByHandle(raw,&mut info)}==0{return Err(err())}
        let file_index=(u64::from(info.nFileIndexHigh)<<32)|u64::from(info.nFileIndexLow);
        if file_index==0||info.dwVolumeSerialNumber!=directory.volume_serial||info.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)!=0||info.nNumberOfLinks!=1{return Err(LockError::InvalidDataDirectory)}
        let sid=current_sid()?;
        let mut h=Sha256::new();h.update(if metadata{b"Pandian metadata worker lease protocol v1\0".as_slice()}else{b"Pandian runtime supervisor lease protocol v1\0".as_slice()});h.update(sid.as_bytes());h.update([0]);h.update(file_index.to_le_bytes());for c in volume.into_iter().take_while(|x|*x!=0){h.update(c.to_le_bytes());}
        let digest=format!("{:x}",h.finalize());
        let name=if metadata{format!(r"Global\LocalProjectManager-MetadataWorker-{}",digest)}else{format!(r"Global\LocalProjectManager-RuntimeSupervisor-{}",digest)};
        let instance=create_instance(DesktopIdentity{sid,digest},&name)?;
        Ok(RuntimeGuard{_instance:instance,_directory:anchors,_db:db})
    }
    pub(super) fn operation(dir:&Path)->Result<OperationGuard,LockError> {
        let (id,_parents,mut path,_)=guarded(dir,true).map_err(LockError::Probe)?;
        if !id.is_directory||id.is_reparse_point{return Err(LockError::InvalidDataDirectory);}
        if path.last()!=Some(&(b'\\' as u16)){path.push(b'\\' as u16);}
        path.extend(wide(".lpm-write.lock"));
        // No truncation and no write to contents. No FILE_SHARE_DELETE prevents replacing
        // the sentinel while cooperating applications hold a handle to it.
        let h=unsafe{CreateFileW(path.as_ptr(),GENERIC_READ|GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,
            null(),OPEN_ALWAYS,FILE_FLAG_OPEN_REPARSE_POINT,null_mut())};
        if h==INVALID_HANDLE_VALUE{
            return Err(if unsafe{GetLastError()}==ERROR_SHARING_VIOLATION{LockError::Busy}else{err()});
        }
        let owner=ReadHandle(h);
        let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{zeroed()};
        if unsafe{GetFileInformationByHandle(h,&mut info)}==0{return Err(err());}
        if info.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)!=0 || info.nNumberOfLinks!=1{
            return Err(LockError::InvalidDataDirectory);
        }
        let mut offset:OVERLAPPED=unsafe{zeroed()};
        if unsafe{LockFileEx(h,LOCKFILE_EXCLUSIVE_LOCK|LOCKFILE_FAIL_IMMEDIATELY,0,1,0,&mut offset)}==0{
            return Err(if unsafe{GetLastError()}==ERROR_LOCK_VIOLATION{LockError::Busy}else{err()});
        }
        std::mem::forget(owner);
        Ok(OperationGuard{handle:h as isize})
    }
    impl Drop for InstanceGuard{fn drop(&mut self){unsafe{CloseHandle(self.handle as _);}}}
    impl Drop for OperationGuard{fn drop(&mut self){
        let mut offset:OVERLAPPED=unsafe{zeroed()};
        unsafe{UnlockFileEx(self.handle as _,0,1,0,&mut offset);CloseHandle(self.handle as _);}
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn transferable<T:Send+Sync>(){}
    #[test]
    fn guards_can_be_retained_by_desktop_context(){
        transferable::<InstanceGuard>();transferable::<OperationGuard>();
    }
    #[cfg(not(windows))]
    #[test]
    fn unsupported_is_explicit() {
        let p=Path::new("/tmp");
        assert!(matches!(try_instance_mutex(p),Err(LockError::UnsupportedPlatform)));
        assert!(matches!(try_default_window_mutex(),Err(LockError::UnsupportedPlatform)));
        assert!(matches!(try_operation_lock(p),Err(LockError::UnsupportedPlatform)));
    }
}

#[cfg(all(test,windows))]
mod process_tests{
    use super::*;
    use std::{fs,process::{Command,Stdio},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
    const ENV:&str="LPM_SYNTHETIC_LOCK_FIXTURE";
    #[test]
    fn lock_holding_child(){
        let Some(f)=std::env::var_os(ENV) else{return;};
        let dir=std::path::PathBuf::from(f);
        let _instance=try_instance_mutex(&dir).unwrap();
        let _operation=try_operation_lock(&dir).unwrap();
        fs::write(dir.join("locks-acquired"),b"fixture").unwrap();
        thread::sleep(Duration::from_secs(15));
    }
    #[test]
    fn two_processes_compete_readers_stay_live_and_abnormal_exit_releases(){
        let unique=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("pandian-lock-{}-{unique}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("ledger-fixture"),b"never change").unwrap();
        let mut child=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","locks::process_tests::lock_holding_child"])
            .env(ENV,&dir).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        let deadline=Instant::now()+Duration::from_secs(8);
        while !dir.join("locks-acquired").exists()&&Instant::now()<deadline{
            if child.try_wait().unwrap().is_some(){break;}
            thread::sleep(Duration::from_millis(30));
        }
        let ready=dir.join("locks-acquired").exists();
        let instance_busy=matches!(try_instance_mutex(&dir),Err(LockError::Busy));
        let operation_busy=matches!(try_operation_lock(&dir),Err(LockError::Busy));
        let read=fs::read(dir.join("ledger-fixture")).unwrap();
        let _=child.kill();let _=child.wait();
        let acquired=(try_instance_mutex(&dir).is_ok(),try_operation_lock(&dir).is_ok());
        let _=fs::remove_dir_all(&dir);
        assert!(ready&&instance_busy&&operation_busy);
        assert_eq!(read,b"never change");
        assert_eq!(acquired,(true,true));
    }
}

#[cfg(all(test,windows))]
#[test]
fn normal_prospective_window_does_not_share_qualification_identity() {
    let normal=default_window_identity(true).unwrap();
    let qualification=default_window_identity(false).unwrap();
    assert_eq!(normal.sid,qualification.sid);
    assert_ne!(normal.digest,qualification.digest);
    assert_eq!(normal.digest,default_window_identity(true).unwrap().digest);
}

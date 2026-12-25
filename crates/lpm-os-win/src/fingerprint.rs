//! Local identity evidence for a Child created by the caller. No external process enumeration,
//! arbitrary PID command-line query, remote memory reads, launch, stop, or control method.
use super::ProbeError;
use std::process::Child;
#[derive(Clone,Eq,PartialEq)]
pub struct ProcessFingerprint { pid:u32, created:u64, command_digest:[u8;32] }
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum IdentityDecision { Matches, Different, Unknown }
impl ProcessFingerprint{
    pub fn from_record(pid:u32, created:u64, digest: [u8;32])->Option<Self> {
        if pid==0||created==0||digest==[0;32]{return None}
        Some(Self{pid,created,command_digest:digest})
    }
    /// Trusted ledger write path only in future. Never diagnostic/export by default.
    pub fn ledger_parts(&self)->(u32,u64,[u8;32]){(self.pid,self.created,self.command_digest)}
    pub fn compare(&self,seen:Option<&Self>)->IdentityDecision {
        match seen {None=>IdentityDecision::Unknown,Some(x) if x==self=>IdentityDecision::Matches,Some(_)=>IdentityDecision::Different}
    }
}
/// Does not reopen a PID, and never returns argument contents. Missing information stays unknown.
pub fn fingerprint_child(child:&Child)->Result<ProcessFingerprint,ProbeError>{
    #[cfg(windows)] {win::inspect(child)}
    #[cfg(not(windows))] {let _=child;Err(ProbeError::UnsupportedPlatform)}
}
#[cfg(windows)]
pub(crate) mod win{
    use super::*;
    use std::{ffi::c_void,io,mem::size_of,os::windows::io::AsRawHandle,ptr::null_mut};
    use windows_sys::Win32::{Foundation::{FILETIME,HANDLE,WAIT_TIMEOUT},System::{LibraryLoader::{GetModuleHandleW,GetProcAddress},Threading::{GetProcessId,GetProcessTimes,WaitForSingleObject}}};
    use windows_sys::Wdk::System::Threading::ProcessCommandLineInformation;
    use sha2::{Sha256,Digest};
    type Query=unsafe extern "system" fn(HANDLE,i32,*mut c_void,u32,*mut u32)->i32;
    #[repr(C)]struct TextHeader{len:u16,capacity:u16,data:*mut u16}
    struct PrivateBuffer(Vec<usize>);
    impl Drop for PrivateBuffer{fn drop(&mut self){for v in &mut self.0{unsafe{std::ptr::write_volatile(v,0)}}}}
    fn bad()->ProbeError{ProbeError::Io(io::Error::new(io::ErrorKind::InvalidData,"owned-process fingerprint unavailable"))}
    pub(super)fn inspect(child:&Child)->Result<ProcessFingerprint,ProbeError>{
        inspect_handle(child.as_raw_handle(),child.id())
    }
    pub(crate)fn inspect_handle(h:HANDLE,expected_pid:u32)->Result<ProcessFingerprint,ProbeError>{
        let pid=unsafe{GetProcessId(h)};if pid==0||pid!=expected_pid||unsafe{WaitForSingleObject(h,0)}!=WAIT_TIMEOUT{return Err(bad())}
        let (mut created,mut exited,mut kernel,mut user)=(FILETIME::default(),FILETIME::default(),FILETIME::default(),FILETIME::default());
        if unsafe{GetProcessTimes(h,&mut created,&mut exited,&mut kernel,&mut user)}==0{return Err(bad())}
        let ticks=((created.dwHighDateTime as u64)<<32)|created.dwLowDateTime as u64;
        // lpExitTime is unspecified while alive. Use this retained handle's wait state.
        if ticks==0{return Err(bad())}
        let module:Vec<_>="ntdll.dll".encode_utf16().chain(Some(0)).collect();
        // System module already resident. Never load from a working directory or try another provider.
        let ntdll=unsafe{GetModuleHandleW(module.as_ptr())};if ntdll.is_null(){return Err(bad())}
        let proc=unsafe{GetProcAddress(ntdll,c"NtQueryInformationProcess".as_ptr().cast())}.ok_or_else(bad)?;
        let query:Query=unsafe{std::mem::transmute(proc)};
        let mut needed=0u32;
        let status=unsafe{query(h,ProcessCommandLineInformation,null_mut(),0,&mut needed)};
        if status>=0|| !(size_of::<TextHeader>()..=131072).contains(&(needed as usize)){return Err(bad())}
        let mut storage=PrivateBuffer(vec![0usize;(needed as usize).div_ceil(size_of::<usize>())]);
        let base=storage.0.as_mut_ptr().cast::<u8>();let mut returned=0u32;
        if unsafe{query(h,ProcessCommandLineInformation,base.cast(),needed,&mut returned)}<0||returned>needed||returned<(size_of::<TextHeader>() as u32){return Err(bad())}
        let head=unsafe{base.cast::<TextHeader>().read_unaligned()};
        if head.len==0||head.len%2!=0||head.len>head.capacity||head.data.is_null(){return Err(bad())}
        let offset=(head.data as usize).checked_sub(base as usize).ok_or_else(bad)?;
        if offset<size_of::<TextHeader>()||offset.checked_add(head.len as usize).is_none_or(|end|end>returned as usize){return Err(bad())}
        // Use our own buffer, not a pointer in any foreign address space. No raw text escapes.
        let bytes=unsafe{std::slice::from_raw_parts(base.add(offset),head.len as usize)};
        let mut hash=Sha256::new();hash.update(b"pandian-native/cmdline/utf16le/v1\0");hash.update(bytes);
        // The owned process can exit while the query is in flight. The sampled identity
        // is never permission to control it; reject an already signalled handle.
        if unsafe{WaitForSingleObject(h,0)}!=WAIT_TIMEOUT{return Err(bad())}
        ProcessFingerprint::from_record(pid,ticks,hash.finalize().into()).ok_or_else(bad)
    }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn rejects_reused_pid_and_same_pid_different_signature(){
  let base=ProcessFingerprint::from_record(4321,123,[8;32]).unwrap();
  for (pid,t,d) in [(4321,124,8),(9999,123,8),(4321,123,9)] {
    let x=ProcessFingerprint::from_record(pid,t,[d;32]).unwrap();assert_eq!(base.compare(Some(&x)),IdentityDecision::Different);
  }
  assert_eq!(base.compare(Some(&base)),IdentityDecision::Matches);assert_eq!(base.compare(None),IdentityDecision::Unknown);
 }
 #[test]fn unknown_never_reconnects(){for (p,t,h) in [(0,10,1),(5,0,1),(5,10,0)]{assert!(ProcessFingerprint::from_record(p,t,[h;32]).is_none())}}
 #[cfg(windows)]
 #[test]fn owned_synthetic_sleep_only(){if std::env::var_os("PANDIAN_VERIFY_OWNED_SLEEP").is_some(){std::thread::sleep(std::time::Duration::from_secs(10))}}
 #[cfg(windows)]
 #[test]fn owned_fixture_os_observes_commandline_distinct_arguments(){
  use std::process::{Command,Stdio};use std::thread;use std::time::Duration;
  let mut digests=vec![];
  // Rust test harness accepts the same test filter before or after --exact; both start identical child logic.
  for args in [vec!["--exact","fingerprint::tests::owned_synthetic_sleep_only"],vec!["fingerprint::tests::owned_synthetic_sleep_only","--exact"]]{
   let mut child=Command::new(std::env::current_exe().unwrap()).args(args).env("PANDIAN_VERIFY_OWNED_SLEEP","1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
   thread::sleep(Duration::from_millis(100));
   let observed=fingerprint_child(&child);let second=fingerprint_child(&child);
   let _=child.kill();let _=child.wait();
   let a=observed.unwrap();assert_eq!(a.pid,child.id());assert_eq!(a.compare(second.as_ref().ok()),IdentityDecision::Matches);
   digests.push(a.command_digest);
  }assert_ne!(digests[0],digests[1]);
 }
}

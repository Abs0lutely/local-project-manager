//! Windows-only bounded own-process supervision. No arbitrary PID import.
use super::{native,ProbeError,fingerprint::ProcessFingerprint};
use std::{path::{Path,PathBuf},ptr::{null,null_mut},mem::{size_of,zeroed},time::{Duration,Instant}};
use windows_sys::Win32::{Foundation::{HANDLE,CloseHandle,WAIT_OBJECT_0,WAIT_TIMEOUT},
 System::{JobObjects::{CreateJobObjectW,SetInformationJobObject,IsProcessInJob,TerminateJobObject,QueryInformationJobObject,JobObjectExtendedLimitInformation,JobObjectBasicAccountingInformation,JOBOBJECT_EXTENDED_LIMIT_INFORMATION,JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE},
 Threading::{CreateProcessW,ResumeThread,TerminateProcess,WaitForSingleObject,GetExitCodeProcess,PROCESS_INFORMATION,STARTUPINFOEXW,CREATE_SUSPENDED,CREATE_NO_WINDOW,CREATE_UNICODE_ENVIRONMENT,EXTENDED_STARTUPINFO_PRESENT,InitializeProcThreadAttributeList,UpdateProcThreadAttribute,DeleteProcThreadAttributeList,LPPROC_THREAD_ATTRIBUTE_LIST,PROC_THREAD_ATTRIBUTE_JOB_LIST,QueryFullProcessImageNameW},
 SystemInformation::GetSystemWindowsDirectoryW}};
fn last()->ProbeError{ProbeError::Io(std::io::Error::last_os_error())}
fn missing()->ProbeError{ProbeError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData,"owned suspended process could not be verified"))}
struct Handle(HANDLE);
impl Drop for Handle{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
struct AttributeList{_storage:Vec<usize>,raw:LPPROC_THREAD_ATTRIBUTE_LIST}
impl AttributeList{
 fn new(job:&HANDLE,inherit:Option<&[HANDLE;2]>)->Result<Self,ProbeError>{
  let count=if inherit.is_some(){2}else{1};
  let mut bytes=0usize;unsafe{InitializeProcThreadAttributeList(null_mut(),count,0,&mut bytes);}
  if bytes==0||bytes>65536{return Err(missing())}
  let mut storage=vec![0usize;bytes.div_ceil(size_of::<usize>())];
  let raw=storage.as_mut_ptr().cast();
  if unsafe{InitializeProcThreadAttributeList(raw,count,0,&mut bytes)}==0{return Err(last())}
  let list=Self{_storage:storage,raw};
  if unsafe{UpdateProcThreadAttribute(raw,0,PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,(job as *const HANDLE).cast(),size_of::<HANDLE>(),null_mut(),null())}==0{return Err(last())}
  if let Some(handles)=inherit{
   use windows_sys::Win32::System::Threading::PROC_THREAD_ATTRIBUTE_HANDLE_LIST;
   if unsafe{UpdateProcThreadAttribute(raw,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,handles.as_ptr().cast(),size_of::<[HANDLE;2]>(),null_mut(),null_mut())}==0{return Err(last())}
  }
  Ok(list)
 }
}
impl Drop for AttributeList{fn drop(&mut self){unsafe{DeleteProcThreadAttributeList(self.raw)}}}
fn minimal_environment()->Result<Vec<u16>,ProbeError>{
 let mut buf=vec![0u16;32768];let n=unsafe{GetSystemWindowsDirectoryW(buf.as_mut_ptr(),buf.len() as u32)} as usize;
 if n==0||n>=buf.len(){return Err(last())}
 let dir=String::from_utf16(&buf[..n]).map_err(|_|missing())?;
 if dir.chars().any(char::is_control){return Err(missing())}
 Ok(format!("SystemRoot={dir}\0WINDIR={dir}\0\0").encode_utf16().collect())
}
// Hold ordinary path ancestors and exact leaves against normal writes/deletes.
// This is not a security sandbox against administrator tampering.
pub struct LaunchPins{_guards:Vec<native::ReadHandle>}
impl LaunchPins{
 pub fn new(files:&[&Path],dirs:&[&Path])->Result<Self,ProbeError>{
  let mut guards=Vec::new();
  for (p,dir) in files.iter().map(|p|(*p,false)).chain(dirs.iter().map(|p|(*p,true))){
   let(i,g,_,_)=native::guarded(p,dir)?;
   if i.is_reparse_point||i.is_directory!=dir{return Err(ProbeError::InvalidLocalAbsolutePath)}
   guards.extend(g);
  }Ok(Self{_guards:guards})
 }
}
// CRT argv quoting; explicit lpApplicationName, no shell.
fn quote(s:&str)->String{
 let mut out=String::from("\"");let mut slashes=0;
 for c in s.chars(){if c=='\\'{slashes+=1;continue}if c=='"'{out.extend(std::iter::repeat_n('\\',slashes*2+1));out.push('"')}else{out.extend(std::iter::repeat_n('\\',slashes));out.push(c)}slashes=0;}
 out.extend(std::iter::repeat_n('\\',slashes*2));out.push('"');out
}
#[derive(Debug)]pub struct SupervisionError{pub stage:&'static str,pub source:ProbeError,pub cleanup_verified:Option<bool>}
fn launch_at<T>(stage:&'static str,r:Result<T,ProbeError>)->Result<T,SupervisionError>{r.map_err(|source|SupervisionError{stage,source,cleanup_verified:None})}
#[cfg(feature="qualify-stdout")]
#[path="supervised_capture_fixture.rs"] mod capture_fixture;
#[cfg(feature="qualify-stdout")] pub use capture_fixture::CapturePoll;
pub struct Suspended{#[cfg(feature="qualify-stdout")] capture:Option<capture_fixture::Capture>,process:Handle,thread:Handle,job:Handle,assigned:bool,resumed:bool,cleaned:bool,fingerprint:Option<ProcessFingerprint>,_pins:LaunchPins}
#[derive(Debug,Clone,Copy)]pub struct Completion{pub exit_code:Option<u32>,pub timed_out:bool,pub cleanup_verified:bool}
impl Suspended{
 pub fn create(command:&Path,args:&[String],cwd:&Path,pins:LaunchPins)->Result<Self,SupervisionError>{
  Self::create_inner(command,args,cwd,pins, false)
 }
 // Isolated qualification-only adapter. Do not expose through product IPC;
 // arbitrary other threads launching broad-inheritance children cannot be
 // present in this dedicated binary during the inheritable-handle window.
 #[cfg(feature="qualify-stdout")]
 pub fn create_capture_for_qualification(mode:&str)->Result<Self,SupervisionError>{
  if !matches!(mode,"stdout"|"stderr"|"wrong"|"quiet"|"exit"|"overflow"|"tree"|"closed"|"write_closed"){return launch_at("qualification_mode",Err(missing()))}
  let ex=launch_at("qualification_self",std::env::current_exe().map_err(ProbeError::Io))?;
  if !ex.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.eq_ignore_ascii_case("pandian-qualify-owned-stdout.exe")){return launch_at("qualification_self",Err(missing()))}
  let dir=launch_at("qualification_cwd",ex.parent().ok_or_else(missing))?;
  let pins=launch_at("qualification_pins",LaunchPins::new(&[&ex],&[dir]))?;
  Self::create_inner(&ex,&["--fixture".into(),mode.into()],dir,pins,true)
 }
 fn create_inner(command:&Path,args:&[String],cwd:&Path,pins:LaunchPins,capture:bool)->Result<Self,SupervisionError>{
  let cmd=launch_at("command",command.to_str().ok_or_else(missing))?;
  if !cmd.to_ascii_lowercase().ends_with(".exe")||cmd.contains('"')||cmd.chars().any(char::is_control)||args.iter().any(|s|s.chars().any(char::is_control)){return launch_at("command",Err(missing()))}
  let(image,_,mut application,_)=launch_at("image_pin",native::guarded(command,false))?;application.push(0);
  let(_,_,mut directory,_)=launch_at("cwd_pin",native::guarded(cwd,true))?;directory.push(0);
  let line=std::iter::once(quote(cmd)).chain(args.iter().map(|s|quote(s))).collect::<Vec<_>>().join(" ");
  let mut wide:Vec<u16>=line.encode_utf16().chain(Some(0)).collect();if wide.len()>32767{return launch_at("command_length",Err(missing()))}
  let job=unsafe{CreateJobObjectW(null(),null())};if job.is_null(){return launch_at("create_job",Err(last()))}let job=Handle(job);
  let mut config:JOBOBJECT_EXTENDED_LIMIT_INFORMATION=unsafe{zeroed()};config.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
  if unsafe{SetInformationJobObject(job.0,JobObjectExtendedLimitInformation,(&config as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)}==0{return launch_at("job_policy",Err(last()))}
  // Assign in creation itself to remove the conventional suspended/assign crash gap.
  #[cfg(feature="qualify-stdout")] let pipes=if capture{Some(launch_at("capture_pipe_setup",capture_fixture::PipeSetup::new(&job))?)}else{None};
  #[cfg(feature="qualify-stdout")] let inherit=pipes.as_ref().map(|p|p.handles());
  #[cfg(not(feature="qualify-stdout"))] let inherit:Option<[HANDLE;2]>=None;
  #[cfg(not(feature="qualify-stdout"))] if capture{return launch_at("capture_disabled",Err(missing()))}
  let attrs=launch_at("creation_job_attribute",AttributeList::new(&job.0,inherit.as_ref()))?;let env=launch_at("minimal_environment",minimal_environment())?;
  let mut si:STARTUPINFOEXW=unsafe{zeroed()};si.StartupInfo.cb=size_of::<STARTUPINFOEXW>() as u32;si.lpAttributeList=attrs.raw;
  #[cfg(feature="qualify-stdout")] if let Some(p)=&pipes{p.configure(&mut si);}
  let inherit_enabled=i32::from(inherit.is_some());
  let mut pi:PROCESS_INFORMATION=unsafe{zeroed()};
  if unsafe{CreateProcessW(application.as_ptr(),wide.as_mut_ptr(),null(),null(),inherit_enabled,CREATE_SUSPENDED|CREATE_NO_WINDOW|CREATE_UNICODE_ENVIRONMENT|EXTENDED_STARTUPINFO_PRESENT,env.as_ptr().cast(),directory.as_ptr(),&si.StartupInfo,&mut pi)}==0{return launch_at("create_suspended_with_job",Err(last()))}
  // The child-only duplicates and original unused pipe ends are closed
  // before any resumed user-mode execution or readiness observation.
  drop(attrs);
  #[cfg(feature="qualify-stdout")] let capture=pipes.map(|p|p.into_capture());
  let mut own=Self{#[cfg(feature="qualify-stdout")] capture,process:Handle(pi.hProcess),thread:Handle(pi.hThread),job,assigned:false,resumed:false,cleaned:false,fingerprint:None,_pins:pins};
  let verified=(||->Result<ProcessFingerprint,SupervisionError>{
  let mut inside=0;if unsafe{IsProcessInJob(own.process.0,own.job.0,&mut inside)}==0||inside==0{return launch_at("verify_job_membership",Err(missing()))}own.assigned=true;
  let mut seen=vec![0u16;32768];let mut n=seen.len() as u32;
  if unsafe{QueryFullProcessImageNameW(own.process.0,0,seen.as_mut_ptr(),&mut n)}==0||n==0||n as usize>=seen.len(){return launch_at("query_image",Err(missing()))}
  let actual=PathBuf::from(launch_at("query_image",String::from_utf16(&seen[..n as usize]).map_err(|_|missing()))?);
  if launch_at("verify_image",native::guarded(&actual,false))?.0!=image{return launch_at("verify_image",Err(missing()))}
  let f=launch_at("fingerprint",super::fingerprint::win::inspect_handle(own.process.0,pi.dwProcessId))?;
  use sha2::{Digest,Sha256};let mut digest=Sha256::new();digest.update(b"pandian-native/cmdline/utf16le/v1\0");for x in line.encode_utf16(){digest.update(x.to_le_bytes())}
  let expected:[u8;32]=digest.finalize().into();if f.ledger_parts().2!=expected{return launch_at("command_fingerprint",Err(missing()))}Ok(f)
  })();
  let f=match verified{Ok(f)=>f,Err(mut e)=>{e.cleanup_verified=Some(own.abort());return Err(e)}};
  own.fingerprint=Some(f);Ok(own)
 }
 pub fn identity(&self)->&ProcessFingerprint{self.fingerprint.as_ref().expect("verified before return")}
 #[cfg(feature="qualify-stdout")]
 fn capture_owner_live(&self)->Result<bool,ProbeError>{
  if !self.resumed||self.cleaned||!self.assigned{return Ok(false)}
  match unsafe{WaitForSingleObject(self.process.0,0)} {
   WAIT_OBJECT_0=>return Ok(false),WAIT_TIMEOUT=>{},_=>return Err(last()),
  }
  let mut inside=0;if unsafe{IsProcessInJob(self.process.0,self.job.0,&mut inside)}==0||inside==0{return Err(missing())}
  let old=self.identity();let now=super::fingerprint::win::inspect_handle(self.process.0,old.ledger_parts().0)?;
  Ok(now.ledger_parts()==old.ledger_parts()&&unsafe{WaitForSingleObject(self.process.0,0)}==WAIT_TIMEOUT)
 }
 #[cfg(feature="qualify-stdout")]
 pub fn capture_live(&self)->Result<bool,ProbeError>{
  if !self.capture_owner_live()?{return Ok(false)}
  self.capture.as_ref().ok_or_else(missing)?.open_quiet()
 }
 #[cfg(feature="qualify-stdout")]
 pub fn read_capture(&mut self)->Result<CapturePoll,ProbeError>{
  if !self.capture_owner_live()?{return Ok(CapturePoll::RootUnavailable)}
  self.capture.as_mut().ok_or_else(missing)?.read()
 }
 pub fn resume(&mut self)->Result<(),ProbeError>{
  if !self.assigned||self.resumed||self.cleaned{return Err(missing())}
  if unsafe{ResumeThread(self.thread.0)}!=1{return Err(last())}self.resumed=true;Ok(())
 }
 pub fn wait_bounded(&mut self,ms:u32)->Result<Completion,ProbeError>{
  if !self.resumed||self.cleaned||ms==0||ms>30_000{return Err(missing())}
  let status=unsafe{WaitForSingleObject(self.process.0,ms)};let mut code=0u32;
  if status!=WAIT_OBJECT_0&&status!=WAIT_TIMEOUT{return Err(last())}
  let cleanup_verified=self.abort();
  // For a naturally exited root, its retained process handle must still signal
  // before the true exit code can be read. A timeout never masquerades as 259.
  let exit=if status==WAIT_OBJECT_0&&unsafe{WaitForSingleObject(self.process.0,0)}==WAIT_OBJECT_0{
    if unsafe{GetExitCodeProcess(self.process.0,&mut code)}==0{return Err(last())}Some(code)
  }else{None};
  Ok(Completion{exit_code:exit,timed_out:status==WAIT_TIMEOUT,cleanup_verified})
 }
 pub fn abort(&mut self)->bool{
  if self.cleaned{return true}
  if !self.assigned{unsafe{TerminateProcess(self.process.0,1);}self.cleaned=unsafe{WaitForSingleObject(self.process.0,2000)}==WAIT_OBJECT_0;return self.cleaned}
  unsafe{TerminateJobObject(self.job.0,1);}
  let deadline=Instant::now()+Duration::from_secs(2);
  while Instant::now()<deadline{
   let mut acc:JOBOBJECT_BASIC_ACCOUNTING_INFORMATION=unsafe{zeroed()};
   if unsafe{QueryInformationJobObject(self.job.0,JobObjectBasicAccountingInformation,(&mut acc as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,null_mut())}!=0&&acc.ActiveProcesses==0&&unsafe{WaitForSingleObject(self.process.0,0)}==WAIT_OBJECT_0{self.cleaned=true;return true}
   std::thread::sleep(Duration::from_millis(20));
  }false
 }
}
impl Drop for Suspended{fn drop(&mut self){let _=self.abort();}}
#[cfg(test)]mod tests{use super::*;#[test]fn literal_crt_arguments(){assert_eq!(quote(""),"\"\"");assert_eq!(quote("a b"),"\"a b\"");assert_eq!(quote("a\\\"b"),"\"a\\\\\\\"b\"");assert_eq!(quote("x\\"),"\"x\\\\\"");}}

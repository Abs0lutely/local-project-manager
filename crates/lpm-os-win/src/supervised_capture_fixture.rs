//! Qualification-only, single-reader pipe transport attached at creation.
//! No arbitrary process, path, PID, queue, output persistence or external
//! receiver. Parent reader and Job are non-inheritable; the two inheritable
//! duplicates are temporary and are restricted via HANDLE_LIST in the
//! solitary qualification executable (no concurrently broad inherit spawn).
use super::{Handle,last,missing};
use crate::ProbeError;
use std::{ptr::{null,null_mut}};
use windows_sys::Win32::{Foundation::{HANDLE,GetHandleInformation,HANDLE_FLAG_INHERIT,DuplicateHandle,DUPLICATE_SAME_ACCESS,ERROR_BROKEN_PIPE,ERROR_PIPE_NOT_CONNECTED},
 Storage::FileSystem::ReadFile,
 System::{Pipes::{CreatePipe,PeekNamedPipe},Threading::{GetCurrentProcess,STARTUPINFOEXW,STARTF_USESTDHANDLES}}};
const BLOCK:usize=4096;
fn inherit(h:HANDLE,expected:bool)->Result<(),ProbeError>{
 let mut flags=0u32;if unsafe{GetHandleInformation(h,&mut flags)}==0{return Err(last())}
 if (flags&HANDLE_FLAG_INHERIT!=0)!=expected{return Err(missing())}Ok(())
}
fn pipe()->Result<(Handle,Handle),ProbeError>{
 let(mut r,mut w)=(null_mut(),null_mut());
 // NULL attributes: both original handles are non-inheritable.
 if unsafe{CreatePipe(&mut r,&mut w,null(),BLOCK as u32)}==0{return Err(last())}
 let(r,w)=(Handle(r),Handle(w));inherit(r.0,false)?;inherit(w.0,false)?;Ok((r,w))
}
fn child_copy(h:HANDLE)->Result<Handle,ProbeError>{
 let proc=unsafe{GetCurrentProcess()};let mut out=null_mut();
 if unsafe{DuplicateHandle(proc,h,proc,&mut out,0,1,DUPLICATE_SAME_ACCESS)}==0{return Err(last())}
 let out=Handle(out);inherit(out.0,true)?;Ok(out)
}
pub(super)struct PipeSetup{parent:Handle,stdin:Handle,stdout:Handle}
impl PipeSetup{
 pub(super)fn new(job:&Handle)->Result<Self,ProbeError>{
  inherit(job.0,false)?;
  let(read,write)=pipe()?;let(stdout_read,stdout_write)=(read,write);
  let(stdin_read,stdin_write)=pipe()?;
  let stdout=child_copy(stdout_write.0)?;let stdin=child_copy(stdin_read.0)?;
  // Child stdin is a valid handle with immediate EOF, not any user input.
  drop(stdout_write);drop(stdin_read);drop(stdin_write);
  if stdout.0==stdin.0||stdout.0==stdout_read.0||stdin.0==stdout_read.0||stdout.0==job.0||stdin.0==job.0{return Err(missing())}
  Ok(Self{parent:stdout_read,stdin,stdout})
 }
 pub(super)fn handles(&self)->[HANDLE;2]{[self.stdin.0,self.stdout.0]}
 pub(super)fn configure(&self,si:&mut STARTUPINFOEXW){
  si.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
  si.StartupInfo.hStdInput=self.stdin.0;si.StartupInfo.hStdOutput=self.stdout.0;si.StartupInfo.hStdError=self.stdout.0;
 }
 pub(super)fn into_capture(self)->Capture{let Self{parent,stdin,stdout}=self;drop(stdin);drop(stdout);Capture{parent,closed:false}}
}
#[derive(PartialEq,Eq)]pub enum CapturePoll{Data(Vec<u8>),Quiet,Closed,RootUnavailable}
pub(super)struct Capture{parent:Handle,closed:bool}
impl Capture{
 fn available(&self)->Result<Option<u32>,ProbeError>{
  if self.closed{return Ok(None)}let mut available=0u32;
  if unsafe{PeekNamedPipe(self.parent.0,null_mut(),0,null_mut(),&mut available,null_mut())}==0{
   let e=std::io::Error::last_os_error();
   if matches!(e.raw_os_error(),Some(n) if n==ERROR_BROKEN_PIPE as i32||n==ERROR_PIPE_NOT_CONNECTED as i32){return Ok(None)}
   return Err(ProbeError::Io(e))
  }
  Ok(Some(available))
 }
 // On Win32 a broken anonymous pipe can still expose queued bytes. Do
 // not turn queued bytes into evidence that its writer remains attached.
 // Until an actual Win test confirms the intended semantics, conservatively
 // require a successfully observed empty pipe and a separately live root.
 pub(super)fn open_quiet(&self)->Result<bool,ProbeError>{Ok(self.available()?==Some(0))}
 pub(super)fn read(&mut self)->Result<CapturePoll,ProbeError>{
  let Some(available)=self.available()? else {self.closed=true;return Ok(CapturePoll::Closed)};
  if available==0{return Ok(CapturePoll::Quiet)}
  // No other reader owns this anonymous pipe. Read at most the bytes
  // already present, never request a whole line or await output. This
  // single-reader synchronous property still needs actual Win validation.
  let len=(available as usize).min(BLOCK);let mut b=vec![0u8;len];let mut n=0;
  if unsafe{ReadFile(self.parent.0,b.as_mut_ptr(),len as u32,&mut n,null_mut())}==0{
   let e=std::io::Error::last_os_error();
   if matches!(e.raw_os_error(),Some(n) if n==ERROR_BROKEN_PIPE as i32||n==ERROR_PIPE_NOT_CONNECTED as i32){self.closed=true;return Ok(CapturePoll::Closed)}
   return Err(ProbeError::Io(e))
  }
  if n as usize>len{return Err(missing())}
  if n==0{self.closed=true;return Ok(CapturePoll::Closed)}
  b.truncate(n as usize);Ok(CapturePoll::Data(b))
 }
}

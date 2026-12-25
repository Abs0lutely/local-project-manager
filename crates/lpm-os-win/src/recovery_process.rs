//! Read-only observation of an identity recorded by the trusted caller.
//! No command line, environment, memory, enumeration, inherited handle or kill.
use windows_sys::Win32::{Foundation::{CloseHandle,FILETIME,HANDLE,WAIT_OBJECT_0,WAIT_TIMEOUT},System::Threading::{OpenProcess,GetProcessId,GetProcessTimes,WaitForSingleObject,GetExitCodeProcess,PROCESS_QUERY_LIMITED_INFORMATION,PROCESS_SYNCHRONIZE}};
#[derive(Clone,Copy,Debug,Eq,PartialEq)]pub enum Observation{DifferentBirth,Exited{exit_code:u32},AliveSameBirth,Unknown}
struct H(HANDLE);impl Drop for H{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
/// Core must first prove this pair from the exact persisted start receipt.
/// Unknown access/query errors remain unknown; never reopen or control a PID.
pub fn observe(pid:u32,expected:u64)->Observation{
 if pid==0||expected==0{return Observation::Unknown}
 let h=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|PROCESS_SYNCHRONIZE,0,pid)};
 if h.is_null(){return Observation::Unknown}
 let h=H(h);if unsafe{GetProcessId(h.0)}!=pid{return Observation::Unknown}
 let(mut c,mut e,mut k,mut u)=(FILETIME::default(),FILETIME::default(),FILETIME::default(),FILETIME::default());
 if unsafe{GetProcessTimes(h.0,&mut c,&mut e,&mut k,&mut u)}==0{return Observation::Unknown}
 let ticks=(u64::from(c.dwHighDateTime)<<32)|u64::from(c.dwLowDateTime);
 if ticks==0{return Observation::Unknown}
 if ticks!=expected{return Observation::DifferentBirth}
 match unsafe{WaitForSingleObject(h.0,0)}{
  WAIT_TIMEOUT=>Observation::AliveSameBirth,
  WAIT_OBJECT_0=>{let mut code=0;if unsafe{GetExitCodeProcess(h.0,&mut code)}==0{Observation::Unknown}else{Observation::Exited{exit_code:code}}},
  _=>Observation::Unknown,
 }
}

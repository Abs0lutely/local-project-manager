//! Per-catalog local activation. The only payloads are activate or one opaque local path.
use crate::InstanceGuard;
use std::{path::{Path,PathBuf},time::Duration};
pub enum WakeRequest { Activate, Locate(PathBuf) }
impl std::fmt::Debug for WakeRequest{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str(match self{
        Self::Activate=>"Activate",Self::Locate(_)=>"Locate([private path])",
    })}
}

#[derive(Debug)]
pub enum WakeError { UnsupportedPlatform, InvalidLocation, InvalidMessage, Timeout, Authentication, Lock(crate::LockError), Io(std::io::Error) }
impl std::fmt::Display for WakeError{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        match self{
            Self::UnsupportedPlatform=>f.write_str("desktop activation unavailable on this platform"),
            Self::InvalidLocation=>f.write_str("not a bounded absolute local path"),
            Self::InvalidMessage=>f.write_str("invalid or oversized activation message"),
            Self::Timeout=>f.write_str("main instance did not acknowledge activation before the deadline"),
            Self::Authentication=>f.write_str("activation peer is not allowed for this local session"),
            Self::Lock(_)=>f.write_str("cannot verify the intended catalog for activation"),
            Self::Io(e)=>write!(f,"activation transport error: {e}"),
        }
    }
}
impl std::error::Error for WakeError{}
pub struct LocationInbox{
    #[cfg(windows)]
    inner:win::Inbox,
    #[cfg(not(windows))]
    _private:(),
}
impl LocationInbox{
    pub fn bind(instance:&InstanceGuard)->Result<Self,WakeError>{
        #[cfg(windows)]{Ok(Self{inner:win::Inbox::bind(instance)?})}
        #[cfg(not(windows))]{let _=instance;Err(WakeError::UnsupportedPlatform)}
    }
    /// Nonblocking. Returns one validated request without acting on it.
    pub fn try_receive(&mut self)->Result<Option<WakeRequest>,WakeError>{
        #[cfg(windows)]{self.inner.poll()}
        #[cfg(not(windows))]{Err(WakeError::UnsupportedPlatform)}
    }
}
/// ACK means the intended local inbox accepted a request, not that OS granted focus.
pub fn send_wake(dir:&Path,request:WakeRequest,timeout:Duration)->Result<(),WakeError>{
    #[cfg(windows)]{win::send(dir,request,timeout)}
    #[cfg(not(windows))]{let _=(dir,request,timeout);Err(WakeError::UnsupportedPlatform)}
}
/// Notify the first default-product window before a catalog necessarily exists.
pub fn send_default_wake(request:WakeRequest,timeout:Duration)->Result<(),WakeError>{
    #[cfg(windows)]{win::send_default(request,timeout,false)}
    #[cfg(not(windows))]{let _=(request,timeout);Err(WakeError::UnsupportedPlatform)}
}
/// Activate the normal package's prospective default window only.
pub fn send_normal_default_wake(request:WakeRequest,timeout:Duration)->Result<(),WakeError>{
    #[cfg(windows)]{win::send_default(request,timeout,true)}
    #[cfg(not(windows))]{let _=(request,timeout);Err(WakeError::UnsupportedPlatform)}
}
/// Shared validation for direct GUI startup and IPC. No file or directory is opened.
pub fn local_location_path(path:&Path)->bool{
    #[cfg(windows)]{win::local_path(path)}
    #[cfg(not(windows))]{let _=path;false}
}

#[cfg(any(windows,test))]
mod protocol{
    use super::*;
    pub const MAX:usize=4000;
    pub const FRAME:usize=8+MAX*2;
    #[cfg(windows)]
    pub const ACK:&[u8]=b"LPM-OK01";
    const MAGIC:&[u8]=b"LPM1";
    pub fn good(units:&[u16])->bool{
        !units.is_empty()&&units.len()<=MAX&&crate::extended_parts(units).is_ok()
    }
    pub fn encode(path:Option<&[u16]>)->Result<Vec<u8>,WakeError>{
        if path.is_some_and(|v|!good(v)){return Err(WakeError::InvalidLocation);}
        let mut data=MAGIC.to_vec();
        data.extend([u8::from(path.is_some()),0]);
        data.extend((path.map_or(0,<[u16]>::len) as u16).to_le_bytes());
        for c in path.unwrap_or_default(){data.extend(c.to_le_bytes());}
        Ok(data)
    }
    pub fn decode(frame:&[u8])->Result<Option<Vec<u16>>,WakeError>{
        if !(8..=FRAME).contains(&frame.len())||!frame.starts_with(MAGIC)||frame[5]!=0{return Err(WakeError::InvalidMessage);}
        let n=u16::from_le_bytes([frame[6],frame[7]]) as usize;
        if frame.len()!=8+n*2{return Err(WakeError::InvalidMessage);}
        match (frame[4],n){
            (0,0)=>Ok(None),
            (1,1..=MAX)=>{
                let p=frame[8..].chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect::<Vec<_>>();
                if good(&p){Ok(Some(p))}else{Err(WakeError::InvalidLocation)}
            }
            _=>Err(WakeError::InvalidMessage),
        }
    }
}
#[cfg(windows)]
mod win{
    use super::{protocol::*,*};
    use crate::{extended_parts,locks::{DesktopIdentity,desktop_identity,default_window_identity,peer_sid},native::ReadHandle};
    use std::{io,os::windows::ffi::{OsStrExt,OsStringExt},ptr::{null,null_mut},thread,time::Instant};
    use windows_sys::Win32::Foundation::{
        ERROR_BROKEN_PIPE,ERROR_FILE_NOT_FOUND,ERROR_NO_DATA,ERROR_PIPE_BUSY,ERROR_PIPE_CONNECTED,
        ERROR_PIPE_LISTENING,ERROR_MORE_DATA,GENERIC_READ,GENERIC_WRITE,GetLastError,INVALID_HANDLE_VALUE,HANDLE,LocalFree,CloseHandle};
    use windows_sys::Win32::Security::{SECURITY_ATTRIBUTES,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW,ReadFile,WriteFile,GetDriveTypeW,OPEN_EXISTING,
        FILE_FLAG_FIRST_PIPE_INSTANCE,SECURITY_SQOS_PRESENT,SECURITY_IDENTIFICATION,PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{CreateNamedPipeW,ConnectNamedPipe,DisconnectNamedPipe,
        GetNamedPipeClientSessionId,GetNamedPipeServerSessionId,GetNamedPipeServerProcessId,SetNamedPipeHandleState,
        PIPE_READMODE_MESSAGE,PIPE_REJECT_REMOTE_CLIENTS,PIPE_NOWAIT,PIPE_TYPE_MESSAGE};
    use windows_sys::Win32::System::{Threading::GetCurrentProcessId,RemoteDesktop::ProcessIdToSessionId};
    fn err()->WakeError{WakeError::Io(io::Error::last_os_error())}
    fn wide(v:&str)->Vec<u16>{v.encode_utf16().chain(std::iter::once(0)).collect()}
    fn session()->Result<u32,WakeError>{
        let mut current=0;
        if unsafe{ProcessIdToSessionId(GetCurrentProcessId(),&mut current)}==0{return Err(err());}
        Ok(current)
    }
    fn pipe_name(i:&DesktopIdentity,session:u32)->Vec<u16>{wide(&format!(r"\\.\pipe\Pandian.M03.Location.{}.{session}",i.digest))}
    fn permitted(path:&[u16])->bool{
        if let Ok((full,_))=extended_parts(path){
            let drive=[full[4],full[5],full[6],0];
            return matches!(unsafe{GetDriveTypeW(drive.as_ptr())},2|3|5|6);
        }
        false
    }
    pub(super) fn local_path(path:&Path)->bool{
        let units=path.as_os_str().encode_wide().collect::<Vec<_>>();
        good(&units)&&permitted(&units)
    }
    fn peer_session(h:HANDLE,server:bool)->Option<u32>{
        let mut other=0;
        let ok=unsafe{if server{GetNamedPipeClientSessionId(h,&mut other)}else{GetNamedPipeServerSessionId(h,&mut other)}};
        (ok!=0).then_some(other)
    }
    pub(super) struct Inbox{raw:isize,session:u32,connected:Option<Instant>,acked:bool}
    impl Drop for Inbox{fn drop(&mut self){unsafe{CloseHandle(self.raw as _);}}}
    impl Inbox{
        pub(super) fn bind(guard:&InstanceGuard)->Result<Self,WakeError>{
            let session=session()?;
            let identity=&guard.desktop_identity;
            let name=pipe_name(identity,session);
            let sddl=wide(&format!("D:P(A;;GA;;;{})",identity.sid));
            let mut descriptor=null_mut();
            if unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(),1,&mut descriptor,null_mut())}==0{return Err(err());}
            let security=SECURITY_ATTRIBUTES{nLength:std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,lpSecurityDescriptor:descriptor,bInheritHandle:0};
            let h=unsafe{CreateNamedPipeW(name.as_ptr(),PIPE_ACCESS_DUPLEX|FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE|PIPE_READMODE_MESSAGE|PIPE_NOWAIT|PIPE_REJECT_REMOTE_CLIENTS,1,32,FRAME as u32,50,&security)};
            let error=io::Error::last_os_error();
            unsafe{LocalFree(descriptor);};
            if h==INVALID_HANDLE_VALUE{return Err(WakeError::Io(error));}
            Ok(Self{raw:h as isize,session,connected:None,acked:false})
        }
        fn reset(&mut self){unsafe{DisconnectNamedPipe(self.raw as _);};self.connected=None;self.acked=false;}
        pub(super) fn poll(&mut self)->Result<Option<WakeRequest>,WakeError>{
            let h=self.raw as HANDLE;
            if self.connected.is_none(){
                if unsafe{ConnectNamedPipe(h,null_mut())}==0{
                    match unsafe{GetLastError()}{
                        ERROR_PIPE_CONNECTED=>(),
                        ERROR_PIPE_LISTENING=>return Ok(None),
                        ERROR_NO_DATA|ERROR_BROKEN_PIPE=>{self.reset();return Ok(None);}
                        _=>return Err(err()),
                    }
                }
                // A successful nonblocking ConnectNamedPipe can mean the server has
                // just begun listening, not that a client connected. Ask the OS.
                match peer_session(h,true) {
                    Some(session) if session==self.session=>(),
                    Some(_)=>{self.reset();return Err(WakeError::Authentication);}
                    None=>return Ok(None),
                }
                self.connected=Some(Instant::now());
            }
            let mut buf=[0u8;FRAME];
            let mut count=0;
            if unsafe{ReadFile(h,buf.as_mut_ptr(),buf.len() as u32,&mut count,null_mut())}==0{
                let code=unsafe{GetLastError()};
                if matches!(code,ERROR_NO_DATA|ERROR_PIPE_LISTENING) && self.connected.unwrap().elapsed()<Duration::from_millis(350){return Ok(None);}
                self.reset();
                return match code{
                    ERROR_NO_DATA|ERROR_PIPE_LISTENING|ERROR_BROKEN_PIPE=>Ok(None),
                    ERROR_MORE_DATA=>Err(WakeError::InvalidMessage),
                    _=>Err(WakeError::Io(io::Error::from_raw_os_error(code as i32))),
                };
            }
            if self.acked{self.reset();return Err(WakeError::InvalidMessage);}
            let request=match decode(&buf[..count as usize]){
                Ok(None)=>WakeRequest::Activate,
                Ok(Some(words)) if permitted(&words)=>WakeRequest::Locate(PathBuf::from(std::ffi::OsString::from_wide(&words))),
                Ok(Some(_))=>{self.reset();return Err(WakeError::InvalidLocation);}
                Err(e)=>{self.reset();return Err(e);}
            };
            let mut written=0;
            if unsafe{WriteFile(h,ACK.as_ptr(),ACK.len() as u32,&mut written,null_mut())}==0||written as usize!=ACK.len(){
                self.reset();return Err(WakeError::Timeout);
            }
            // Immediate DisconnectNamedPipe would discard unread ACK. Leave this
            // session open until peer closes or the next bounded poll deadline.
            self.acked=true;
            self.connected=Some(Instant::now());
            Ok(Some(request))
        }
    }
    pub(super) fn send(dir:&Path,request:WakeRequest,timeout:Duration)->Result<(),WakeError>{
        let deadline=Instant::now()+timeout.min(Duration::from_millis(1500));
        let uid=desktop_identity(dir).map_err(WakeError::Lock)?;
        deliver(uid,request,deadline)
    }
    pub(super) fn send_default(request:WakeRequest,timeout:Duration,normal:bool)->Result<(),WakeError>{
        let deadline=Instant::now()+timeout.min(Duration::from_millis(1500));
        let uid=default_window_identity(normal).map_err(WakeError::Lock)?;
        deliver(uid,request,deadline)
    }
    fn deliver(uid:DesktopIdentity,request:WakeRequest,deadline:Instant)->Result<(),WakeError>{
        let session=session()?;
        let message=match request{
            WakeRequest::Activate=>encode(None)?,
            WakeRequest::Locate(target)=>{
                let words=target.as_os_str().encode_wide().collect::<Vec<_>>();
                if !good(&words)||!permitted(&words){return Err(WakeError::InvalidLocation);}
                encode(Some(&words))?
            }
        };
        let path=pipe_name(&uid,session);
        let owner=loop{
            if Instant::now()>=deadline{return Err(WakeError::Timeout);}
            let raw=unsafe{CreateFileW(path.as_ptr(),GENERIC_READ|GENERIC_WRITE,0,null(),OPEN_EXISTING,
                SECURITY_SQOS_PRESENT|SECURITY_IDENTIFICATION,null_mut())};
            if raw!=INVALID_HANDLE_VALUE{break ReadHandle(raw);}
            if !matches!(unsafe{GetLastError()},ERROR_FILE_NOT_FOUND|ERROR_PIPE_BUSY){return Err(err());}
            thread::sleep(Duration::from_millis(15));
        };
        let mut server=0;
        if peer_session(owner.0,false)!=Some(session)
            || unsafe{GetNamedPipeServerProcessId(owner.0,&mut server)}==0
            || !peer_sid(server).is_ok_and(|sid|sid==uid.sid)
        {return Err(WakeError::Authentication);}
        let mode=PIPE_READMODE_MESSAGE|PIPE_NOWAIT;
        if unsafe{SetNamedPipeHandleState(owner.0,&mode,null(),null())}==0{return Err(err());}
        let mut count=0;
        if unsafe{WriteFile(owner.0,message.as_ptr(),message.len() as u32,&mut count,null_mut())}==0||count as usize!=message.len(){
            return Err(WakeError::Timeout);
        }
        let mut ack=[0u8;ACK.len()];
        loop{
            if Instant::now()>=deadline{return Err(WakeError::Timeout);}
            let mut amount=0;
            if unsafe{ReadFile(owner.0,ack.as_mut_ptr(),ack.len() as u32,&mut amount,null_mut())}!=0{
                return if amount as usize==ack.len()&&ack==ACK{Ok(())}else{Err(WakeError::InvalidMessage)};
            }
            match unsafe{GetLastError()}{
                ERROR_NO_DATA|ERROR_PIPE_LISTENING=>thread::sleep(Duration::from_millis(10)),
                ERROR_BROKEN_PIPE=>return Err(WakeError::Timeout),
                _=>return Err(err()),
            }
        }
    }
}
#[cfg(test)]
mod tests{
    use super::protocol::*;
    #[cfg(not(windows))]
    use super::*;
    #[test]fn exactly_one_path_or_activate(){
        assert!(decode(&encode(None).unwrap()).unwrap().is_none());
        let units="C:/演示/目录.txt".encode_utf16().collect::<Vec<_>>();
        let frame=encode(Some(&units)).unwrap();
        assert_eq!(decode(&frame).unwrap().unwrap(),units);
        let mut trailing=frame;trailing.push(0);
        assert!(decode(&trailing).is_err());
        for p in [r"\\disk\share",r"C:\a\..\b","calc.exe","C:/a\0Injected","https://local/"]{
            assert!(encode(Some(&p.encode_utf16().collect::<Vec<_>>())).is_err());
        }
    }
    #[cfg(not(windows))]
    #[test]fn non_windows_is_explicitly_unsupported(){
        assert!(matches!(send_wake(Path::new("/tmp"),WakeRequest::Activate,Duration::from_secs(1)),Err(WakeError::UnsupportedPlatform)));
        assert!(matches!(send_default_wake(WakeRequest::Activate,Duration::from_secs(1)),Err(WakeError::UnsupportedPlatform)));
    }
}

#[cfg(all(test,windows))]
mod native_tests {
    use super::*;
    use std::{fs,thread,process::{Command,Stdio},time::{Instant,SystemTime,UNIX_EPOCH}};
    const INBOX_DIR:&str="PANDIAN_M03_IPC_FIXTURE_DIR";
    const INBOX_LOCATE:&str="PANDIAN_M03_IPC_FIXTURE_LOCATE";
    fn fixture()->PathBuf{
        let root=std::env::temp_dir().join(format!("Pandian-Ipc-{}-{}",std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        root
    }
    #[test]
    fn child_sends_only_validated_test_payload(){
        let Some(dir)=std::env::var_os(INBOX_DIR)else{return;};
        let req=std::env::var_os(INBOX_LOCATE).map(|p|WakeRequest::Locate(PathBuf::from(p))).unwrap_or(WakeRequest::Activate);
        send_wake(&PathBuf::from(dir),req,Duration::from_millis(1400)).unwrap();
    }
    #[test]
    fn two_catalogs_same_directory_spelling_and_no_unacknowledged_request(){
        let dir=fixture();let wrong=fixture();
        let guard=crate::try_instance_mutex(&dir).unwrap();
        let destination=dir.join("查找位置.txt");
        // Start the secondary before inbox binding, then require acknowledgement.
        let mut child=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","wake::native_tests::child_sends_only_validated_test_payload"])
            .env(INBOX_DIR,dir.with_file_name(dir.file_name().unwrap().to_string_lossy().to_ascii_uppercase()))
            .env(INBOX_LOCATE,&destination).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        thread::sleep(Duration::from_millis(60));
        let mut inbox=LocationInbox::bind(&guard).unwrap();
        let until=Instant::now()+Duration::from_millis(1450);
        let mut received=None;
        while received.is_none()&&Instant::now()<until{
            received=inbox.try_receive().unwrap();
            thread::sleep(Duration::from_millis(10));
        }
        if received.is_none(){let _=child.kill();}
        let status=child.wait().unwrap();
        let wrong_result=send_wake(&wrong,WakeRequest::Activate,Duration::from_millis(120));
        let _=inbox.try_receive();  // retire the closed, acknowledged first connection
        let own=dir.clone();
        let bare=thread::spawn(move ||send_wake(&own,WakeRequest::Activate,Duration::from_millis(900)));
        let deadline=Instant::now()+Duration::from_millis(920);
        let mut active=false;
        while !active&&Instant::now()<deadline{
            active=matches!(inbox.try_receive(),Ok(Some(WakeRequest::Activate)));
            thread::sleep(Duration::from_millis(10));
        }
        assert!(active&&bare.join().unwrap().is_ok());
        let no_poll=send_wake(&dir,WakeRequest::Activate,Duration::from_millis(120));
        drop(inbox);drop(guard);let _=fs::remove_dir(&dir);let _=fs::remove_dir(&wrong);
        assert!(status.success());
        assert!(matches!(received,Some(WakeRequest::Locate(p)) if p==destination));
        assert!(matches!(wrong_result,Err(WakeError::Timeout)));
        assert!(matches!(no_poll,Err(WakeError::Timeout)));
    }
}

#[cfg(all(test,windows))]
#[test]
fn prospective_default_window_roundtrip_does_not_take_physical_lock(){
    use std::{thread,time::Instant};
    let guard=crate::try_default_window_mutex().unwrap();
    assert!(matches!(crate::try_default_window_mutex(),Err(crate::LockError::Busy)));
    let mut inbox=LocationInbox::bind(&guard).unwrap();
    assert!(inbox.try_receive().unwrap().is_none());
    let sender=thread::spawn(||send_default_wake(WakeRequest::Activate,Duration::from_millis(800)));
    let end=Instant::now()+Duration::from_millis(850);
    let mut activated=false;
    while !activated&&Instant::now()<end{
        activated=matches!(inbox.try_receive(),Ok(Some(WakeRequest::Activate)));
        thread::sleep(Duration::from_millis(10));
    }
    assert!(activated&&sender.join().unwrap().is_ok());
}

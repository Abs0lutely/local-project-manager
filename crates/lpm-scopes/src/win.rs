//! Read-only Win32 drive/ordinary-directory identification. No volume enumeration
//! by directory walk and no access to a drive known to be remote.
use super::*;
use windows_sys::Win32::{Foundation::{CloseHandle,HANDLE,INVALID_HANDLE_VALUE},
 Storage::FileSystem::*,System::Diagnostics::Debug::{GetThreadErrorMode,SetThreadErrorMode,SEM_FAILCRITICALERRORS,SEM_NOOPENFILEERRORBOX}};
use std::ptr::{null,null_mut};

struct ErrorMode(u32);
impl ErrorMode{
 fn enter()->R<Self>{
  let mut old=0;
  let ok=unsafe{SetThreadErrorMode(GetThreadErrorMode()|SEM_FAILCRITICALERRORS|SEM_NOOPENFILEERRORBOX,&mut old)};
  if ok==0{Err(Error::Unavailable)}else{Ok(Self(old))}
 }
}
impl Drop for ErrorMode{fn drop(&mut self){unsafe{SetThreadErrorMode(self.0,null_mut());}}}

struct Handle(HANDLE);
impl Drop for Handle {fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
fn utf(z:&[u16])->R<String>{
 String::from_utf16(&z[..z.iter().position(|c|*c==0).unwrap_or(z.len())]).map_err(|_|Error::InvalidPath)
}
fn failure()->Error{match std::io::Error::last_os_error().raw_os_error(){
 Some(5|32)=>Error::AccessDenied,
 Some(21|15|1117)=>Error::NotReady,
 Some(1112)=>Error::NoMedia,
 _=>Error::Unavailable
}}
fn physical(letter:char)->R<String>{
 let root=format!("{letter}:\\");
 // Do not resolve mapped drives or probe UNC. Reject SUBST / DOS aliases
 // before opening their targets, including redirects to a hidden ancestor.
 let k=Windows.drive_kind(letter);
 if !k.local(){return Err(Error::Unavailable);}
 let mut device=[0u16;2048];
 if unsafe{QueryDosDeviceW(wide(&format!("{letter}:")).as_ptr(),device.as_mut_ptr(),device.len() as u32)}==0{return Err(failure())}
 let d=utf(&device)?.to_ascii_lowercase();
 if ![r"\device\harddiskvolume",r"\device\cdrom",r"\device\floppy",r"\device\ramdisk"].iter().any(|prefix|d.starts_with(prefix)){return Err(Error::AliasedScope)}
 let mut name=[0u16;64];
 if unsafe{GetVolumeNameForVolumeMountPointW(wide(&root).as_ptr(),name.as_mut_ptr(),name.len() as u32)}==0{return Err(failure())}
 let n=utf(&name)?.to_ascii_lowercase();guid(&n)?;Ok(n)
}
fn guid(value:&str)->R<&str>{
 let g=value.strip_prefix(r"\\?\volume{").and_then(|s|s.strip_suffix("}\\")).ok_or(Error::Unavailable)?;
 if g.len()!=36||!g.bytes().enumerate().all(|(i,b)|if [8,13,18,23].contains(&i){b==b'-'}else{b.is_ascii_hexdigit()}){return Err(Error::Unavailable)}
 Ok(g)
}
fn final_name(handle:&Handle,flags:GETFINALPATHNAMEBYHANDLE_FLAGS,buf:&mut [u16])->R<String>{
 let n=unsafe{GetFinalPathNameByHandleW(handle.0,buf.as_mut_ptr(),buf.len() as u32,flags)};
 if n==0{return Err(failure())} if n as usize>=buf.len(){return Err(Error::InvalidPath)}
 String::from_utf16(&buf[..n as usize]).map_err(|_|Error::InvalidPath)
}
impl Platform for Windows {
 fn drive_letters(&self)->R<Vec<char>>{
  let bit=unsafe{GetLogicalDrives()};
  if bit==0{return Err(failure());}
  Ok((0..26).filter(|n|bit&(1<<n)!=0).map(|n|(b'A'+n) as char).collect())
 }
 fn drive_kind(&self,letter:char)->DriveKind{
  if !letter.is_ascii_alphabetic(){return DriveKind::Unknown;}
  let root=[letter.to_ascii_uppercase() as u16,58,92,0];
  match unsafe{GetDriveTypeW(root.as_ptr())}{1=>DriveKind::NoRoot,2=>DriveKind::Removable,3=>DriveKind::Fixed,4=>DriveKind::Network,5=>DriveKind::Optical,6=>DriveKind::RamDisk,_=>DriveKind::Unknown}
 }
 fn chain(&self,path:&str)->R<Vec<Directory>>{Ok(lease(path)?.directories)}
 fn capacity(&self,root:&str)->Capacity {
  let mut result=Capacity{label:None,free:None,total:None};
  let Ok(_err)=ErrorMode::enter() else{return result};
  let Ok(p)=normalize(root) else{return result};
  if p.len()!=3{return result}
  let Ok(n)=physical(drive(&p)) else{return result};
  let root=wide(&n);
  let mut label=[0u16;261];let mut free=0;let mut total=0;
  if unsafe{GetVolumeInformationW(root.as_ptr(),label.as_mut_ptr(),label.len() as u32,null_mut(),null_mut(),null_mut(),null_mut(),0)}!=0{
   result.label=utf(&label).ok().and_then(|x|if x.is_empty(){None}else{Some(x.chars().filter(|c|!c.is_control()).collect())});
  }
  if unsafe{GetDiskFreeSpaceExW(root.as_ptr(),&mut free,&mut total,null_mut())}!=0{
   result.free=Some(free);result.total=Some(total);
  }
  result
 }
}
/// Operation-owned path lease. Holding the lease denies writes or removals
/// on the selected ancestors. A real worker must likewise pin each child before
/// visiting it; holding a parent does not secure unpinned descendants.
pub struct RootLease{pub directories:Vec<Directory>,_handles:Vec<Handle>,letter:char,volume:String}
impl RootLease{
 pub fn recheck_volume(&self)->R<()>{
  let _err=ErrorMode::enter()?;
  if physical(self.letter)?!=self.volume{return Err(Error::VolumeChanged)}
  Ok(())
 }
}
pub fn lease(path:&str)->R<RootLease>{
 lease_path(path,false,false)
}
/// Hold all ancestors and the ordinary target across a Shell browse request.
pub fn lease_for_browse(path:&str,file:bool)->R<(RootLease,Directory)>{
 let mut lease=lease_path(path,file,true)?;
 let target=if file{lease.directories.pop()}else{lease.directories.last().cloned()}.ok_or(Error::Unavailable)?;
 Ok((lease,target))
}
fn lease_path(path:&str,file:bool,browse:bool)->R<RootLease>{
 let _err=ErrorMode::enter()?;
 let path=normalize(path)?;let letter=drive(&path);
 let original=physical(letter)?;
 let instance=guid(&original)?.to_owned();
 let root=format!("{letter}:\\");
 let mut partial=root.clone();
 let mut chain=Vec::new();let mut handles=Vec::new();let mut buf=vec![0u16;32768];
 // Open by previously verified local GUID, not the mutable DOS-letter
 // mapping, so a mapping flip cannot cause unexpected remote I/O.
 let suffix=path[3..].split('\\').filter(|s|!s.is_empty());
 let mut components=std::iter::once("").chain(suffix).enumerate().peekable();
 while let Some((i,part))=components.next(){
  if i>0{if !partial.ends_with('\\'){partial.push('\\');}partial.push_str(part);}
  let actual=format!("{}{}",original,&partial[3..]);
  let regular=file&&components.peek().is_none();
  let access=FILE_READ_ATTRIBUTES|if regular{0}else{FILE_LIST_DIRECTORY};
  let handle=unsafe{CreateFileW(wide(&actual).as_ptr(),access,FILE_SHARE_READ,
   null(),OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_BACKUP_SEMANTICS,null_mut())};
  if handle==INVALID_HANDLE_VALUE {return Err(failure())}
  let h=Handle(handle);
  let mut inf=BY_HANDLE_FILE_INFORMATION::default();
  if unsafe{GetFileInformationByHandle(h.0,&mut inf)}==0{return Err(failure())}
  if inf.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT!=0{return Err(Error::ReparsePoint)}
  let directory=inf.dwFileAttributes&FILE_ATTRIBUTE_DIRECTORY!=0;
  if directory==regular{return Err(Error::NotDirectory)}
  if browse&&inf.dwFileAttributes&(FILE_ATTRIBUTE_OFFLINE|FILE_ATTRIBUTE_DEVICE|FILE_ATTRIBUTE_RECALL_ON_OPEN|FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)!=0{return Err(Error::Unavailable)}
  let fi=((inf.nFileIndexHigh as u64)<<32)|inf.nFileIndexLow as u64;
  if fi==0{return Err(Error::Unavailable);}
  let real=final_name(&h,VOLUME_NAME_GUID,&mut buf)?;
  let (prefix,sub)=real.split_at_checked(original.len()).ok_or(Error::VolumeChanged)?;
  if !prefix.eq_ignore_ascii_case(&original){return Err(Error::VolumeChanged)}
  let canonical=normalize(&format!("{root}{sub}"))?;
  chain.push(Directory{path:canonical,identity:Identity{volume_id:format!("win-{:08x}",inf.dwVolumeSerialNumber),file_id:format!("{fi:016x}"),volume_instance:Some(instance.clone())}});
  handles.push(h);
 }
 if physical(letter)?!=original{return Err(Error::VolumeChanged);}
 Ok(RootLease{directories:chain,_handles:handles,letter,volume:original})
}

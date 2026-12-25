//! Pinned directory access: no symlink traversal, no arbitrary file reads.
use std::{fs::{self,File}, io::{self,Read,Seek,SeekFrom}, path::{Path,PathBuf,Component}};
pub struct Dir {
    handle:File,
    #[allow(dead_code)] path:PathBuf,
    #[cfg(windows)] io_path:PathBuf,
}
fn invalid()->io::Error {io::Error::new(io::ErrorKind::InvalidInput,"not an ordinary local absolute path")}
pub fn clean_absolute(p:&Path)->bool {
    p.is_absolute() && p.components().all(|c|matches!(c,Component::Prefix(_)|Component::RootDir|Component::Normal(_)))
}
fn token(s:&str)->bool{!s.is_empty()&&s!="."&&s!=".."&&!s.contains(['/', '\\', ':','\0'])}
impl Dir {
    pub fn chain(p:&Path)->io::Result<Vec<Self>>{
        if !clean_absolute(p){return Err(invalid())}
        #[cfg(windows)] {
            use std::path::Prefix;
            let Some(Component::Prefix(pre))=p.components().next() else{return Err(invalid())};
            let Prefix::Disk(letter)=pre.kind() else{return Err(invalid())};
            let root=[letter as u16,58,92,0];
            if !matches!(unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr())},2|3|5|6){
                return Err(io::Error::new(io::ErrorKind::NotConnected,"offline or nonlocal volume"));
            }
        }
        let mut pieces=Vec::new();
        let mut full=PathBuf::new();
        for c in p.components(){
            match c {
                Component::Prefix(prefix)=>full.push(prefix.as_os_str()),
                Component::RootDir=> {
                    full.push(c.as_os_str());
                    pieces.push(Self::first(&full)?);
                }
                Component::Normal(name)=>{
                    let parent: &Self=pieces.last().ok_or_else(invalid)?;
                    pieces.push(parent.child(name.to_str().ok_or_else(invalid)?)?);
                }
                _=>return Err(invalid()),
            }
        }
        Ok(pieces)
    }
    #[cfg(target_os="linux")]
    fn first(path:&Path)->io::Result<Self>{
        use std::os::unix::fs::OpenOptionsExt;
        let handle=fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC).open(path)?;
        Ok(Self{handle,path:path.into()})
    }
    #[cfg(windows)]
    fn first(path:&Path)->io::Result<Self>{let io_path=windows_io_path(path)?;Ok(Self{handle:winopen(path,true)?,path:path.into(),io_path})}
    #[cfg(not(any(target_os="linux", windows)))]
    fn first(_: &Path)->io::Result<Self>{Err(io::Error::new(io::ErrorKind::Unsupported,"platform has no pinned implementation"))}
    pub fn child(&self,name:&str)->io::Result<Self>{
        if !token(name){return Err(invalid())}
        let path=self.path.join(name);
        #[cfg(target_os="linux")]
        let handle=self.open_at(name,libc::O_DIRECTORY)?;
        #[cfg(windows)]
        let handle=winopen(&path,true)?;
        #[cfg(not(any(target_os="linux", windows)))]
        let handle:File=return Err(io::Error::new(io::ErrorKind::Unsupported,"platform has no pinned implementation"));
        #[cfg(windows)] let io_path=windows_io_path(&path)?;
        Ok(Self{handle,path,#[cfg(windows)] io_path})
    }
    #[cfg(target_os="linux")]
    pub(crate) fn open_at(&self,name:&str,flags:i32)->io::Result<File>{
        use std::os::fd::{AsRawFd,FromRawFd};
        let c=std::ffi::CString::new(name).map_err(|_|invalid())?;
        let fd=unsafe{libc::openat(self.handle.as_raw_fd(),c.as_ptr(),libc::O_RDONLY|libc::O_CLOEXEC|libc::O_NOFOLLOW|libc::O_NONBLOCK|flags)};
        if fd<0{return Err(io::Error::last_os_error())}
        Ok(unsafe{File::from_raw_fd(fd)})
    }

    #[cfg(target_os="linux")]
    pub fn mount_id(&self)->Option<u64>{
        mount_for_file(&self.handle)
    }
    pub fn simulation_local(&self)->bool{
        #[cfg(target_os="linux")]{
            use std::os::fd::AsRawFd;
            let mut s=std::mem::MaybeUninit::<libc::statfs>::uninit();
            if unsafe{libc::fstatfs(self.handle.as_raw_fd(),s.as_mut_ptr())}!=0{return false}
            let magic=unsafe{s.assume_init()}.f_type as u64;
            matches!(magic,0xef53|0x58465342|0x9123683e|0x01021994|0x794c7630|0x2fc12fc1)
        }
        #[cfg(windows)]{
            use std::path::Prefix;
            let Some(Component::Prefix(pre))=self.path.components().next() else{return false};
            let Prefix::Disk(letter)=pre.kind() else{return false};
            let root=[letter as u16,58,92,0];
            unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr())==3}
        }
        #[cfg(not(any(target_os="linux",windows)))]{false}
    }
    pub(crate) fn stable_stamp(&self)->io::Result<serde_json::Value>{
        stable_stamp(&self.handle,true)
    }
    fn regular_handle(&self,name:&str)->io::Result<File>{
        if !token(name){return Err(invalid())}
        #[cfg(target_os="linux")] let f={
            let f=self.open_path_at(name)?;
            if self.mount_id().zip(mount_for_file(&f)).is_none_or(|(a,b)|a!=b){return Err(invalid())}
            f
        };
        #[cfg(windows)] let f={
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().access_mode(0x80).share_mode(7)
                .custom_flags(0x0020_0000).open(windows_io_path(&self.path.join(name))?)?
        };
        #[cfg(not(any(target_os="linux",windows)))] let f:File=return Err(invalid());
        Ok(f)
    }
    pub(crate) fn regular_stamp(&self,name:&str)->io::Result<serde_json::Value>{
        stable_stamp(&self.regular_handle(name)?,false)
    }
    pub(crate) fn resource_stamp(&self,name:&str)->io::Result<serde_json::Value>{
        let f=self.regular_handle(name)?;let stamp=stable_stamp(&f,false)?;
        #[cfg(target_os="linux")] let links={use std::os::unix::fs::MetadataExt;f.metadata()?.nlink()};
        #[cfg(windows)] let links={use std::os::windows::io::AsRawHandle;use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};let mut x=BY_HANDLE_FILE_INFORMATION::default();if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut x)}==0{return Err(io::Error::last_os_error())}u64::from(x.nNumberOfLinks)};
        #[cfg(not(any(target_os="linux",windows)))] let links=0u64;
        if links==0||stable_stamp(&f,false)?!=stamp{return Err(invalid())}
        Ok(serde_json::json!({"identity":stamp["identity"],"size_bytes":stamp["size"],"link_count":links}))
    }
    /// Same guarded metadata handle; no payload bytes are read. Allocation
    /// observed here is not guaranteed exclusive or reclaimable.
    pub(crate) fn space_stamp(&self,name:&str)->io::Result<(serde_json::Value,serde_json::Value)>{
        let f=self.regular_handle(name)?;let stamp=stable_stamp(&f,false)?;
        #[cfg(target_os="linux")] let (links,allocated)={use std::os::unix::fs::MetadataExt;let m=f.metadata()?;(m.nlink(),m.blocks().checked_mul(512))};
        #[cfg(windows)] let (links,allocated)={
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandleEx,FileStandardInfo,FILE_STANDARD_INFO,GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
            let mut x=BY_HANDLE_FILE_INFORMATION::default();
            if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut x)}==0{return Err(io::Error::last_os_error())}
            let mut y=std::mem::MaybeUninit::<FILE_STANDARD_INFO>::zeroed();
            let allocation=if unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),FileStandardInfo,y.as_mut_ptr().cast(),std::mem::size_of::<FILE_STANDARD_INFO>() as u32)}==0{None}else{
                let y=unsafe{y.assume_init()};if y.Directory||y.DeletePending||u64::try_from(y.EndOfFile).ok()!=stamp["size"].as_u64()||y.NumberOfLinks!=x.nNumberOfLinks{return Err(invalid())}
                u64::try_from(y.AllocationSize).ok()
            };
            (u64::from(x.nNumberOfLinks),allocation)
        };
        #[cfg(not(any(target_os="linux",windows)))] let (links,allocated)=(0u64,None::<u64>);
        if links==0||stable_stamp(&f,false)?!=stamp{return Err(invalid())}
        let physical=serde_json::json!({"identity":stamp["identity"],"size_bytes":stamp["size"],"link_count":links,"allocated_bytes":allocated});
        Ok((stamp,physical))
    }
    pub(crate) fn volume_instance(&self)->Option<String>{
        #[cfg(target_os="linux")] { self.mount_id().map(|id|format!("mount-{id}")) }
        #[cfg(windows)] {
            use std::path::Prefix;
            use windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
            let Some(Component::Prefix(prefix))=self.path.components().next() else{return None};
            let Prefix::Disk(letter)=prefix.kind()else{return None};
            let path=[letter as u16,58,92,0];
            let mut buf=[0u16;64];
            if unsafe{GetVolumeNameForVolumeMountPointW(path.as_ptr(),buf.as_mut_ptr(),buf.len() as u32)}==0{return None}
            let n=buf.iter().position(|x|*x==0)?;
            String::from_utf16(&buf[..n]).ok()
        }
        #[cfg(not(any(target_os="linux",windows)))] { None }
    }
    pub fn identity(&self)->Option<serde_json::Value>{
        #[cfg(target_os="linux")] {linux_identity(&self.handle.metadata().ok()?)}
        #[cfg(windows)] {win_identity(&self.handle)}
        #[cfg(not(any(target_os="linux", windows)))] {None}
    }
    #[cfg(windows)]
    pub fn identity_at(&self,name:&str)->Option<serde_json::Value>{
        use std::os::windows::fs::OpenOptionsExt;
        if !token(name){return None}
        let f=fs::OpenOptions::new().access_mode(0x80).share_mode(7)
            .custom_flags(0x0020_0000).open(windows_io_path(&self.path.join(name)).ok()?).ok()?;
        let m=f.metadata().ok()?;
        if !m.is_file()||is_link(&m){return None}
        win_identity(&f)
    }
    pub fn original(&self)->&Path {&self.path}
    pub fn access(&self)->PathBuf {
        #[cfg(target_os="linux")] {
            use std::os::fd::AsRawFd;
            PathBuf::from(format!("/proc/self/fd/{}",self.handle.as_raw_fd()))
        }
        #[cfg(windows)] { self.io_path.clone() }
        #[cfg(not(any(target_os="linux",windows)))] { self.path.clone() }
    }
    /// Evidence of the explicit internal extended spelling used by the same
    /// ordinary guarded file-read function. It is never a user-visible path.
    #[cfg(windows)]
    pub(crate) fn extended_file_io(&self,name:&str)->bool {
        token(name)&&windows_io_path(&self.path.join(name)).ok().is_some_and(|p|p.to_str().is_some_and(|s|s.starts_with(r"\\?\")))
    }
    pub fn regular(&self,name:&str)->io::Result<File>{
        if !token(name){return Err(invalid())}
        #[cfg(target_os="linux")]
        let file={
            use std::os::fd::AsRawFd;
            let pin=self.open_path_at(name)?;
            if !pin.metadata()?.is_file()||self.mount_id().zip(mount_for_file(&pin)).is_none_or(|(a,b)|a!=b){return Err(invalid())}
            File::open(format!("/proc/self/fd/{}",pin.as_raw_fd()))?
        };
        #[cfg(windows)]
        let file=winopen(&self.path.join(name),false)?;
        #[cfg(not(any(target_os="linux", windows)))]
        let file:File=return Err(io::Error::new(io::ErrorKind::Unsupported,"platform has no pinned implementation"));
        if !file.metadata()?.is_file(){return Err(invalid())}
        Ok(file)
    }
    #[cfg(target_os="linux")]
    fn open_path_at(&self,name:&str)->io::Result<File>{
        use std::os::fd::{AsRawFd,FromRawFd};
        let c=std::ffi::CString::new(name).map_err(|_|invalid())?;
        let fd=unsafe{libc::openat(self.handle.as_raw_fd(),c.as_ptr(),libc::O_PATH|libc::O_CLOEXEC|libc::O_NOFOLLOW)};
        if fd<0{return Err(io::Error::last_os_error())}
        Ok(unsafe{File::from_raw_fd(fd)})
    }
    // Backup-only: ordinary existing pinned parent, exclusive new leaf.
    pub(crate) fn backup_absent(&self,name:&str)->io::Result<()>{
        if !token(name){return Err(invalid())}
        match self.regular_handle(name){Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),_=>Err(io::Error::new(io::ErrorKind::AlreadyExists,"backup destination not verified absent"))}
    }
    pub(crate) fn backup_free(&self)->io::Result<u64>{
        #[cfg(target_os="linux")] {use std::os::fd::AsRawFd;let mut v=std::mem::MaybeUninit::<libc::statvfs>::uninit();if unsafe{libc::fstatvfs(self.handle.as_raw_fd(),v.as_mut_ptr())}!=0{return Err(io::Error::last_os_error())}let v=unsafe{v.assume_init()};v.f_bavail.checked_mul(v.f_frsize).ok_or_else(invalid)}
        #[cfg(windows)] {use std::os::windows::ffi::OsStrExt;use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;let w:Vec<u16>=self.io_path.as_os_str().encode_wide().chain(Some(0)).collect();let mut available=0u64;if unsafe{GetDiskFreeSpaceExW(w.as_ptr(),&mut available,std::ptr::null_mut(),std::ptr::null_mut())}==0{return Err(io::Error::last_os_error())}Ok(available)}
        #[cfg(not(any(target_os="linux",windows)))] {Err(invalid())}
    }
    pub(crate) fn backup_create(&self,name:&str)->io::Result<File>{
        if !token(name){return Err(invalid())}
        #[cfg(target_os="linux")] {use std::os::fd::{AsRawFd,FromRawFd};let c=std::ffi::CString::new(name).map_err(|_|invalid())?;let fd=unsafe{libc::openat(self.handle.as_raw_fd(),c.as_ptr(),libc::O_RDWR|libc::O_CREAT|libc::O_EXCL|libc::O_NOFOLLOW|libc::O_CLOEXEC,0o600)};if fd<0{return Err(io::Error::last_os_error())}Ok(unsafe{File::from_raw_fd(fd)})}
        #[cfg(windows)] {use std::os::windows::fs::OpenOptionsExt;fs::OpenOptions::new().read(true).write(true).create_new(true).share_mode(1).custom_flags(0x00200000).open(windows_io_path(&self.path.join(name))?)}
        #[cfg(not(any(target_os="linux",windows)))] {Err(invalid())}
    }
    pub(crate) fn backup_read(&self,name:&str)->io::Result<File>{
        #[cfg(target_os="linux")] {self.regular(name)}
        #[cfg(windows)] {use std::os::windows::fs::{OpenOptionsExt,MetadataExt};use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_ENCRYPTED,FILE_ATTRIBUTE_OFFLINE,FILE_ATTRIBUTE_RECALL_ON_OPEN,FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS};if !token(name){return Err(invalid())}let blocked=FILE_ATTRIBUTE_ENCRYPTED|FILE_ATTRIBUTE_OFFLINE|FILE_ATTRIBUTE_RECALL_ON_OPEN|FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;let m=self.regular_handle(name)?.metadata()?;if !m.is_file()||is_link(&m)||m.file_attributes()&blocked!=0{return Err(invalid())}
            let f=fs::OpenOptions::new().read(true).share_mode(1).custom_flags(0x00200000).open(windows_io_path(&self.path.join(name))?)?;let m=f.metadata()?;if !m.is_file()||is_link(&m)||m.file_attributes()&blocked!=0{return Err(invalid())}Ok(f)}
        #[cfg(not(any(target_os="linux",windows)))] {Err(invalid())}
    }
    pub(crate) fn backup_sync_parent(&self)->io::Result<bool>{
        #[cfg(target_os="linux")] {self.handle.sync_all()?;Ok(true)}
        #[cfg(windows)] {Ok(false)} // not a directory durability attestation
        #[cfg(not(any(target_os="linux",windows)))] {Err(invalid())}
    }
    pub fn read_range(&self,name:&str,offset:u64,count:usize)->io::Result<Vec<u8>>{
        let mut file=self.regular(name)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes=vec![0;count];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
    /// Check identity BEFORE any read, then read the same ordinary pinned
    /// handle. No payload is returned outside the local comparison module.
    pub(crate) fn read_witnessed(&self,name:&str,expected:&serde_json::Value,limit:usize)->io::Result<(Vec<u8>,serde_json::Value,u64)>{
        self.read_witnessed_with_links(name,expected,limit,false)
    }
    pub(crate) fn read_witnessed_unique(&self,name:&str,expected:&serde_json::Value,limit:usize)->io::Result<(Vec<u8>,serde_json::Value,u64)>{
        self.read_witnessed_with_links(name,expected,limit,true)
    }
    fn read_witnessed_with_links(&self,name:&str,expected:&serde_json::Value,limit:usize,unique:bool)->io::Result<(Vec<u8>,serde_json::Value,u64)>{
        let mut file=self.regular(name)?;
        let before=stable_stamp(&file,false)?;
        if &before!=expected{return Err(invalid())}
        let n=before["size"].as_u64().filter(|n|*n<=limit as u64).ok_or_else(invalid)?;
        fn links(f:&File)->io::Result<u64>{
            #[cfg(target_os="linux")] {use std::os::unix::fs::MetadataExt;Ok(f.metadata()?.nlink())}
            #[cfg(windows)] {use std::os::windows::io::AsRawHandle;use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};let mut x=BY_HANDLE_FILE_INFORMATION::default();if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut x)}==0{return Err(io::Error::last_os_error())}Ok(u64::from(x.nNumberOfLinks))}
            #[cfg(not(any(target_os="linux",windows)))] {let _=f;Err(invalid())}
        }
        let count=links(&file)?;if count==0||unique&&count!=1{return Err(invalid())}
        let mut bytes=Vec::new();(&mut file).take(limit as u64+1).read_to_end(&mut bytes)?;
        if bytes.len() as u64!=n||stable_stamp(&file,false)?!=before||links(&file)?!=count||self.regular_stamp(name)?!=before||self.resource_stamp(name)?["link_count"].as_u64()!=Some(count){return Err(invalid())}
        Ok((bytes,before,count))
    }
    pub fn read(&self,name:&str,limit:usize)->io::Result<(Vec<u8>,bool)>{
        let file=self.regular(name)?;
        let mut bytes=Vec::new();
        file.take(limit as u64+1).read_to_end(&mut bytes)?;
        let cut=bytes.len()>limit;
        bytes.truncate(limit);
        Ok((bytes,cut))
    }
    pub fn read_relative(&self,relative:&str,limit:usize)->io::Result<(Vec<u8>,bool)>{
        let Some((leading,name))=relative.rsplit_once('/') else{return self.read(relative,limit)};
        let mut descendants:Vec<Self>=Vec::new();
        for p in leading.split('/'){
            let d=descendants.last().unwrap_or(self).child(p)?;
            #[cfg(target_os="linux")] if self.mount_id().zip(d.mount_id()).is_none_or(|(a,b)|a!=b){return Err(invalid())}
            descendants.push(d);
        }
        descendants.last().unwrap_or(self).read(name,limit)
    }
}
#[cfg(windows)]
pub fn is_link(meta:&fs::Metadata)->bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_type().is_symlink()||meta.file_attributes()&0x400!=0
}
#[cfg(not(windows))]
pub fn is_link(meta:&fs::Metadata)->bool{meta.file_type().is_symlink()}
// Windows extended spelling is only an internal I/O adapter. Public paths,
// lexical scope, physical identity and database keys always remain ordinary.
#[cfg(any(windows,test))]
fn long_windows_spelling(raw:&str)->io::Result<String>{
    let normal=raw.replace('/',"\\");
    let units=normal.encode_utf16().count();
    let a=normal.as_bytes();
    if a.len()<3||!a[0].is_ascii_alphabetic()||a[1]!=b':'||a[2]!=b'\\'||units>=32760||normal.chars().any(|c|c.is_control()){return Err(invalid())}
    if units<260{return Ok(normal)}
    for part in normal[3..].split('\\'){
        if !token(part)||part.encode_utf16().count()>255||part.ends_with(['.',' '])||part.chars().any(|c|matches!(c,'<'|'>'|'"'|'|'|'?'|'*')){return Err(invalid())}
        let base=part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if ["CON","PRN","AUX","NUL","CLOCK$","CONIN$","CONOUT$"].contains(&base.as_str())||
            (base.starts_with("COM")||base.starts_with("LPT"))&&base.chars().count()==4&&base.chars().last().is_some_and(|c|c.is_ascii_digit()||matches!(c,'¹'|'²'|'³')){return Err(invalid())}
    }
    Ok(format!(r"\\?\{normal}"))
}
#[cfg(windows)]
fn windows_io_path(path:&Path)->io::Result<PathBuf>{
    use std::path::Prefix;
    if !clean_absolute(path)||!matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_))){return Err(invalid())}
    Ok(PathBuf::from(long_windows_spelling(path.to_str().ok_or_else(invalid)?)?))
}
#[cfg(test)]
mod extended_path_tests{
    use super::*;
    #[test]fn long_path_spellings_are_internal_literal_drive_only(){
        let short=r"C:\ordinary\README.md";
        assert_eq!(long_windows_spelling(short).unwrap(),short);
        let tail=std::iter::repeat_n("很长 的中文目录子目录",26).chain(Some("README.md")).collect::<Vec<_>>().join("/");
        let long=format!("C:/{tail}");
        assert!(long.encode_utf16().count()>=260);
        let got=long_windows_spelling(&long).unwrap();
        assert_eq!(got,format!(r"\\?\{}",long.replace('/',"\\")));
        for p in [format!("C:/../{tail}"),format!("//server/share/{tail}"),format!(r"\\?\{long}"),format!("C:/CON/{tail}"),format!("C:/x./{tail}"),format!("C:/x /{tail}"),format!("C:/folder/{}", "abc".repeat(12000)),format!("C:/{}", "界".repeat(257))]{
            assert!(long_windows_spelling(&p).is_err(),"acceptance of invalid long spelling");
        }
        let short_utf16=format!("C:/{}", "a".repeat(254));
        assert_eq!(short_utf16.encode_utf16().count(),257);
        assert!(!long_windows_spelling(&short_utf16).unwrap().starts_with(r"\\?\"));
        let long_utf16=format!("C:/abc/{}/😀","字".repeat(250));
        assert_eq!(long_utf16.encode_utf16().count(),260);
        assert!(long_windows_spelling(&long_utf16).unwrap().starts_with(r"\\?\"));

    }
}
#[cfg(windows)]
fn winopen(path:&Path,dir:bool)->io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const OPEN_REPARSE_POINT:u32=0x0020_0000;
    const BACKUP_SEMANTICS:u32=0x0200_0000;
    // Retained handles disallow share-delete/write for real dirs, pinning ancestors
    // during still-path-based Windows enumeration. Fail closed rather than weaken.
    let f=fs::OpenOptions::new().read(true).share_mode(if dir{1}else{1|2})
        .custom_flags(OPEN_REPARSE_POINT|BACKUP_SEMANTICS).open(windows_io_path(path)?)?;
    let m=f.metadata()?;
    if is_link(&m){return Err(io::Error::new(io::ErrorKind::InvalidData,"pinned_link_or_reparse"))}
    if if dir{!m.is_dir()}else{!m.is_file()} {return Err(io::Error::new(io::ErrorKind::InvalidData,"pinned_wrong_object_type"))}
    Ok(f)
}

#[cfg(target_os="linux")]
pub(crate) fn linux_identity(meta:&fs::Metadata)->Option<serde_json::Value>{
    use std::os::unix::fs::MetadataExt;
    (meta.ino()!=0).then(||serde_json::json!({"volume_id":format!("dev-{:x}",meta.dev()),"file_id":format!("{:x}",meta.ino())}))
}

#[cfg(windows)]
fn win_identity(f:&File)->Option<serde_json::Value> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
    let mut info=BY_HANDLE_FILE_INFORMATION::default();
    if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut info)}==0{return None}
    let file=((info.nFileIndexHigh as u64)<<32)|info.nFileIndexLow as u64;
    (file!=0).then(||serde_json::json!({"volume_id":format!("win-{:08x}",info.dwVolumeSerialNumber),"file_id":format!("{file:016x}")}))
}

pub(crate) fn stable_stamp(f:&File,directory:bool)->io::Result<serde_json::Value>{
    use serde_json::json;
    let m=f.metadata()?;
    if is_link(&m){return Err(io::Error::new(io::ErrorKind::InvalidData,"pinned_link_or_reparse"))}
    if if directory{!m.is_dir()}else{!m.is_file()}{return Err(io::Error::new(io::ErrorKind::InvalidData,"pinned_wrong_object_type"))}
    #[cfg(target_os="linux")] {
        use std::os::unix::fs::MetadataExt;
        let id=linux_identity(&m).ok_or_else(invalid)?;
        Ok(json!({"identity":id,"size":m.len(),"modified":[m.mtime(),m.mtime_nsec()],
            "changed":[m.ctime(),m.ctime_nsec()],"mode":m.mode()}))
    }
    #[cfg(windows)] {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandleEx,FileBasicInfo,FILE_BASIC_INFO};
        let id=win_identity(f).ok_or_else(invalid)?;
        let mut info=std::mem::MaybeUninit::<FILE_BASIC_INFO>::uninit();
        if unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),FileBasicInfo,info.as_mut_ptr().cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32)}==0{return Err(io::Error::last_os_error())}
        let i=unsafe{info.assume_init()};
        if i.ChangeTime<=0||i.LastWriteTime<=0{return Err(invalid())}
        Ok(json!({"identity":id,"size":m.len(),"modified":i.LastWriteTime,"changed":i.ChangeTime,"mode":i.FileAttributes}))
    }
    #[cfg(not(any(target_os="linux",windows)))] {Err(invalid())}
}

#[cfg(target_os="linux")]
fn mount_for_file(f:&File)->Option<u64>{
    use std::os::fd::AsRawFd;
    let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",f.as_raw_fd())).ok()?;
    info.lines().find_map(|l|l.strip_prefix("mnt_id:").and_then(|v|v.trim().parse().ok()))
}

//! Read-only Win32 identity adapter. No process, credential, or destructive API.
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileIdentity {
    pub volume_serial: u32,
    pub file_index: u64,
    pub hard_link_count: u32,
    pub is_directory: bool,
    /// True means this represents the link/reparse point itself, never its target.
    pub is_reparse_point: bool,
}

#[derive(Debug)]
pub enum ProbeError {
    UnsupportedPlatform,
    InvalidLocalAbsolutePath,
    UnavailableLocalDrive,
    AncestorReparsePoint,
    AncestorNotDirectory,
    Io(std::io::Error),
}
impl std::fmt::Display for ProbeError {
    fn fmt(&self, f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        match self {
            Self::UnsupportedPlatform=>f.write_str("Windows file identity is unavailable on this platform"),
            Self::InvalidLocalAbsolutePath=>f.write_str("invalid Windows local drive absolute path"),
            Self::UnavailableLocalDrive=>f.write_str("drive is not an available locally mounted volume"),
            Self::AncestorReparsePoint=>f.write_str("refusing to traverse a Windows ancestor reparse point"),
            Self::AncestorNotDirectory=>f.write_str("a path ancestor is not a directory"),
            Self::Io(e)=>write!(f,"Windows metadata query failed: {e}"),
        }
    }
}
impl std::error::Error for ProbeError {
    fn source(&self)->Option<&(dyn std::error::Error+'static)> {
        match self {Self::Io(e)=>Some(e),_=>None}
    }
}

pub fn windows_platform()->bool {cfg!(windows)}

/// Query exact metadata. Local drive paths only; reporting cannot imply traversal is safe.
/// Reparse ancestors are rejected, and a reparse leaf is opened as a link, never as its target.
pub fn probe_file_identity(path:&Path)->Result<FileIdentity,ProbeError> {
    #[cfg(windows)] { native::probe(path) }
    #[cfg(not(windows))] { let _=path; Err(ProbeError::UnsupportedPlatform) }
}

#[cfg(any(windows,test))]
fn extended_parts(path:&[u16])->Result<(Vec<u16>,Vec<usize>),ProbeError> {
    const S:u16=b'\\' as u16;
    const P:[u16;4]=[S,S,b'?' as u16,S];
    let extended=path.starts_with(&P);
    let input=if extended { &path[4..] } else { path };
    let mut input=input.to_vec();
    if !extended { for c in &mut input { if *c==b'/' as u16 { *c=S } } }
    if input.len()<3 || input.len()>32760 || input[0]>127 || !(input[0] as u8).is_ascii_alphabetic()
        || input[1]!=b':' as u16 || input[2]!=S {
        return Err(ProbeError::InvalidLocalAbsolutePath);
    }
    let mut cursor=P.to_vec();
    cursor.extend_from_slice(&input[..3]);
    let mut levels=vec![cursor.len()];
    if input.len()==3 {return Ok((cursor,levels))}
    let mut remaining=&input[3..];
    while remaining.last()==Some(&S) { remaining=&remaining[..remaining.len()-1]; }
    for part in remaining.split(|c|*c==S) {
        let dot=b'.' as u16;
        if part.is_empty() || part.len()>255 || part==[dot] || part==[dot,dot]
            || part.iter().any(|&c|c<32 || [b'/',b':',b'*',b'?',b'"',b'<',b'>',b'|'].iter().any(|&x|u16::from(x)==c)) {
            return Err(ProbeError::InvalidLocalAbsolutePath);
        }
        if cursor.last()!=Some(&S){cursor.push(S);}
        cursor.extend_from_slice(part);
        levels.push(cursor.len());
    }
    Ok((cursor,levels))
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{mem::MaybeUninit,os::windows::ffi::OsStrExt,ptr::null};
    use windows_sys::Win32::Foundation::{CloseHandle,HANDLE,INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW,GetDriveTypeW,GetFileInformationByHandle,GetVolumeNameForVolumeMountPointW,
        BY_HANDLE_FILE_INFORMATION,FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_REPARSE_POINT,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_LIST_DIRECTORY,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,OPEN_EXISTING,
    };

    pub(super) struct ReadHandle(pub(super) HANDLE);
    impl Drop for ReadHandle {
        fn drop(&mut self) { unsafe {CloseHandle(self.0);} }
    }
    pub(super) fn probe(path:&Path)->Result<FileIdentity,ProbeError> { Ok(guarded(path,false)?.0) }
    pub(super) fn guarded(path:&Path, final_is_directory:bool)->Result<(FileIdentity,Vec<ReadHandle>,Vec<u16>,[u16;64]),ProbeError> {
        let (mut full,levels)=extended_parts(&path.as_os_str().encode_wide().collect::<Vec<_>>())?;
        // Refuse remote/mapped drives before probing a file. Require a volume mount
        // identity so SUBST-to-directory aliases do not bypass inspected ancestors.
        let drive=[full[4],full[5],full[6],0];
        if !matches!(unsafe{GetDriveTypeW(drive.as_ptr())},2|3|5|6) {
            return Err(ProbeError::UnavailableLocalDrive);
        }
        let mut volume=[0u16;64];
        if unsafe {GetVolumeNameForVolumeMountPointW(drive.as_ptr(),volume.as_mut_ptr(),volume.len() as u32)}==0 {
            return Err(ProbeError::Io(std::io::Error::last_os_error()));
        }
        full.push(0);
        let total=levels.len();
        // Hold ancestor handles without SHARE_WRITE/DELETE for the duration of this probe.
        // Refuse on sharing collisions rather than accepting racy identity.
        let mut ancestors=Vec::new();
        for (index,end) in levels.into_iter().enumerate() {
            let next=full[end];full[end]=0;
            let access=FILE_READ_ATTRIBUTES | if index+1<total || final_is_directory { FILE_LIST_DIRECTORY } else {0};
            // Only metadata access. BACKUP_SEMANTICS allows directory handles; no privilege
            // adjustment. OPEN_REPARSE_POINT prevents following the final component.
            let raw=unsafe {CreateFileW(full.as_ptr(),access,FILE_SHARE_READ,
                null(),OPEN_EXISTING,FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut())};
            full[end]=next;
            if raw==INVALID_HANDLE_VALUE {return Err(ProbeError::Io(std::io::Error::last_os_error()));}
            let handle=ReadHandle(raw);
            let mut result=MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
            if unsafe {GetFileInformationByHandle(handle.0,result.as_mut_ptr())}==0 {
                return Err(ProbeError::Io(std::io::Error::last_os_error()));
            }
            let result=unsafe {result.assume_init()};
            let is_reparse=result.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT !=0;
            let is_dir=result.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY !=0;
            if index+1<total {
                if is_reparse {return Err(ProbeError::AncestorReparsePoint);}
                if !is_dir {return Err(ProbeError::AncestorNotDirectory);}
                ancestors.push(handle);
                continue;
            }
            let identity=FileIdentity {
                volume_serial:result.dwVolumeSerialNumber,
                file_index:(u64::from(result.nFileIndexHigh)<<32) | u64::from(result.nFileIndexLow),
                hard_link_count:result.nNumberOfLinks,
                is_directory:is_dir,
                is_reparse_point:is_reparse,
            };
            ancestors.push(handle);
            full.pop();
            return Ok((identity,ancestors,full,volume));
        }
        Err(ProbeError::InvalidLocalAbsolutePath)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_unicode_path_and_extended_prefix_have_identical_components() {
        let piece="测".repeat(90);
        let ordinary=format!(r"D:\{}\{}\{}\{}",piece,piece,piece,"复习.txt");
        assert!(ordinary.encode_utf16().count()>260);
        let prefixed=format!(r"\\?\{}",ordinary);
        let a=extended_parts(&ordinary.encode_utf16().collect::<Vec<_>>()).unwrap();
        let b=extended_parts(&prefixed.encode_utf16().collect::<Vec<_>>()).unwrap();
        assert_eq!(a,b);
        assert_eq!(String::from_utf16(&a.0).unwrap(),prefixed);
        assert_eq!(String::from_utf16(&a.0[..a.1[0]]).unwrap(),r"\\?\D:\");
    }
    #[test]
    fn rejects_relative_escape_unc_device_stream_and_nul() {
        for p in [r"C:foo",r"C:\x\..\y",r"\\host\share",r"\\?\UNC\host\share",
                  r"\\.\C:\file",r"X:\x:stream","C:\\x\0y",r"\\?\C:/folder"] {
            assert!(matches!(extended_parts(&p.encode_utf16().collect::<Vec<_>>()),Err(ProbeError::InvalidLocalAbsolutePath)));
        }
    }
    #[test]
    #[cfg(not(windows))]
    fn non_windows_is_explicit_unsupported() {
        assert!(!windows_platform());
        assert!(matches!(probe_file_identity(Path::new("/tmp")),Err(ProbeError::UnsupportedPlatform)));
    }
    #[test]
    #[cfg(windows)]
    fn a_real_hardlink_shares_volume_and_file_id_in_temp() {
        let root=std::env::temp_dir().join(format!("lpm-native-{}-identity",std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let a=root.join("a");let b=root.join("b");
        let result=(|| {
            std::fs::write(&a,b"fixture")?;
            std::fs::hard_link(&a,&b)?;
            let x=probe_file_identity(&a).unwrap();
            let y=probe_file_identity(&b).unwrap();
            assert_eq!(x,y);
            assert!(x.hard_link_count>=2);
            assert!(!x.is_reparse_point && !x.is_directory);
            Ok::<_,std::io::Error>(())
        })();
        let _=std::fs::remove_file(a);let _=std::fs::remove_file(b);let _=std::fs::remove_dir(root);
        result.unwrap();
    }
}

mod locks;
pub use locks::{try_instance_mutex,try_default_window_mutex,try_normal_default_window_mutex,try_operation_lock,try_runtime_guard,try_metadata_guard,InstanceGuard,OperationGuard,RuntimeGuard,LockError};

mod registry;
pub use registry::{read_installation_registry, InstallationSnapshot, InstallationObservation, ProductRegistration};
pub use registry::{read_uninstall_registry,UninstallInventory,UninstallRecord,RegistryIssue,RegistryHive,RegistryView};
pub mod installed_software_candidates;
pub use installed_software_candidates::{read_installed_software_candidates,project_installed_software_candidates,InstalledSoftwareInventory,InstalledSoftwareCandidate,ComponentHint,LocationHint,PatchHint,RegistrationIdentity,SourceCoverage};

mod shortcut;
pub use shortcut::{read_shortcut,ShortcutError,ShortcutFields};

/// Read only the OS creation time of a PID. The value is Windows FILETIME ticks
/// (100 ns since the Windows epoch), opaque on this interface. No command line,
/// executable contents, token, environment, or process memory is accessed.
/// A zero value, missing PID, or inaccessible PID is not a valid identity proof.
pub fn process_creation_ticks(pid:u32)->Result<u64,ProbeError>{
    #[cfg(windows)] {
        use std::mem::zeroed;
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetProcessTimes,OpenProcess,PROCESS_QUERY_LIMITED_INFORMATION};
        if pid==0 {return Err(ProbeError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput,"missing process identifier")));}
        let raw=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid)};
        if raw.is_null(){return Err(ProbeError::Io(std::io::Error::last_os_error()));}
        let h=native::ReadHandle(raw);
        let (mut created,mut exited,mut kernel,mut user):(FILETIME,FILETIME,FILETIME,FILETIME)=unsafe{zeroed()};
        if unsafe{GetProcessTimes(h.0,&mut created,&mut exited,&mut kernel,&mut user)}==0{
            return Err(ProbeError::Io(std::io::Error::last_os_error()));
        }
        let ticks=(u64::from(created.dwHighDateTime)<<32)|u64::from(created.dwLowDateTime);
        if ticks==0{return Err(ProbeError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData,"process creation time unavailable")));}
        Ok(ticks)
    }
    #[cfg(not(windows))] {let _=pid;Err(ProbeError::UnsupportedPlatform)}
}
#[cfg(test)]
#[test]
fn process_time_only_current_pid_or_platform_unsupported(){
    #[cfg(windows)] {assert!(process_creation_ticks(std::process::id()).unwrap()>0);}
    #[cfg(not(windows))] {assert!(matches!(process_creation_ticks(std::process::id()),Err(ProbeError::UnsupportedPlatform)));}
}

pub mod fingerprint;
mod job;
pub use job::{ChildJob,JobPolicy};

pub mod credential;
/// Return a file opened while all ancestors/leaf are guarded. The final read handle
/// denies write/delete sharing, and subsequently drives both identity and byte reads.
#[cfg(windows)]
pub fn open_guarded_reader(path:&Path)->Result<std::fs::File,ProbeError>{
 use std::os::windows::fs::OpenOptionsExt;
 use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT,FILE_SHARE_READ};
 let(expected,guards,_,_)=native::guarded(path,false)?;
 if expected.is_directory||expected.is_reparse_point{return Err(ProbeError::AncestorReparsePoint)}
 let f=std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(ProbeError::Io)?;
 if open_identity(&f)?!=expected{return Err(ProbeError::InvalidLocalAbsolutePath)}
 drop(guards);Ok(f)
}
#[cfg(windows)]
pub fn open_identity(f:&std::fs::File)->Result<FileIdentity,ProbeError>{
 use std::os::windows::io::AsRawHandle;use std::mem::MaybeUninit;
 use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION,FILE_ATTRIBUTE_REPARSE_POINT,FILE_ATTRIBUTE_DIRECTORY};
 let mut out=MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
 if unsafe{GetFileInformationByHandle(f.as_raw_handle().cast(),out.as_mut_ptr())}==0{return Err(ProbeError::Io(std::io::Error::last_os_error()))}
 let v=unsafe{out.assume_init()};Ok(FileIdentity{volume_serial:v.dwVolumeSerialNumber,file_index:(u64::from(v.nFileIndexHigh)<<32)|u64::from(v.nFileIndexLow),hard_link_count:v.nNumberOfLinks,is_directory:v.dwFileAttributes&FILE_ATTRIBUTE_DIRECTORY!=0,is_reparse_point:v.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT!=0})
}

mod wake;
pub use wake::{LocationInbox,WakeError,WakeRequest,local_location_path,send_wake,send_default_wake,send_normal_default_wake};
mod reparse;
pub use reparse::{probe_reparse_leaf,ReparseLeaf};
pub mod folder_picker;
#[cfg(windows)]
pub mod explorer;

#[cfg(windows)]
pub mod supervised;

#[cfg(windows)]
pub mod recovery_process;

#[cfg(windows)]
pub mod port_probe;

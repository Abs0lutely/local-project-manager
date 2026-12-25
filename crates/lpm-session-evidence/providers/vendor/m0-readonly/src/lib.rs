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
    pub(super) fn probe_chain(path:&Path)->Result<Vec<FileIdentity>,ProbeError>{
        let (_,guards,_,_)=guarded(path,false)?;
        let mut ids=Vec::with_capacity(guards.len());
        for h in &guards {
            let mut raw=MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
            if unsafe{GetFileInformationByHandle(h.0,raw.as_mut_ptr())}==0{
                return Err(ProbeError::Io(std::io::Error::last_os_error()))
            }
            let r=unsafe{raw.assume_init()};
            let id=FileIdentity{volume_serial:r.dwVolumeSerialNumber,file_index:(u64::from(r.nFileIndexHigh)<<32)|u64::from(r.nFileIndexLow),
                hard_link_count:r.nNumberOfLinks,is_directory:r.dwFileAttributes&FILE_ATTRIBUTE_DIRECTORY!=0,is_reparse_point:r.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT!=0};
            if id.file_index==0||id.is_reparse_point{return Err(ProbeError::InvalidLocalAbsolutePath)}
            ids.push(id);
        }
        Ok(ids)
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

mod registry;
pub use registry::{read_uninstall_registry_scoped,UninstallInventory,UninstallRecord,RegistryIssue,RegistryHive,RegistryView};
mod shortcut;
pub use shortcut::{read_shortcut_scoped,ShortcutError,ShortcutFields};

/// QA provider seam: expose only a scoped metadata/read handle while every
/// ancestor remains guarded. No arbitrary target operations are supplied.
#[cfg(windows)]
pub fn with_pinned<T>(
    path:&Path,directory:bool,
    read:impl FnOnce(FileIdentity,&mut std::fs::File)->T,
)->Result<T,ProbeError>{
    use std::{fs::File,mem::ManuallyDrop,os::windows::io::FromRawHandle};
    let (identity,guards,_,_)=native::guarded(path,true)?;
    if identity.is_directory!=directory||identity.is_reparse_point{
        return Err(ProbeError::InvalidLocalAbsolutePath);
    }
    let handle=guards.last().ok_or(ProbeError::InvalidLocalAbsolutePath)?.0;
    // The guard owns the HANDLE; FILE_READ_DATA / FILE_LIST_DIRECTORY
    // is exactly the access bit already held by the guarded native path.
    let mut file=ManuallyDrop::new(unsafe{File::from_raw_handle(handle)});
    Ok(read(identity,&mut file))
}

/// Metadata only: physical identities from volume root through the selected
/// object, with all non-reparse ancestors held against write/delete sharing.
#[cfg(windows)]
pub fn pinned_identity_chain(path:&Path)->Result<Vec<FileIdentity>,ProbeError>{
    native::probe_chain(path)
}

//! Read only the class of a validated local leaf reparse point. Never resolve it.
use std::path::Path;
use crate::ProbeError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReparseLeaf {
    /// The same Windows tag covers ordinary directory junctions and volume mount points.
    JunctionOrMountPoint,
    SymbolicLink,
    /// Unsupported tag. Never treat this as an ordinary file, even if data is unknown.
    Unknown,
}

#[cfg(any(windows,test))]
const MOUNT_POINT:u32=0xA000_0003;
#[cfg(any(windows,test))]
const SYMBOLIC_LINK:u32=0xA000_000C;

#[cfg(any(windows,test))]
fn classify(data:&[u8])->Option<ReparseLeaf> {
    fn u16_at(data:&[u8],at:usize)->Option<usize>{Some(u16::from_le_bytes(data.get(at..at+2)?.try_into().ok()?) as usize)}
    fn u32_at(data:&[u8],at:usize)->Option<u32>{Some(u32::from_le_bytes(data.get(at..at+4)?.try_into().ok()?))}
    let tag=u32_at(data,0)?;
    // Known reserved tags cannot identify a reparse payload. Non-Microsoft
    // providers use a GUID header; do not decode or expose any provider data.
    if tag <= 1 {return None;}
    let announced=u16_at(data,4)?;
    let header=if tag&0x8000_0000 != 0 {8usize}else{24usize};
    if header.checked_add(announced)? != data.len(){return None;}
    let (kind,fixed)=match tag{
        MOUNT_POINT=>(ReparseLeaf::JunctionOrMountPoint,8),
        SYMBOLIC_LINK=>(ReparseLeaf::SymbolicLink,12),
        _=>return Some(ReparseLeaf::Unknown)
    };
    let payload=&data[header..];
    let path_buffer=payload.get(fixed..)?;
    if path_buffer.len()%2!=0{return None;}
    for (offset,length) in [(u16_at(payload,0)?,u16_at(payload,2)?),(u16_at(payload,4)?,u16_at(payload,6)?)] {
        if offset%2!=0 || length%2!=0 || offset.checked_add(length)?>path_buffer.len(){return None;}
    }
    if u16_at(payload,2)?==0{return None;}
    if kind==ReparseLeaf::SymbolicLink && u32_at(payload,8)? > 1 {return None;}
    Some(kind)
}

/// `Ok(None)` means the verified leaf has no reparse attribute; malformed or
/// unqueryable metadata refuses rather than misclassifying the object as ordinary.
/// Intermediate reparse points are refused by the existing guarded open.
pub fn probe_reparse_leaf(path:&Path)->Result<Option<ReparseLeaf>,ProbeError>{
    #[cfg(not(windows))]
    {let _=path;Err(ProbeError::UnsupportedPlatform)}
    #[cfg(windows)]
    {
        use std::ptr::null_mut;
        use windows_sys::Win32::System::IO::DeviceIoControl;
        const FSCTL_GET_REPARSE_POINT:u32=0x0009_00A8;
        const MAXIMUM_REPARSE_DATA_BUFFER_SIZE:usize=16*1024;
        let (identity,guards,_,_)=crate::native::guarded(path,false)?;
        if !identity.is_reparse_point {return Ok(None);}
        // No reopen by name, no input buffer, and no file reads or target access.
        let handle=guards.last().ok_or(ProbeError::InvalidLocalAbsolutePath)?;
        let mut out=vec![0u8;MAXIMUM_REPARSE_DATA_BUFFER_SIZE];
        let mut written=0u32;
        let ok=unsafe{DeviceIoControl(handle.0,FSCTL_GET_REPARSE_POINT,std::ptr::null(),0,
            out.as_mut_ptr().cast(),out.len() as u32,&mut written,null_mut())};
        if ok==0{return Err(ProbeError::Io(std::io::Error::last_os_error()));}
        let bytes=out.get(..written as usize).ok_or_else(bad_data)?;
        classify(bytes).map(Some).ok_or_else(bad_data)
    }
}
#[cfg(windows)]
fn bad_data()->ProbeError {
    ProbeError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData,"malformed Win32 reparse metadata"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(tag:u32,payload:&[u8])->Vec<u8>{
        let mut d=tag.to_le_bytes().to_vec();
        d.extend((payload.len() as u16).to_le_bytes()); d.extend([0,0]);
        if tag&0x8000_0000==0 {d.extend([1;16]);}
        d.extend_from_slice(payload);d
    }
    fn known(tag:u32)->Vec<u8>{
        let mut d=vec![0,0,2,0,2,0,2,0];
        if tag==SYMBOLIC_LINK{d.extend([1,0,0,0]);}
        d.extend([65,0,66,0]);
        raw(tag,&d)
    }
    #[test]
    fn known_types_and_unknown_providers_are_distinct(){
        assert_eq!(classify(&known(MOUNT_POINT)),Some(ReparseLeaf::JunctionOrMountPoint));
        assert_eq!(classify(&known(SYMBOLIC_LINK)),Some(ReparseLeaf::SymbolicLink));
        assert_eq!(classify(&raw(0x8000_001B,&[1,2])),Some(ReparseLeaf::Unknown));
        assert_eq!(classify(&raw(0x0000_F013,&[1,2])),Some(ReparseLeaf::Unknown));
    }
    #[test]
    fn corrupt_lengths_offsets_and_flags_never_classify(){
        for tag in [MOUNT_POINT,SYMBOLIC_LINK]{
            let valid=known(tag);
            for len in 0..valid.len(){assert_eq!(classify(&valid[..len]),None);}
            let mut extra=valid.clone();extra.push(0);assert_eq!(classify(&extra),None);
            let mut odd=valid.clone();odd[8]=1;assert_eq!(classify(&odd),None);
            let mut missing=valid.clone();missing[10]=0;assert_eq!(classify(&missing),None);
            let mut out_of_bounds=valid.clone();out_of_bounds[12]=56;assert_eq!(classify(&out_of_bounds),None);
        }
        let mut flags=known(SYMBOLIC_LINK);flags[16]=128;assert_eq!(classify(&flags),None);
        assert_eq!(classify(&raw(1,&[])),None);
        let provider=raw(0x0000_F013,&[1,2]); assert_eq!(classify(&provider[..8]),None);
    }
    #[cfg(not(windows))]
    #[test]
    fn platform_refusal_never_claims_absence(){
        assert!(matches!(probe_reparse_leaf(Path::new("/nonexistent")),Err(ProbeError::UnsupportedPlatform)));
    }
}

//! Local static Shell Link inspection only. Never resolve a link or launch anything.
use super::{Path,ProbeError};
use std::ffi::OsString;

pub struct ShortcutFields {
    pub target:OsString,
    /// Private local metadata: never write to diagnostics or normal debug formatting.
    pub arguments:OsString,
    pub working_directory:Option<OsString>,
    /// Private static metadata only; never open this location or log its value.
    pub icon_location:Option<ShortcutIconLocation>,
}

pub struct ShortcutIconLocation {
    pub path:OsString,
    /// Signed shell icon ordinal / resource ID, as stored in the shortcut.
    pub index:i32,
}
impl std::fmt::Debug for ShortcutFields{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        f.debug_struct("ShortcutFields").field("has_arguments",&!self.arguments.is_empty())
          .field("has_working_directory",&self.working_directory.is_some())
          .field("has_icon_location",&self.icon_location.is_some()).finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub enum ShortcutError{
    UnsupportedPlatform,
    InvalidLocalShortcut,
    UnsafeTarget,
    Rejected {stage: &'static str},
    Probe(ProbeError),
    Io(std::io::Error),
}
impl std::fmt::Display for ShortcutError{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        match self {
            Self::UnsupportedPlatform=>f.write_str("static shell link inspection needs Windows"),
            Self::InvalidLocalShortcut=>f.write_str("not a bounded, ordinary local Shell Link"),
            Self::UnsafeTarget=>f.write_str("shortcut_target_not_local"),
            Self::Rejected{stage}=>write!(f,"shortcut_static_rejected:{stage}"),
            Self::Probe(e)=>write!(f,"shortcut scope verification failed: {e}"),
            Self::Io(e)=>write!(f,"shortcut metadata I/O failed: {e}"),
        }
    }
}
impl std::error::Error for ShortcutError{}

pub fn read_shortcut_scoped(path:&Path,allow_target:&dyn Fn(&Path)->bool)->Result<ShortcutFields,ShortcutError>{
    #[cfg(windows)] {native::read(path,allow_target)}
    #[cfg(not(windows))] {let _=(path,allow_target);Err(ShortcutError::UnsupportedPlatform)}
}

#[cfg(any(windows,test))]
const MAX_LINK:usize=1024*1024;
#[cfg(any(windows,test))]
const STATIC_UNSUPPORTED_FLAGS:u32=0x100|0x200|0x1000|0x02000000|0x04000000;
#[cfg(any(windows,test))]
struct LocalBranch {
    target:Vec<u16>,
    #[allow(dead_code)] // Used by native Win32 only.
    volume_serial:u32,
    #[allow(dead_code)]
    string_start:usize,
    #[allow(dead_code)]
    flags:u32,
}
#[cfg(any(windows,test))]
fn denied(stage:&'static str)->ShortcutError{ShortcutError::Rejected{stage}}
#[cfg(any(windows,test))]
fn u32_at(bytes:&[u8],pos:usize)->Option<u32>{
    Some(u32::from_le_bytes(bytes.get(pos..pos.checked_add(4)?)?.try_into().ok()?))
}
#[cfg(any(windows,test))]
fn u16_at(bytes:&[u8],pos:usize)->Option<u16>{
    Some(u16::from_le_bytes(bytes.get(pos..pos.checked_add(2)?)?.try_into().ok()?))
}
#[cfg(any(windows,test))]
fn absolute_literal(units:&[u16],allow_root:bool)->Option<[u16;4]>{
    if units.contains(&(b'%' as u16))||String::from_utf16(units).is_err(){return None;}
    let (absolute,levels)=super::extended_parts(units).ok()?;
    // Do not accept normalized switches to reserved DOS-device or alternate
    // Win32 names on the static branch.
    let text=String::from_utf16(&absolute[7..]).ok()?;
    for part in text.split('\\').filter(|p|!p.is_empty()){
        if part.ends_with(['.',' ']){return None;}
        let head=part.split('.').next()?.to_ascii_uppercase();
        if ["CON","PRN","AUX","NUL","CONIN$","CONOUT$"].contains(&head.as_str())
            || (head.starts_with("COM")||head.starts_with("LPT")) &&
                head.chars().count()==4 && head.chars().last().is_some_and(|x|x.is_ascii_digit()||matches!(x,'¹'|'²'|'³')){
            return None;
        }
    }
    if !allow_root&&(levels.len()<2||matches!(units.last(),Some(47|92))){return None;}
    Some([absolute[4],absolute[5],absolute[6],0])
}
#[cfg(any(windows,test))]
fn preflight(data:&[u8])->Result<LocalBranch,ShortcutError>{
    const CLSID:[u8;16]=[1,0x14,2,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46];
    let fail=||ShortcutError::InvalidLocalShortcut;
    if data.len()<76 || data.len()>MAX_LINK || u32_at(data,0)!=Some(76) || data.get(4..20)!=Some(&CLSID){return Err(fail());}
    let flags=u32_at(data,20).ok_or_else(fail)?;
    if flags&STATIC_UNSUPPORTED_FLAGS!=0{return Err(denied("dynamic_target_flags"));}
    let mut offset=76;
    if flags&1!=0 {
        let n=u16_at(data,offset).ok_or_else(fail)? as usize;
        offset=offset.checked_add(2+n).ok_or_else(fail)?;
        if offset>data.len(){return Err(fail());}
    }
    if flags&2==0{return Err(denied("static_linkinfo_required"));}
    let total=u32_at(data,offset).ok_or_else(fail)? as usize;
    let h=u32_at(data,offset+4).ok_or_else(fail)? as usize;
    if h!=28&&h<36||h>total{return Err(fail());}
    let link_info=data.get(offset..offset.checked_add(total).ok_or_else(fail)?).ok_or_else(fail)?;
    let info=u32_at(link_info,8).ok_or_else(fail)?;
    let net=u32_at(link_info,20).ok_or_else(fail)? as usize;
    // M1 source scope deliberately has no Shell/COM fallback: if the same
    // explicit local record cannot prove a target, discard the link.
    if !((info==1&&net==0)||(info==3&&net!=0)){return Err(ShortcutError::UnsafeTarget);}
    let (target,volume_serial)=static_local_branch(link_info,h,net)
        .ok_or_else(||denied("static_local_literal"))?;
    Ok(LocalBranch{target,volume_serial,string_start:offset+total,flags})
}
#[cfg(any(windows,test))]
fn static_local_branch(info:&[u8],h:usize,net:usize)->Option<(Vec<u16>,u32)>{
    let volume=u32_at(info,12)? as usize;
    let base=u32_at(info,16)? as usize;
    let suffix=u32_at(info,24)? as usize;
    let vol_len=u32_at(info,volume)? as usize;
    // Network data is deliberately treated as opaque and never read or
    // passed to COM. Its bounded start separates stored local and suffix fields.
    let base_end=if net==0{suffix}else{net};
    if !(h<=volume&&volume.checked_add(vol_len)?<=base&&base<base_end&&suffix<info.len())||vol_len<17{return None;}
    if net!=0{
        let network_size=u32_at(info,net)? as usize; // Safe scalar only.
        if network_size<20||net.checked_add(network_size)? > suffix{return None;}
    }
    let volume_record=info.get(volume..volume+vol_len)?;
    if u32_at(volume_record,4)?!=3{return None;}
    let serial=u32_at(volume_record,8)?;
    let (base_units,suffix_units)=if h>=36{
        let bu=u32_at(info,28)? as usize;
        let su=u32_at(info,32)? as usize;
        if bu!=0||su!=0{
            if !(suffix<bu&&bu<su&&su<info.len()){return None;}
            // UTF-16 offsets are not necessarily aligned to file offsets.
            (terminated_utf16(info.get(bu..su)?)?,terminated_utf16(info.get(su..)?)?)
        }else{
            (terminated_ascii(info.get(base..base_end)?)?,terminated_ascii(info.get(suffix..)?)?)
        }
    }else{
        (terminated_ascii(info.get(base..base_end)?)?,terminated_ascii(info.get(suffix..)?)?)
    };
    absolute_literal(&base_units,true)?;
    let mut full=base_units;
    if !suffix_units.is_empty(){
        // Append the stored suffix as MS-SHLLINK specifies. Normalize only
        // the one boundary separator; refuse duplicate, device or parent paths.
        let slash=92;
        if suffix_units.starts_with(&[slash,slash]){return None;}
        match (full.last()==Some(&slash),suffix_units.first()==Some(&slash)) {
            (true,true)=>full.extend_from_slice(&suffix_units[1..]),
            (false,false)=>{full.push(slash);full.extend_from_slice(&suffix_units);},
            _=>full.extend_from_slice(&suffix_units),
        }
    }
    absolute_literal(&full,false)?;
    Some((full,serial))
}
#[cfg(any(windows,test))]
fn terminated_ascii(b:&[u8])->Option<Vec<u16>> {
    let p=b.get(..b.iter().position(|x|*x==0)?)?;
    p.is_ascii().then(||p.iter().map(|x|u16::from(*x)).collect())
}
#[cfg(any(windows,test))]
fn terminated_utf16(b:&[u8])->Option<Vec<u16>> {
    let mut out=Vec::new();
    for word in b.chunks_exact(2){
        let ch=u16::from_le_bytes(word.try_into().ok()?);
        if ch==0{return String::from_utf16(&out).ok().map(|_|out);}
        out.push(ch);
    }
    None
}
#[cfg(any(windows,test))]
#[allow(dead_code)]
fn stored_working_and_args(data:&[u8],branch:&LocalBranch)->Result<(Vec<u16>,Vec<u16>),ShortcutError>{
    let flags=branch.flags;
    let width=if flags&0x80!=0{2}else{1};
    let mut pos=branch.string_start;
    let mut fields=(Vec::new(),Vec::new());
    for flag in [4,8,16,32,64]{
        if flags&flag==0{continue;}
        let malformed=||denied("dual_string_data");
        let len=u16_at(data,pos).ok_or_else(malformed)? as usize;
        pos+=2;
        let end=pos.checked_add(len*width).ok_or_else(malformed)?;
        let v=data.get(pos..end).ok_or_else(malformed)?;
        pos=end;
        if flag!=16&&flag!=32{continue;}
        if width==1&&!v.is_ascii(){return Err(malformed());}
        let val=v.chunks_exact(width).map(|b|u16::from(b[0])|(u16::from(b.get(1).copied().unwrap_or_default())<<8)).collect::<Vec<_>>();
        if val.contains(&0)||String::from_utf16(&val).is_err(){return Err(malformed());}
        if flag==16 {fields.0=val;} else {fields.1=val;}
    }
    // No alternate target data can override this selected local branch.
    // Inspect only ExtraData block headers, never their private payloads.
    loop {
        let size=u32_at(data,pos).ok_or_else(||denied("dual_extra_data"))? as usize;
        if size==0{break;}
        if size<8||pos.checked_add(size).is_none_or(|end|end>data.len()){return Err(denied("dual_extra_data"));}
        let signature=u32_at(data,pos+4).ok_or_else(||denied("dual_extra_data"))?;
        if matches!(signature,0xa0000001|0xa0000006){return Err(denied("dual_dynamic_extra_data"));}
        pos+=size;
    }
    Ok(fields)
}
// The explicit icon locator is independent of an optional alternate
// IconEnvironmentDataBlock. Read literal StringData only, never the dynamic
// block or a shell translation. A dynamic-only locator remains absent.
#[cfg(any(windows,test))]
fn stored_icon_location(bytes:&[u8])->Option<(Vec<u16>,i32)> {
    let flags=u32_at(bytes,20)?;
    if flags&0x40==0{return None;}
    let mut pos=76usize;
    if flags&1!=0{pos=pos.checked_add(2+u16_at(bytes,pos)? as usize)?;}
    if flags&2!=0{pos=pos.checked_add(u32_at(bytes,pos)? as usize)?;}
    let width=if flags&0x80!=0{2}else{1};
    for flag in [4,8,16,32,64] {
        if flags&flag==0{continue;}
        let len=u16_at(bytes,pos)? as usize;
        pos=pos.checked_add(2)?;
        let end=pos.checked_add(len.checked_mul(width)?)?;
        let part=bytes.get(pos..end)?;
        pos=end;
        if flag!=64{continue;}
        // Do not guess the origin code page for legacy non-ASCII locators.
        if width==1&&!part.is_ascii(){return None;}
        let units=part.chunks_exact(width).map(|p|u16::from(p[0])|(u16::from(p.get(1).copied().unwrap_or(0))<<8)).collect::<Vec<_>>();
        icon_drive(&units)?;
        return Some((units,u32_at(bytes,56)? as i32));
    }
    None
}
#[cfg(any(windows,test))]
fn icon_drive(path:&[u16])->Option<[u16;4]>{
    absolute_literal(path,false)
}

#[cfg(windows)]
mod native{
    use super::*;
    use crate::native::guarded;
    use std::{fs::File,io::Read,mem::ManuallyDrop,os::windows::{ffi::OsStringExt,io::FromRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

    fn literal_icon(bytes:&[u8])->Option<ShortcutIconLocation>{
        let (path,index)=stored_icon_location(bytes)?;
        // Stored local shape only; do not even query the icon drive for M1.
        icon_drive(&path)?;
        Some(ShortcutIconLocation{path:OsString::from_wide(&path),index})
    }
    fn read_static(data:&[u8],branch:LocalBranch,allow_target:&dyn Fn(&Path)->bool)->Result<ShortcutFields,ShortcutError>{
        let drive=absolute_literal(&branch.target,false).ok_or_else(||denied("dual_local_literal"))?;
        let target=OsString::from_wide(&branch.target);
        if !allow_target(Path::new(&target)){return Err(denied("exact_target_not_in_selected_observations"));}
        if unsafe{GetDriveTypeW(drive.as_ptr())}!=3{return Err(denied("static_live_fixed_volume"));}

        let (tgt,_guards,_,_)=guarded(Path::new(&target),false).map_err(|_|denied("dual_local_target_unverified"))?;
        if tgt.is_reparse_point{return Err(denied("dual_target_reparse"));}
        if branch.volume_serial==0||tgt.volume_serial!=branch.volume_serial{return Err(denied("dual_volume_identity"));}
        let (work,args)=stored_working_and_args(data,&branch)?;
        let working=OsString::from_wide(&work);
        if !work.is_empty()&&absolute_literal(&work,true).is_none(){return Err(denied("dual_working_directory_not_local"));}
        let icon_location=literal_icon(data);
        Ok(ShortcutFields{target,arguments:OsString::from_wide(&args),
            working_directory:(!working.is_empty()).then_some(working),icon_location})
    }
    pub(super) fn read(path:&Path,allow_target:&dyn Fn(&Path)->bool)->Result<ShortcutFields,ShortcutError>{
        if !path.extension().and_then(|v|v.to_str()).is_some_and(|s|s.eq_ignore_ascii_case("lnk")){
            return Err(ShortcutError::InvalidLocalShortcut);
        }
        // Last access bit 1 secures FILE_READ_DATA on this ordinary file. No second read
        // by path: bridge the already guarded HANDLE to File without taking ownership.
        let (identity,guards,_,_)=guarded(path,true).map_err(ShortcutError::Probe)?;
        if identity.is_directory||identity.is_reparse_point{return Err(ShortcutError::InvalidLocalShortcut);}
        let h=guards.last().ok_or(ShortcutError::InvalidLocalShortcut)?.0;
        let file=ManuallyDrop::new(unsafe{File::from_raw_handle(h)});
        let meta=file.metadata().map_err(ShortcutError::Io)?;
        if meta.len()<76||meta.len()>MAX_LINK as u64{return Err(ShortcutError::InvalidLocalShortcut);}
        let mut bytes=Vec::new();
        (&*file).take((MAX_LINK+1) as u64).read_to_end(&mut bytes).map_err(ShortcutError::Io)?;
        read_static(&bytes,preflight(&bytes)?,allow_target)
    }
}

#[cfg(test)]
mod static_scope_tests {
    use super::*;
    fn fixture(branch:u32)->Vec<u8>{
        fn put(b:&mut[u8],p:usize,v:u32){b[p..p+4].copy_from_slice(&v.to_le_bytes());}
        let mut a=vec![0;76];
        put(&mut a,0,76);put(&mut a,20,2);
        a[4..20].copy_from_slice(&[1,0x14,2,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46]);
        let base=b"C:\\Fixture";
        let shell_len=if branch==3||branch==2{20}else{0};
        let net=47+base.len()+1;let suffix=net+shell_len;
        let mut info=vec![0u8;suffix+"sample.exe".len()+1];
        let size=info.len() as u32;
        for (p,v) in [(0,size),(4,28),(8,branch),(12,28),(16,47),(20,if shell_len==0{0}else{net as u32}),
            (24,suffix as u32),(28,19),(32,3),(36,123),(40,16)]{put(&mut info,p,v);}
        info[47..47+base.len()].copy_from_slice(base);
        if shell_len!=0{put(&mut info,net,shell_len as u32);}
        info[suffix..suffix+"sample.exe".len()].copy_from_slice(b"sample.exe");
        a.extend(info);a.extend([0u8;4]);a
    }
    #[test]
    fn literal_fixed_linkinfo_works_with_or_without_opaque_network_alternate(){
        for flags in [1,3] {
            let input=fixture(flags);
            let p=preflight(&input).unwrap();
            assert_eq!(p.volume_serial,123);
            assert_eq!(String::from_utf16(&p.target).unwrap(),"C:\\Fixture\\sample.exe");
            assert_eq!(stored_working_and_args(&input,&p).unwrap(),(vec![],vec![]));
        }
    }
    #[test]
    fn unproved_pidl_and_network_only_do_not_invoke_shell_fallback(){
        assert!(matches!(preflight(&fixture(2)),Err(ShortcutError::UnsafeTarget)));
        let mut input=fixture(1);input[20]=0;
        assert!(matches!(preflight(&input),Err(ShortcutError::Rejected{stage:"static_linkinfo_required"})));
        let mut flags=fixture(3);flags[21]=2;
        assert!(matches!(preflight(&flags),Err(ShortcutError::Rejected{stage:"dynamic_target_flags"})));
    }
}

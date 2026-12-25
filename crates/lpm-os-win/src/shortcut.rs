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
    Com{phase:&'static str,hresult:i32},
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
            Self::Com{phase,hresult}=>write!(f,"Shell Link {phase} failed ({hresult:#010x})"),
        }
    }
}
impl std::error::Error for ShortcutError{}

pub fn read_shortcut(path:&Path)->Result<ShortcutFields,ShortcutError>{
    #[cfg(windows)] {native::read(path)}
    #[cfg(not(windows))] {let _=path;Err(ShortcutError::UnsupportedPlatform)}
}

#[cfg(any(windows,test))]
const MAX_LINK:usize=1024*1024;
#[cfg(any(windows,test))]
const STATIC_UNSUPPORTED_FLAGS:u32=0x100|0x200|0x1000|0x02000000|0x04000000;
#[cfg(any(windows,test))]
enum StaticMode {
    LocalShell,
    Dual(LocalBranch),
}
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
fn preflight(data:&[u8])->Result<StaticMode,ShortcutError>{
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
    if flags&2!=0 {
        let total=u32_at(data,offset).ok_or_else(fail)? as usize;
        let h=u32_at(data,offset+4).ok_or_else(fail)? as usize;
        if h!=28&&h<36||h>total{return Err(fail());}
        let link_info=data.get(offset..offset.checked_add(total).ok_or_else(fail)?).ok_or_else(fail)?;
        let info=u32_at(link_info,8).ok_or_else(fail)?;
        let net=u32_at(link_info,20).ok_or_else(fail)? as usize;
        if info&2!=0 || net!=0{
            if info!=3||net==0{return Err(ShortcutError::UnsafeTarget);}
            let (target,volume_serial)=static_local_branch(link_info,h,net)
                .ok_or_else(||denied("dual_local_literal"))?;
            return Ok(StaticMode::Dual(LocalBranch{target,volume_serial,string_start:offset+total,flags}));
        }
    }
    Ok(StaticMode::LocalShell)
}
#[cfg(any(windows,test))]
fn static_local_branch(info:&[u8],h:usize,net:usize)->Option<(Vec<u16>,u32)>{
    let volume=u32_at(info,12)? as usize;
    let base=u32_at(info,16)? as usize;
    let suffix=u32_at(info,24)? as usize;
    let vol_len=u32_at(info,volume)? as usize;
    // Network data is deliberately treated as opaque and never read or
    // passed to COM. Its bounded start separates stored local and suffix fields.
    if !(h<=volume&&volume.checked_add(vol_len)?<=base&&base<net&&net.checked_add(20)?<=suffix&&suffix<info.len())||vol_len<17{return None;}
    let network_size=u32_at(info,net)? as usize; // Safe scalar only.
    if network_size<20||net.checked_add(network_size)? > suffix{return None;}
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
            (terminated_ascii(info.get(base..net)?)?,terminated_ascii(info.get(suffix..)?)?)
        }
    }else{
        (terminated_ascii(info.get(base..net)?)?,terminated_ascii(info.get(suffix..)?)?)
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
    use std::{fs::File,io::Read,mem::ManuallyDrop,os::windows::{ffi::{OsStrExt,OsStringExt},io::FromRawHandle},ptr::null_mut};
    use windows::core::{Interface,PCWSTR};
    use windows::Win32::System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,IPersistFile,CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,COINIT_DISABLE_OLE1DDE,STGM_READ,STGM_SHARE_DENY_WRITE};
    use windows::Win32::UI::Shell::{IShellLinkW,ShellLink,SLGP_RAWPATH};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

    struct Apartment;
    impl Drop for Apartment{fn drop(&mut self){unsafe{CoUninitialize();}}}
    fn mapped(phase:&'static str,e:windows::core::Error)->ShortcutError{
        ShortcutError::Com{phase,hresult:e.code().0}
    }
    fn query(run:impl FnOnce(&mut [u16])->windows::core::Result<()>,phase:&'static str)->Result<OsString,ShortcutError>{
        let mut data=vec![0u16;32768];run(&mut data).map_err(|e|mapped(phase,e))?;
        let end=data.iter().position(|x|*x==0).ok_or(ShortcutError::InvalidLocalShortcut)?;
        if end==data.len()-1{return Err(ShortcutError::InvalidLocalShortcut);}
        Ok(OsString::from_wide(&data[..end]))
    }
    fn local_path(value:&OsString)->bool{
        absolute_literal(&value.encode_wide().collect::<Vec<_>>(),true)
            .is_some_and(|drive|matches!(unsafe{GetDriveTypeW(drive.as_ptr())},2|3|5|6))
    }
    fn literal_icon(bytes:&[u8])->Option<ShortcutIconLocation>{
        let (path,index)=stored_icon_location(bytes)?;
        let drive=icon_drive(&path)?;
        // Drive characteristics only. No icon handle, shell retrieval, load,
        // expansion, or validation of the named resource itself.
        if !matches!(unsafe{GetDriveTypeW(drive.as_ptr())},2|3|5|6){return None;}
        Some(ShortcutIconLocation{path:OsString::from_wide(&path),index})
    }
    fn read_dual(data:&[u8],branch:LocalBranch)->Result<ShortcutFields,ShortcutError>{
        let drive=absolute_literal(&branch.target,false).ok_or_else(||denied("dual_local_literal"))?;
        if unsafe{GetDriveTypeW(drive.as_ptr())}!=3{return Err(denied("dual_live_fixed_volume"));}
        let target=OsString::from_wide(&branch.target);
        let (tgt,_guards,_,_)=guarded(Path::new(&target),false).map_err(|_|denied("dual_local_target_unverified"))?;
        if tgt.is_reparse_point{return Err(denied("dual_target_reparse"));}
        if branch.volume_serial==0||tgt.volume_serial!=branch.volume_serial{return Err(denied("dual_volume_identity"));}
        let (work,args)=stored_working_and_args(data,&branch)?;
        let working=OsString::from_wide(&work);
        if !work.is_empty()&&!local_path(&working){return Err(denied("dual_working_directory_not_local"));}
        let icon_location=literal_icon(data);
        Ok(ShortcutFields{target,arguments:OsString::from_wide(&args),
            working_directory:(!working.is_empty()).then_some(working),icon_location})
    }
    pub(super) fn read(path:&Path)->Result<ShortcutFields,ShortcutError>{
        if !path.extension().and_then(|v|v.to_str()).is_some_and(|s|s.eq_ignore_ascii_case("lnk")){
            return Err(ShortcutError::InvalidLocalShortcut);
        }
        // Last access bit 1 secures FILE_READ_DATA on this ordinary file. No second read
        // by path: bridge the already guarded HANDLE to File without taking ownership.
        let (identity,guards,mut full,_)=guarded(path,true).map_err(ShortcutError::Probe)?;
        if identity.is_directory||identity.is_reparse_point{return Err(ShortcutError::InvalidLocalShortcut);}
        let h=guards.last().ok_or(ShortcutError::InvalidLocalShortcut)?.0;
        let file=ManuallyDrop::new(unsafe{File::from_raw_handle(h)});
        let meta=file.metadata().map_err(ShortcutError::Io)?;
        if meta.len()<76||meta.len()>MAX_LINK as u64{return Err(ShortcutError::InvalidLocalShortcut);}
        let mut bytes=Vec::new();
        (&*file).take((MAX_LINK+1) as u64).read_to_end(&mut bytes).map_err(ShortcutError::Io)?;
        if let StaticMode::Dual(branch)=preflight(&bytes)? {
            // An ambiguous shell object must not invoke COM under any fallback.
            return read_dual(&bytes,branch);
        }
        unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED|COINIT_DISABLE_OLE1DDE)}.ok().map_err(|e|mapped("init",e))?;
        let _apartment=Apartment;
        let link:IShellLinkW=unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)}.map_err(|e|mapped("create",e))?;
        let persist=link.cast::<IPersistFile>().map_err(|e|mapped("interface",e))?;
        full.push(0);
        unsafe{persist.Load(PCWSTR(full.as_ptr()),STGM_READ|STGM_SHARE_DENY_WRITE)}.map_err(|e|mapped("load",e))?;
        // RAWPATH and no WIN32_FIND_DATA: no Resolve, PIDL expansion, file stat or use of a target.
        let target=query(|out|unsafe{link.GetPath(out,null_mut(),SLGP_RAWPATH.0 as u32)},"path")?;
        if target.is_empty(){return Err(denied("shell_empty_target"));}
        if !local_path(&target){return Err(denied("shell_target_not_local"));}
        let working=query(|out|unsafe{link.GetWorkingDirectory(out)},"working_directory")?;
        if !working.is_empty()&&!local_path(&working){return Err(denied("shell_working_directory_not_local"));}
        let arguments=query(|out|unsafe{link.GetArguments(out)},"arguments")?;
        let icon_location=literal_icon(&bytes);
        Ok(ShortcutFields{target,arguments,working_directory:(!working.is_empty()).then_some(working),icon_location})
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn header(flags:u32)->Vec<u8>{
        let mut a=vec![0;76];a[..4].copy_from_slice(&76u32.to_le_bytes());
        a[4..20].copy_from_slice(&[1,0x14,2,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46]);
        a[20..24].copy_from_slice(&flags.to_le_bytes());
        a
    }
    #[test]
    fn structural_preflight_fails_closed(){
        assert!(preflight(&header(0)).is_ok());
        let mut too_short=header(1);too_short.extend([200,0]);
        assert!(preflight(&too_short).is_err());
        let mut bad_info=header(2);bad_info.extend(24u32.to_le_bytes());bad_info.resize(100,0);
        assert!(preflight(&bad_info).is_err());
        let mut network=header(2);network.extend_from_slice(&[28,0,0,0,28,0,0,0,2,0,0,0]);network.resize(104,0);
        assert!(matches!(preflight(&network),Err(ShortcutError::UnsafeTarget)));
        let mut huge=header(0);huge.resize(MAX_LINK+1,0);
        assert!(preflight(&huge).is_err());
    }
    #[test]
    fn icon_locator_requires_literal_local_shape_and_explicit_string_data() {
        fn drive(path:&str)->Option<[u16;4]>{icon_drive(&path.encode_utf16().collect::<Vec<_>>())}
        assert_eq!(drive(r"C:\图 标\demo.dll"),Some([67,58,92,0]));
        for bad in ["",r"C:relative.dll",r"C:\",r"C:\one\..\icon.dll",
            r"\\host\share\secret.dll",r"\\?\UNC\host\share\icon.dll",r"\\.\x",r"C:\%NAME%\icon.dll",r"C:\folder\NUL.ico",r"C:\folder\icon.dll:stream"] {
            assert!(drive(bad).is_none());
        }
        fn field(buf:&mut Vec<u8>,value:&str) {
            let chars=value.encode_utf16().collect::<Vec<_>>();
            buf.extend((chars.len() as u16).to_le_bytes());
            buf.extend(chars.into_iter().flat_map(u16::to_le_bytes));
        }
        assert!(stored_icon_location(&header(0)).is_none());
        let mut explicit=header(0x80|0x40|0x4);
        field(&mut explicit,"description");
        field(&mut explicit,r"C:\folder\icon.dll");
        explicit[56..60].copy_from_slice(&(-71i32).to_le_bytes());
        let persisted=r"C:\folder\icon.dll".encode_utf16().collect::<Vec<_>>();
        assert_eq!(stored_icon_location(&explicit),Some((persisted.clone(),-71)));
        assert!(stored_icon_location(&explicit[..explicit.len()-1]).is_none());
        explicit[20..24].copy_from_slice(&(0x80u32|0x40|0x4|0x4000).to_le_bytes());
        explicit.extend(788u32.to_le_bytes());
        explicit.extend(0xa0000007u32.to_le_bytes());
        // Opaque alternate payload; its contents must not replace StringData.
        let alt_start=explicit.len();
        explicit.resize(alt_start+780,0x25);
        explicit.extend([0u8;4]);
        assert_eq!(stored_icon_location(&explicit),Some((persisted,-71)));
        let mut only_dynamic=header(0x80|0x4000);
        only_dynamic.extend_from_slice(&explicit[alt_start-8..]);
        assert!(stored_icon_location(&only_dynamic).is_none());
        let mut env=header(0x80|0x40);
        field(&mut env,r"%NAME%\privileged.dll");
        assert!(stored_icon_location(&env).is_none());
        let mut remote=header(0x80|0x40);
        field(&mut remote,r"\\host\share\icon.dll");
        assert!(stored_icon_location(&remote).is_none());
    }
    #[cfg(not(windows))]
    #[test]
    fn unsupported_and_debug_never_leaks_args(){
        assert!(matches!(read_shortcut(Path::new("/sample.lnk")),Err(ShortcutError::UnsupportedPlatform)));
        let f=ShortcutFields{target:"PRIVATE_PATH".into(),arguments:"SECRET".into(),working_directory:Some("PRIVATE_WD".into()),icon_location:Some(ShortcutIconLocation{path:"PRIVATE_ICON".into(),index:-71})};
        let rendered=format!("{f:?}");
        assert!(!rendered.contains("PRIVATE")&&!rendered.contains("SECRET"));
    }
}

#[cfg(all(test,windows))]
#[test]
fn parse_system_created_local_fixture_without_starting_it() {
    use std::{os::windows::ffi::OsStrExt, time::{SystemTime,UNIX_EPOCH}, fs};
    use windows::core::{PCWSTR,Interface};
    use windows::Win32::System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,IPersistFile,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellLinkW,ShellLink};
    fn wide(path:&Path)->Vec<u16>{path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()}
    let dir=std::env::temp_dir().join(format!("pandian-lnk-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let exe=dir.join("placeholder.exe");let source=dir.join("fixture.lnk");
    fs::write(&exe,b"not an executable: fixture").unwrap();
    let icon=dir.join("does-not-exist.dll");
    struct Apt;
    impl Drop for Apt{fn drop(&mut self){unsafe{CoUninitialize();}}}
    unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)}.ok().unwrap();
    let _apt=Apt;
    {
        let link:IShellLinkW=unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)}.unwrap();
        unsafe{link.SetPath(PCWSTR(wide(&exe).as_ptr()))}.unwrap();
        unsafe{link.SetWorkingDirectory(PCWSTR(wide(&dir).as_ptr()))}.unwrap();
        let args="--fixture".encode_utf16().chain(std::iter::once(0)).collect::<Vec<_>>();
        unsafe{link.SetArguments(PCWSTR(args.as_ptr()))}.unwrap();
        unsafe{link.SetIconLocation(PCWSTR(wide(&icon).as_ptr()),-71)}.unwrap();
        let file=link.cast::<IPersistFile>().unwrap();
        unsafe{file.Save(PCWSTR(wide(&source).as_ptr()),true)}.unwrap();
    }
    let fields=read_shortcut(&source);
    let untouched=fs::read(&exe).unwrap();
    let _=fs::remove_dir_all(&dir);
    let fields=fields.unwrap();
    assert_eq!(fields.target,exe.as_os_str());
    assert_eq!(fields.arguments,"--fixture");
    assert_eq!(fields.working_directory.as_deref(),Some(dir.as_os_str()));
    let location=fields.icon_location.expect("explicit local metadata should be visible even without an icon file");
    assert_eq!(location.path,icon.as_os_str());
    assert_eq!(location.index,-71);
    assert_eq!(untouched,b"not an executable: fixture");
}

#[cfg(test)]
mod dual_tests{
    use super::*;
    // Independently observed Win11 shape: flags 0xbb, LinkInfo header
    // 28, branches 0x3 and offsets 28/47/60/104 with a 12-byte local base.
    fn fixture(base:&str,suffix:&str,working:&str)->Vec<u8>{
        fn put(b:&mut [u8],p:usize,n:u32){b[p..p+4].copy_from_slice(&n.to_le_bytes());}
        fn string(b:&mut Vec<u8>,s:&str){
            let v=s.encode_utf16().collect::<Vec<_>>();
            b.extend((v.len() as u16).to_le_bytes());
            b.extend(v.into_iter().flat_map(u16::to_le_bytes));
        }
        let mut result=vec![0;76];
        put(&mut result,0,76);put(&mut result,20,0xbb);
        result[4..20].copy_from_slice(&[1,0x14,2,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46]);
        result.extend([2,0,0,0]); // bounded ItemIDList slot
        let base=base.as_bytes();let suffix=suffix.as_bytes();
        let net=47+base.len()+1;let suf=net+44;
        let mut link=vec![0;suf+suffix.len()+1];
        let len=link.len();
        for (p,n) in [(0,len as u32),(4,28),(8,3),(12,28),(16,47),(20,net as u32),
                      (24,suf as u32),(28,19),(32,3),(36,0x1234),(40,16),(net,44)] {put(&mut link,p,n);}
        link[47..47+base.len()].copy_from_slice(base);
        link[suf..suf+suffix.len()].copy_from_slice(suffix);
        result.extend(link);
        string(&mut result,r".\relative-metadata-not-used.exe");
        string(&mut result,working);
        string(&mut result,"--test-data");
        result.extend([0u8;4]);
        result
    }
    #[test]
    fn strictly_selects_written_local_branch_in_windows_dual_shape(){
        let buf=fixture(r"C:\InertBase",r"child\chosen.exe",r"C:\InertBase");
        let StaticMode::Dual(loc)=preflight(&buf).unwrap() else{panic!("expected static local branch");};
        assert_eq!(String::from_utf16(&loc.target).unwrap(),r"C:\InertBase\child\chosen.exe");
        assert_eq!(loc.volume_serial,0x1234);
        let (work,args)=stored_working_and_args(&buf,&loc).unwrap();
        assert_eq!(String::from_utf16(&work).unwrap(),r"C:\InertBase");
        assert_eq!(String::from_utf16(&args).unwrap(),"--test-data");
    }
    #[test]
    fn dual_literal_icon_retains_signed_header_and_ignores_alternate_block() {
        let mut buf=fixture(r"C:\InertBase",r"child\chosen.exe",r"C:\InertBase");
        buf[20]|=0x40;
        buf[21]|=0x40; // HasExpIcon exists in addition to HasIconLocation.
        buf[56..60].copy_from_slice(&(-71i32).to_le_bytes());
        buf.truncate(buf.len()-4);
        let stored=r"C:\nonexistent\missing-icon.dll".encode_utf16().collect::<Vec<_>>();
        buf.extend((stored.len() as u16).to_le_bytes());
        buf.extend(stored.iter().flat_map(|x|x.to_le_bytes()));
        buf.extend(788u32.to_le_bytes());
        buf.extend(0xa0000007u32.to_le_bytes());
        let alt_start=buf.len();
        buf.resize(alt_start+780,0x25);
        buf.extend([0;4]);
        let StaticMode::Dual(loc)=preflight(&buf).unwrap() else{panic!("explicit dual fixture");};
        assert!(stored_working_and_args(&buf,&loc).is_ok());
        assert_eq!(stored_icon_location(&buf),Some((stored,-71)));
    }
    #[test]
    fn rejects_network_only_dynamic_unverifiable_and_nonlocal_dual_inputs(){
        for (base,suffix) in [
            (r"\\remote\private",r"test.exe"),
            (r"C:\%LOCALAPPDATA%",r"test.exe"),
            (r"C:\InertBase",r"../alternate.exe"),
            (r"C:\InertBase",r"\..\alternate.exe"),
            (r"C:\InertBase",r"\NUL.exe"),
            (r"C:\InertBase",r"Z:\path.exe"),
        ] {
            let data=fixture(base,suffix,"");
            assert!(matches!(preflight(&data),Err(ShortcutError::Rejected{stage:"dual_local_literal"})));
        }
        let b=fixture(r"C:\InertBase","target.exe","");
        let mut flag=b.clone();flag[21]|=2; // HasExpString
        assert!(matches!(preflight(&flag),Err(ShortcutError::Rejected{stage:"dynamic_target_flags"})));
        let mut net=b.clone();net[88]=2; // LinkInfoFlags network-only
        assert!(matches!(preflight(&net),Err(ShortcutError::UnsafeTarget)));
        let mut mismatch=b.clone();mismatch[112]=4; // stored drive type = remote
        assert!(preflight(&mismatch).is_err());
        let StaticMode::Dual(loc)=preflight(&b).unwrap() else{panic!("expected dual");};
        let mut dyn_data=b[..b.len()-4].to_vec();
        dyn_data.extend(8u32.to_le_bytes());dyn_data.extend(0xa0000001u32.to_le_bytes());
        dyn_data.extend([0;4]);
        assert!(matches!(stored_working_and_args(&dyn_data,&loc),Err(ShortcutError::Rejected{stage:"dual_dynamic_extra_data"})));
    }
}

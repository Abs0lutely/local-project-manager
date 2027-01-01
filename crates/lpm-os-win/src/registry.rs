//! Read-only Uninstall metadata. Registry records are evidence, never launch targets.
//! The same bounded collector is used by the native provider and synthetic tests.
use super::ProbeError;

// Win32 status/type constants are portable so decoder tests need no registry.
#[cfg(any(windows,test))]
const FILE_NOT_FOUND:u32=2;
#[cfg(any(windows,test))]
const PATH_NOT_FOUND:u32=3;
#[cfg(any(windows,test))]
const INVALID_DATA:u32=13;
#[cfg(any(windows,test))]
const MORE_DATA:u32=234;
#[cfg(any(windows,test))]
const REG_SZ_KIND:u32=1;
#[cfg(any(windows,test))]
const REG_EXPAND_SZ_KIND:u32=2;
#[cfg(any(windows,test))]
const REG_DWORD_KIND:u32=4;

#[derive(Clone, Copy,Debug,Eq,PartialEq,Hash)]
pub enum RegistryHive { CurrentUser, LocalMachine }
#[derive(Clone, Copy,Debug,Eq,PartialEq,Hash)]
pub enum RegistryView { Wow32, Wow64 }
#[derive(Debug,Eq,PartialEq)]
pub struct UninstallRecord {
    pub hive:RegistryHive,
    pub view:RegistryView,
    pub display_name:String,
    pub publisher:Option<String>,
    pub display_version:Option<String>,
    pub install_location:Option<String>,
    pub system_component:Option<bool>,
    pub windows_installer:Option<bool>,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct RegistryIssue {
    pub hive:RegistryHive,
    pub view:RegistryView,
    /// Fixed stage, not a key name or registry value. Never contains private text.
    pub phase:&'static str,
    /// Win32 status for provider errors; ERROR_INVALID_DATA for malformed fields.
    pub status:u32,
}
#[derive(Default,Debug,Eq,PartialEq)]
pub struct UninstallInventory {
    pub records:Vec<UninstallRecord>,
    pub issues:Vec<RegistryIssue>,
}
pub fn read_uninstall_registry()->Result<UninstallInventory,ProbeError> {
    #[cfg(windows)] {Ok(collect(&mut native::Native))}
    #[cfg(not(windows))] {Err(ProbeError::UnsupportedPlatform)}
}

/// Typed Uninstall allowlist: no command, icon, or arbitrary value names.
#[cfg(any(windows,test))]
#[derive(Clone,Copy,Debug,Eq,PartialEq,Hash)]
enum Field { DisplayName, Publisher, DisplayVersion, InstallLocation, SystemComponent, WindowsInstaller, ParentKeyName, ReleaseType }
#[cfg(any(windows,test))]
impl Field {
    fn max_bytes(self)->usize {match self {Self::SystemComponent|Self::WindowsInstaller=>4,_=>16_384}}
    #[cfg(windows)]
    fn name(self)->&'static str {match self {
        Self::DisplayName=>"DisplayName",Self::Publisher=>"Publisher",Self::DisplayVersion=>"DisplayVersion",
        Self::InstallLocation=>"InstallLocation",Self::SystemComponent=>"SystemComponent",Self::WindowsInstaller=>"WindowsInstaller",
        Self::ParentKeyName=>"ParentKeyName",Self::ReleaseType=>"ReleaseType",
    }}
}
#[cfg(any(windows,test))]
#[derive(Clone,Debug,Eq,PartialEq)]
struct RawValue { kind:u32, bytes:Vec<u8> }

/// Internal injectable seam. Every key is an opaque handle issued by this
/// provider; Uninstall reads stay in four views. The separate optional MSI
/// product-position probe below reads only literal Path and Version.
#[cfg(any(windows,test))]
trait RegistryProvider {
    type View;
    type Key;
    fn open_view(&mut self,hive:RegistryHive,view:RegistryView)->Result<Self::View,u32>;
    fn next_key(&mut self,view:&Self::View,index:u32)->Result<Option<Vec<u16>>,u32>;
    fn open_key(&mut self,view:&Self::View,name:&[u16])->Result<Self::Key,u32>;
    fn value(&mut self,key:&Self::Key,field:Field)->Result<Option<RawValue>,u32>;
    // Optional literal product-key evidence; the collector decides when this
    // bounded, read-only MSI corroboration is applicable.
    fn named_msi_location(&mut self,_product:&str,_view:RegistryView)->Result<Option<(String,String)>,u32>{Ok(None)}
}
#[cfg(any(windows,test))]
fn text(raw:RawValue)->Result<Option<String>,u32> {
    if raw.bytes.len()>16_384{return Err(MORE_DATA);}
    if !matches!(raw.kind,REG_SZ_KIND|REG_EXPAND_SZ_KIND)||raw.bytes.is_empty()||raw.bytes.len()%2!=0 {
        return Err(INVALID_DATA);
    }
    let words:Vec<u16>=raw.bytes.chunks_exact(2).map(|v|u16::from_le_bytes([v[0],v[1]])).collect();
    // RegQueryValueExW can return data not terminated by NUL. Decode exactly
    // the recorded byte count, never read beyond it, and reject hidden suffixes.
    let end=words.iter().position(|w|*w==0).unwrap_or(words.len());
    if words[end..].iter().any(|w|*w!=0){return Err(INVALID_DATA);}
    let s=String::from_utf16(&words[..end]).map_err(|_|INVALID_DATA)?;
    if s.chars().any(char::is_control){return Err(INVALID_DATA);}
    Ok(if s.trim().is_empty(){None}else{Some(s)})
}
#[cfg(any(windows,test))]
fn boolean(raw:RawValue)->Result<Option<bool>,u32> {
    if raw.bytes.len()>4{return Err(MORE_DATA);}
    match (raw.kind,raw.bytes.as_slice()) {
        (REG_DWORD_KIND,[0,0,0,0])=>Ok(Some(false)),(REG_DWORD_KIND,[1,0,0,0])=>Ok(Some(true)),
        _=>Err(INVALID_DATA),
    }
}
#[cfg(any(windows,test))]
fn field<P:RegistryProvider,T>(
    provider:&mut P,key:&P::Key,name:Field,
    decode:impl FnOnce(RawValue)->Result<Option<T>,u32>,
    issue:&mut (impl FnMut(&'static str,u32) + ?Sized),
)->Option<T>{
    match provider.value(key,name){
        Ok(None)=>None, // A value is optional unless DisplayName is required for a record.
        Ok(Some(raw)) => {
            if raw.bytes.len()>name.max_bytes(){issue("value_invalid",MORE_DATA);return None;}
            match decode(raw){Ok(v)=>v,Err(e)=>{issue("value_invalid",e);None}}
        }
        Err(e)=>{issue("value_read",e);None}
    }
}
#[cfg(any(windows,test))]
fn visit<P: RegistryProvider>(
    provider: &mut P, limit: u32, mut issue: impl FnMut(RegistryIssue),
    mut read: impl FnMut(&mut P, &P::Key, (RegistryHive, RegistryView), &[u16], &mut dyn FnMut(&'static str, u32)),
) {
    for hive in [RegistryHive::CurrentUser, RegistryHive::LocalMachine] {
        for view in [RegistryView::Wow32, RegistryView::Wow64] {
            let mut issue = |phase, status| issue(RegistryIssue { hive, view, phase, status });
            let main = match provider.open_view(hive, view) {
                Ok(key) => key,
                Err(e) => {
                    issue(if matches!(e, FILE_NOT_FOUND | PATH_NOT_FOUND) { "view_missing" } else { "view_unavailable" }, e);
                    continue;
                }
            };
            for index in 0..=limit {
                let name = match provider.next_key(&main, index) {
                    Ok(Some(_)) if index == limit => {
                        issue(if limit == u32::MAX { "enumerate" } else { "enumerate_budget" }, MORE_DATA);
                        break;
                    }
                    Ok(Some(name)) => name,
                    Ok(None) => break,
                    Err(e) => { issue("enumerate", e); break; }
                };
                if name.is_empty() || name.len() > 255 || name.iter().any(|w| *w == 0 || *w == u16::from(b'\\')) {
                    issue("key_name_invalid", INVALID_DATA);
                    continue;
                }
                let child = match provider.open_key(&main, &name) {
                    Ok(key) => key,
                    Err(e) => { issue("key_open", e); continue; }
                };
                read(provider, &child, (hive, view), &name, &mut issue);
            }
        }
    }
}
#[cfg(any(windows,test))]
fn collect<P:RegistryProvider>(provider:&mut P)->UninstallInventory {
    let mut out=UninstallInventory::default();
    visit(provider, u32::MAX, |issue| out.issues.push(issue), |provider, child, (hive, view), _, issue| {
        let Some(display_name)=field(provider,child,Field::DisplayName,text,issue) else {return};
        let publisher=field(provider,child,Field::Publisher,text,issue);
        let display_version=field(provider,child,Field::DisplayVersion,text,issue);
        let install_location=field(provider,child,Field::InstallLocation,text,issue);
        let system_component=field(provider,child,Field::SystemComponent,boolean,issue);
        let windows_installer=field(provider,child,Field::WindowsInstaller,boolean,issue);
        out.records.push(UninstallRecord{hive,view,display_name,publisher,display_version,
            install_location,system_component,windows_installer});
    });
    out
}

#[path = "registry_installation.rs"]
mod installation;
pub use installation::{read_installation_registry, InstallationSnapshot, InstallationObservation, ProductRegistration};

#[cfg(windows)]
mod native {
    use super::*;
    use std::ptr::{null,null_mut};
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS,ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegOpenKeyExW,RegCloseKey,RegEnumKeyExW,RegQueryValueExW,HKEY,HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE,
        KEY_ENUMERATE_SUB_KEYS,KEY_QUERY_VALUE,KEY_WOW64_32KEY,KEY_WOW64_64KEY,
    };

    pub(super) struct Key(HKEY);
    impl Drop for Key {fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
    pub(super) struct View { key:Key, access:u32 }
    pub(super) struct Native;
    fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
    fn open(parent:HKEY,name:&[u16],access:u32)->Result<Key,u32>{
        let mut h=null_mut();
        let r=unsafe{RegOpenKeyExW(parent,name.as_ptr(),0,access,&mut h)};
        if r!=ERROR_SUCCESS{Err(r)}else{Ok(Key(h))}
    }
    impl RegistryProvider for Native {
        type View=View;
        type Key=Key;
        fn open_view(&mut self,hive:RegistryHive,view:RegistryView)->Result<View,u32>{
            let root=wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
            let anchor=match hive{RegistryHive::CurrentUser=>HKEY_CURRENT_USER,RegistryHive::LocalMachine=>HKEY_LOCAL_MACHINE};
            let access=match view{RegistryView::Wow32=>KEY_WOW64_32KEY,RegistryView::Wow64=>KEY_WOW64_64KEY};
            Ok(View{key:open(anchor,&root,KEY_ENUMERATE_SUB_KEYS|access)?,access})
        }
        fn next_key(&mut self,view:&View,index:u32)->Result<Option<Vec<u16>>,u32>{
            let mut name=[0u16;256];let mut size=256;
            let r=unsafe{RegEnumKeyExW(view.key.0,index,name.as_mut_ptr(),&mut size,null(),null_mut(),null_mut(),null_mut())};
            if r==ERROR_NO_MORE_ITEMS{return Ok(None);}
            if r!=ERROR_SUCCESS{return Err(r);}
            if size as usize>=name.len(){return Err(INVALID_DATA);}
            Ok(Some(name[..size as usize].to_vec()))
        }
        fn open_key(&mut self,view:&View,name:&[u16])->Result<Key,u32>{
            let terminated:Vec<u16>=name.iter().copied().chain(std::iter::once(0)).collect();
            open(view.key.0,&terminated,KEY_QUERY_VALUE|view.access)
        }
        fn value(&mut self,key:&Key,field:Field)->Result<Option<RawValue>,u32>{
            read_raw(key,field.name(),field.max_bytes())
        }
        fn named_msi_location(&mut self,product:&str,view:RegistryView)->Result<Option<(String,String)>,u32>{
            let access=match view{RegistryView::Wow32=>KEY_WOW64_32KEY,RegistryView::Wow64=>KEY_WOW64_64KEY};
            let path=wide(&format!(r"SOFTWARE\{product}"));
            let key=match open(HKEY_LOCAL_MACHINE,&path,KEY_QUERY_VALUE|access){
                Ok(k)=>k,Err(e) if matches!(e,FILE_NOT_FOUND|PATH_NOT_FOUND)=>return Ok(None),Err(e)=>return Err(e)
            };
            fn literal(key:&Key,name:&str)->Result<Option<String>,u32>{
                let Some(raw)=read_raw(key,name,16_384)? else{return Ok(None)};
                if raw.kind!=REG_SZ_KIND{return Err(INVALID_DATA)}
                text(raw)
            }
            let path=literal(&key,"Path")?;let version=literal(&key,"Version")?;
            match (path,version){
                (Some(path),Some(version))=>Ok(Some((path,version))),
                // Existing but incomplete/conflicting product keys cannot be
                // silently ignored when another registry view reports a path.
                _=>Err(INVALID_DATA)
            }
        }
    }
    fn read_raw(key:&Key,field:&str,limit:usize)->Result<Option<RawValue>,u32>{
            let name=wide(field);
            let mut kind=0;let mut length=0;
            let r=unsafe{RegQueryValueExW(key.0,name.as_ptr(),null(),&mut kind,null_mut(),&mut length)};
            if r==FILE_NOT_FOUND{return Ok(None);}
            if r!=ERROR_SUCCESS{return Err(r);}
            if length as usize>limit{return Err(MORE_DATA);}
            if length==0{return Ok(Some(RawValue{kind,bytes:Vec::new()}));}
            let mut buf=vec![0;length as usize];
            let r=unsafe{RegQueryValueExW(key.0,name.as_ptr(),null(),&mut kind,buf.as_mut_ptr(),&mut length)};
            // A disappearing field, changed size, or permissions error after
            // a successful first query must not be treated as clean absence.
            if r!=ERROR_SUCCESS{return Err(r);}
            if length as usize>buf.len(){return Err(MORE_DATA);}
            buf.truncate(length as usize);
            Ok(Some(RawValue{kind,bytes:buf}))
    }
}
#[cfg(test)]
#[path="registry_tests.rs"]
mod tests;

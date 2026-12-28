use crate::{key,allowed_view,component,within};
use std::{collections::{BTreeMap,BTreeSet},path::{Path,PathBuf}};

#[derive(Clone,Default)]
pub struct Evidence {pub user_sources:usize,pub machine_sources:usize,pub exact_target:bool,pub physical_match:bool,pub scope_conflict:bool}
#[derive(Clone)]
pub struct Fact {pub basename:String,pub target:PathBuf,pub view:&'static str,pub verified:Option<(String,String)>}
pub(crate) fn basename(path:&Path)->Option<String>{
    let raw=path.as_os_str().to_str()?;let n=raw.rsplit(['\\','/']).next()?;
    let key=n.to_ascii_lowercase();
    if !component(n)||!key.ends_with(".exe"){return None}
    let stem=key.trim_end_matches(".exe");
    if stem.is_empty(){return None}
    if ["unins","uninstall","updat","repair","crash","setup","installer","maintenance"].iter().any(|s|stem.starts_with(s))
        ||stem.split(|c:char|!c.is_alphanumeric()).any(|p|matches!(p,"setup"|"uninstall"|"update"|"updater"|"repair"|"helper"|"watchdog"|"broker"|"daemon"))
        ||["卸载","更新","安装","维护","修复","崩溃","辅助"].iter().any(|c|stem.contains(c)){
        return None
    }
    Some(key)
}
fn valid_target(p:&Path)->Option<String>{
    let raw=p.as_os_str().to_str()?;
    // A direct REG_SZ absolute path, not a command, a device, a UNC,
    // a %-expanded value, a short option or a string with quoting/arguments.
    if raw.starts_with(['\\','/'])||raw.ends_with(['\\','/'])||raw.contains(['"','%','\r','\n','\0']){return None}
    key(p).filter(|s|s.ends_with(".exe"))
}
pub(crate) type RegistryClaims=BTreeMap<String,Vec<Fact>>;
pub(crate) fn claims(rows:Vec<Fact>)->RegistryClaims{
    let mut map=RegistryClaims::new();
    for row in rows {if allowed_view(row.view)&&(row.target.as_os_str().is_empty()||valid_target(&row.target).is_some()){
        map.entry(row.basename.clone()).or_default().push(row);
    }}
    map
}
pub(crate) fn evidence(path:&Path,root:&str,vid:&str,fid:&str,all:&RegistryClaims)->Evidence{
    let mut out=Evidence::default();
    let Some(observed)=key(path).filter(|p|within(p,root))else{return out};
    let Some(name)=basename(path)else{return out};
    let Some(group)=all.get(&name)else{return out};
    let mut targets=BTreeSet::new();
    let mut user=BTreeSet::new();
    let mut machine=BTreeSet::new();
    for entry in group{
        let Some(target)=valid_target(&entry.target)else{continue};
        targets.insert(target.clone());
        if target!=observed{continue}
        out.exact_target=true;
        if !entry.verified.as_ref().is_some_and(|(v,i)|v==vid&&i==fid){continue}
        out.physical_match=true;
        if entry.view.starts_with("hkcu"){user.insert(entry.view);}else{machine.insert(entry.view);}
    }
    out.user_sources=user.len();out.machine_sources=machine.len();
    // User and machine entries are separate authorities. Different targets
    // across either hive or view are not merged or guessed to be aliases.
    out.scope_conflict=targets.len()>1||group.iter().any(|f|f.target.as_os_str().is_empty());
    out
}
#[cfg(windows)]
pub(crate) fn read(
    observed:&BTreeMap<String,(String,String)>,selected:&[crate::ObservedFile],root:&str,
    issue:&mut dyn FnMut(&'static str)
)->Vec<Fact>{
    use lpm_os_win::probe_file_identity;
    use windows_sys::Win32::{Foundation::{ERROR_FILE_NOT_FOUND,ERROR_PATH_NOT_FOUND,ERROR_ACCESS_DENIED},System::Registry::{
        RegCloseKey,RegOpenKeyExW,RegQueryValueExW,HKEY,HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE,KEY_QUERY_VALUE,
        KEY_WOW64_32KEY,KEY_WOW64_64KEY,REG_SZ}};
    const CAP:u32=16_384;
    struct Handle(HKEY);
    impl Drop for Handle{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
    let mut seen=BTreeSet::new();
    let mut out=Vec::new();
    for sel in selected{
        if crate::key(&sel.path).is_none_or(|p|!observed.contains_key(&p)){continue}
        let Some(base)=basename(&sel.path)else{continue};
        if !seen.insert(base.clone()){continue}
        let sub=format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{base}").encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        for (h,v,view) in [
            (HKEY_CURRENT_USER,KEY_WOW64_32KEY,"hkcu32"),
            (HKEY_CURRENT_USER,KEY_WOW64_64KEY,"hkcu64"),
            (HKEY_LOCAL_MACHINE,KEY_WOW64_32KEY,"hklm32"),
            (HKEY_LOCAL_MACHINE,KEY_WOW64_64KEY,"hklm64"),
        ]{
            let withheld=||Fact{basename:base.clone(),target:PathBuf::new(),view,verified:None};
            let mut raw=std::ptr::null_mut();
            let rc=unsafe{RegOpenKeyExW(h,sub.as_ptr(),0,KEY_QUERY_VALUE|v,&mut raw)};
            if rc==ERROR_FILE_NOT_FOUND||rc==ERROR_PATH_NOT_FOUND{continue}
            if rc!=0||raw.is_null(){issue(if rc==ERROR_ACCESS_DENIED{"app_paths_access_denied"}else{"app_paths_view_unavailable"});out.push(withheld());continue}
            let key_handle=Handle(raw);
            let(mut kind,mut len)=(0,0);
            let rc=unsafe{RegQueryValueExW(key_handle.0,std::ptr::null(),std::ptr::null(),&mut kind,std::ptr::null_mut(),&mut len)};
            if rc==ERROR_FILE_NOT_FOUND{issue("app_paths_default_missing");out.push(withheld());continue}
            if rc!=0||kind!=REG_SZ||len==0||len>CAP||len%2!=0{issue("app_paths_default_not_literal_reg_sz");out.push(withheld());continue}
            let cap=len;
            let mut bytes=vec![0u8;cap as usize];
            let rc=unsafe{RegQueryValueExW(key_handle.0,std::ptr::null(),std::ptr::null(),&mut kind,bytes.as_mut_ptr(),&mut len)};
            if rc!=0||kind!=REG_SZ||len==0||len>cap||len%2!=0{issue("app_paths_default_unstable");out.push(withheld());continue}
            let units:Vec<_>=bytes[..len as usize].chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
            let prefix=units.iter().position(|x|*x==0).unwrap_or(units.len());
            if units[prefix..].iter().any(|x|*x!=0){issue("app_paths_default_hidden_suffix");out.push(withheld());continue}
            let Ok(raw)=String::from_utf16(&units[..prefix])else{issue("app_paths_default_not_literal_reg_sz");out.push(withheld());continue;};
            let target=PathBuf::from(raw);
            let Some(norm)=valid_target(&target)else{issue("app_paths_default_not_local_path");out.push(withheld());continue};
            // An out-of-scope pointer is recorded only as an unresolved
            // registration disagreement; no out-of-scope disk probe is issued.
            let verified=observed.get(&norm).filter(|_|within(&norm,root)).and_then(|want|{
                let actual=probe_file_identity(&target).ok()?;
                if actual.is_directory||actual.is_reparse_point||actual.file_index==0{return None}
                let identity=(format!("win-{:08x}",actual.volume_serial),format!("{:016x}",actual.file_index));
                (&identity==want).then_some(identity)
            });
            if within(&norm,root)&&observed.contains_key(&norm)&&verified.is_none(){issue("app_paths_observed_identity_mismatch");}
            out.push(Fact{basename:base.clone(),target,view,verified});
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fact(path:&str,view:&'static str,physical:Option<(&str,&str)>)->Fact{
        Fact{basename:"sample.exe".into(),target:path.into(),view,
            verified:physical.map(|(v,i)|(v.to_owned(),i.to_owned()))}
    }
    #[test]
    fn literal_only_and_auxiliary_rejected(){
        let good=Path::new(r"D:\Synthetic Apps\sample.exe");
        assert!(valid_target(good).is_some());
        for bad in [r"D:relative.exe",r"\\host\share\sample.exe",r"\\?\D:\x\sample.exe",r"D:\%TEMP%\sample.exe",
            r"D:\Apps\sample.exe --arg",r#""D:\Apps\sample.exe""#,r"D:\..\sample.exe",r"D:\Apps\sample.exe:stream"]{
            assert!(valid_target(Path::new(bad)).is_none(),"{bad}");
        }
        for bad in ["setup.exe","updater.exe","app-helper.exe","Uninstall.exe","app-daemon.exe"] {
            assert!(basename(Path::new(bad)).is_none(),"{bad}");
        }
    }
    #[test]
    fn exact_same_name_isnt_same_physical_and_views_remain_separate(){
        let p=Path::new(r"D:\Apps\sample.exe");
        let root=key(Path::new(r"D:\Apps")).unwrap();
        let a=claims(vec![fact(r"D:\Apps\sample.exe","hkcu32",Some(("v","replacement")))]);
        let q=evidence(p,&root,"v","original",&a);
        assert!(q.exact_target&&!q.physical_match);
        let same=claims(vec![fact(r"D:\Apps\sample.exe","hkcu32",Some(("v","original"))),
            fact(r"D:\Apps\sample.exe","hkcu32",Some(("v","original"))),fact(r"D:\Apps\sample.exe","hklm64",Some(("v","original")))]);
        let q=evidence(p,&root,"v","original",&same);
        assert_eq!((q.user_sources,q.machine_sources),(1,1));
        assert!(q.physical_match&&!q.scope_conflict);
        let clash=claims(vec![fact(r"D:\Apps\sample.exe","hkcu64",Some(("v","original"))),
            fact(r"D:\OtherBrand\sample.exe","hklm64",None)]);
        let q=evidence(p,&root,"v","original",&clash);
        assert!(q.physical_match&&q.scope_conflict);
        assert!(!evidence(p,&root,"other-volume","original",&clash).physical_match);
        let unknown=claims(vec![fact(r"D:\Apps\sample.exe","hkcu64",Some(("v","original"))),
            fact("","hklm64",None)]);
        assert!(evidence(p,&root,"v","original",&unknown).scope_conflict);

    }
}

/// Narrow production entry for a single already-observed ordinary executable.
/// The four literal registry views are checked by the established adapter;
/// no enumeration, environment expansion, PATH search, or shortcut execution.
pub fn exact_observed(file:&crate::ObservedFile,root:&Path)->Evidence{
    #[cfg(windows)] {
        let Some(root)=key(root)else{return Evidence::default()};
        let Some(path)=key(&file.path).filter(|p|within(p,&root))else{return Evidence::default()};
        let observed=BTreeMap::from([(path,(file.volume_id.clone(),file.file_id.clone()))]);
        let rows=read(&observed,std::slice::from_ref(file),&root,&mut |_|{});
        evidence(&file.path,&root,&file.volume_id,&file.file_id,&claims(rows))
    }
    #[cfg(not(windows))] {let _=(file,root);Evidence::default()}
}

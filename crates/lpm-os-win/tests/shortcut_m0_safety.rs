#![cfg(windows)]
use lpm_os_win::{read_shortcut, ShortcutError};
use std::{fs, os::windows::ffi::OsStrExt, path::{Path,PathBuf}, time::{SystemTime,UNIX_EPOCH}};
use windows::core::{Interface,PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,IPersistFile,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{IShellLinkW,ShellLink};

struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let name=format!("pandian-test-lnk-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
        let path=std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
struct Apartment;
impl Drop for Apartment{fn drop(&mut self){unsafe{CoUninitialize();}}}
fn wide(x:&Path)->Vec<u16>{x.as_os_str().encode_wide().chain(Some(0)).collect()}

#[test]
fn windows_generated_local_static_metadata_does_not_accept_dynamic_target_flag(){
    let fixture=Fixture::new();
    let exe=fixture.0.join("inert.exe");
    let lnk=fixture.0.join("normal.lnk");
    let icon=fixture.0.join("absent-icon.dll");
    fs::write(&exe,b"inert fixture no executable format").unwrap();
    unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)}.ok().unwrap();
    let _apt=Apartment;
    {
        let shell:IShellLinkW=unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)}.unwrap();
        unsafe{
            shell.SetPath(PCWSTR(wide(&exe).as_ptr())).unwrap();
            shell.SetWorkingDirectory(PCWSTR(wide(&fixture.0).as_ptr())).unwrap();
            shell.SetIconLocation(PCWSTR(wide(&icon).as_ptr()),17).unwrap();
            shell.cast::<IPersistFile>().unwrap().Save(PCWSTR(wide(&lnk).as_ptr()),true).unwrap();
        }
    }
    let found=read_shortcut(&lnk).unwrap();
    assert_eq!(Path::new(&found.target),exe);
    assert_eq!(found.working_directory.as_deref().map(Path::new),Some(fixture.0.as_path()));
    if let Some(value)=found.icon_location {
        assert_eq!(Path::new(&value.path),icon);
        assert_eq!(value.index,17);
    }
    let mut bytes=fs::read(&lnk).unwrap();
    bytes[21]|=2; // Mark environment-dependent; no expansion ever attempted.
    let dynamic=fixture.0.join("dynamic.lnk");
    fs::write(&dynamic,bytes).unwrap();
    assert!(matches!(read_shortcut(&dynamic),Err(ShortcutError::Rejected{stage:"dynamic_target_flags"})));
    assert_eq!(fs::read(&exe).unwrap(),b"inert fixture no executable format");
}

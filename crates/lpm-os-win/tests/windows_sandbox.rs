//! Native adapter smoke. No existing file is probed; every object belongs to this run.
#![cfg(windows)]
use lpm_os_win::{probe_file_identity,read_shortcut};
use std::{collections::hash_map::RandomState,fs,hash::{BuildHasher,Hasher},os::windows::ffi::OsStrExt,path::{Path,PathBuf}};
use windows::{core::{Interface,PCWSTR},Win32::{System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,IPersistFile,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED},UI::Shell::{IShellLinkW,ShellLink}}};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

fn wide(p:&Path)->Vec<u16>{p.as_os_str().encode_wide().chain(Some(0)).collect()}
fn isolated()->PathBuf {
    let temp=std::env::temp_dir();
    let mut ancestors=temp.ancestors();
    assert!(temp.is_absolute()&&!temp.as_os_str().to_string_lossy().starts_with(r"\"));
    for p in ancestors.by_ref() {
        use std::os::windows::fs::MetadataExt;
        assert!(fs::symlink_metadata(p).unwrap().file_attributes()&0x400==0,
            "TEMP and parents must not be Windows reparse points");
    }
    let drive=temp.ancestors().last().unwrap();
    assert_eq!(unsafe{GetDriveTypeW(wide(drive).as_ptr())},3,"expected local fixed drive");
    let state=RandomState::new();
    let mut h=state.build_hasher();
    h.write_u32(std::process::id());
    let root=temp.join(format!("pandian-rust-sandbox-{:016x}",h.finish()));
    fs::create_dir(&root).unwrap(); // never reuses an existing directory
    fs::write(root.join("owner.txt"),b"synthetic m03 validation").unwrap();
    root
}
#[test]
fn actual_win32_identity_long_path_and_hard_link() {
    let root=isolated();
    let mut dir=root.clone();
    for i in 0..12 {dir.push(format!("segment-long-enough-for-fixture-{i:02}"));}
    let file=dir.join("target.bin");
    assert!(file.as_os_str().encode_wide().count()>260);
    let ext=PathBuf::from(format!(r"\\?\{}",dir.display()));
    fs::create_dir_all(&ext).unwrap();
    let orig=ext.join("target.bin");
    let alias=ext.join("alias.bin");
    fs::write(&orig,b"never executed").unwrap();
    fs::hard_link(&orig,&alias).unwrap();
    let a=probe_file_identity(&orig).unwrap();
    let b=probe_file_identity(&alias).unwrap();
    assert_eq!((a.volume_serial,a.file_index),(b.volume_serial,b.file_index));
    assert!(a.hard_link_count>=2 && b.hard_link_count>=2);
    assert!(!a.is_directory&&!a.is_reparse_point);
}

struct Apartment;
impl Drop for Apartment {fn drop(&mut self){unsafe{CoUninitialize();}}}
#[test]
fn actual_win32_reads_only_own_inert_shell_link() {
    let root=isolated();
    let exe=root.join("synthetic.exe");
    fs::write(&exe,b"test-only inert bytes").unwrap();
    let lnk=root.join("synthetic.lnk");
    let path=wide(&exe);let pwd=wide(&root);let dest=wide(&lnk);
    let args:Vec<_>="--inert-test".encode_utf16().chain(Some(0)).collect();
    {
        unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap();}
        let _apartment=Apartment;
        let link:IShellLinkW=unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)}.unwrap();
        unsafe{
            link.SetPath(PCWSTR(path.as_ptr())).unwrap();
            link.SetWorkingDirectory(PCWSTR(pwd.as_ptr())).unwrap();
            link.SetArguments(PCWSTR(args.as_ptr())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(PCWSTR(dest.as_ptr()),true).unwrap();
        }
    }
    let found=read_shortcut(&lnk).unwrap();
    assert!(Path::new(&found.target).eq(&exe));
    assert_eq!(found.arguments,"--inert-test");
    assert_eq!(found.working_directory.as_ref().map(Path::new),Some(root.as_path()));
}

const OWN_CHILD:&str="PANDIAN_M03_SYNTHETIC_CHILD";
#[test]
fn inert_child_fixture(){
    if std::env::var_os(OWN_CHILD).as_deref()==Some(std::ffi::OsStr::new("bounded-sleep-only")) {
        std::thread::sleep(std::time::Duration::from_secs(9));
    }
}
#[test]
fn actual_win32_owns_job_child_only(){
    use lpm_os_win::{ChildJob,JobPolicy};
    use std::{process::{Command,Stdio},thread,time::{Duration,Instant}};
    let root=isolated();
    for (policy,should_exit) in [(JobPolicy::ManagedKillOnClose,true),(JobPolicy::Detached,false)] {
        let job=ChildJob::new(policy).unwrap();
        let mut child=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","inert_child_fixture"]).env(OWN_CHILD,"bounded-sleep-only")
            .current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let birth=lpm_os_win::process_creation_ticks(child.id());
        let again=lpm_os_win::process_creation_ticks(child.id());
        let assigned=job.assign_child(&child);
        drop(job);
        let deadline=Instant::now()+if should_exit{Duration::from_secs(3)}else{Duration::from_millis(350)};
        let mut exited=false;
        while Instant::now()<deadline {
            match child.try_wait(){
                Ok(Some(_))=>{exited=true;break},
                Ok(None)=>thread::sleep(Duration::from_millis(15)),
                Err(_)=>break
            }
        }
        // Own Child only. No PIDs read, supplied, re-opened or discovered.
        if !exited {let _=child.kill();let _=child.wait();}
        let birth=birth.expect("owned child must expose a creation fingerprint");
        assert!(birth>0);
        assert_eq!(again.expect("same owned child must expose its fingerprint"),birth);
        assigned.expect("fixture platform may refuse nested Job Object assignment; not a pass");
        assert_eq!(exited,should_exit);
    }
}

#[test]
fn actual_win32_junction_leaf_and_ancestor_contract() {
    use std::{io,os::windows::io::FromRawHandle,ptr::{null,null_mut}};
    use windows_sys::Win32::{
        Foundation::{GENERIC_WRITE,INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW,OPEN_EXISTING,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT},
        System::IO::DeviceIoControl,
    };
    let root=isolated();
    let target=root.join("real-target");
    let leaf=root.join("own-junction");
    fs::create_dir(&target).unwrap();
    fs::create_dir(&leaf).unwrap();
    fs::write(target.join("marker.bin"),b"only an inert fixture").unwrap();
    struct Unlink(PathBuf);
    impl Drop for Unlink {
        fn drop(&mut self) { let _=fs::remove_dir(&self.0); }
    }
    let _unlink=Unlink(leaf.clone());

    // Build documented mount-point REPARSE_DATA_BUFFER for our own new empty directory.
    const IO_REPARSE_TAG_MOUNT_POINT:u32=0xA0000003;
    const FSCTL_SET_REPARSE_POINT:u32=0x000900A4;
    let display:Vec<u16>=target.as_os_str().encode_wide().collect();
    let substitute:Vec<u16>=r"\??\".encode_utf16().chain(display.iter().copied()).collect();
    let substitute_bytes=u16::try_from(substitute.len()*2).unwrap();
    let display_bytes=u16::try_from(display.len()*2).unwrap();
    let reparse_bytes=8u16.checked_add(substitute_bytes).unwrap().checked_add(display_bytes).unwrap()+4;
    let mut data=IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    for n in [reparse_bytes,0,0,substitute_bytes,substitute_bytes+2,display_bytes] {data.extend(n.to_le_bytes());}
    for ch in substitute.into_iter().chain(Some(0)).chain(display).chain(Some(0)) {data.extend(ch.to_le_bytes());}
    let path=wide(&leaf);
    let h=unsafe{CreateFileW(path.as_ptr(),GENERIC_WRITE,0,null(),OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT,null_mut())};
    assert_ne!(h,INVALID_HANDLE_VALUE,"creating the private fixture directory handle: {}",io::Error::last_os_error());
    let guard=unsafe{std::fs::File::from_raw_handle(h.cast())};
    let mut written=0;
    let ok=unsafe{DeviceIoControl(h,FSCTL_SET_REPARSE_POINT,data.as_ptr().cast(),data.len() as u32,
        null_mut(),0,&mut written,null_mut())};
    assert_ne!(ok,0,"setting own test directory mount point: {}",io::Error::last_os_error());
    drop(guard);
    let real_file=probe_file_identity(&target.join("marker.bin")).unwrap();
    use lpm_os_win::{probe_reparse_leaf,ReparseLeaf};
    assert_eq!(probe_reparse_leaf(&target.join("marker.bin")).unwrap(),None);
    assert_eq!(probe_reparse_leaf(&target).unwrap(),None);
    assert_eq!(probe_reparse_leaf(&leaf).unwrap(),Some(ReparseLeaf::JunctionOrMountPoint));
    assert!(matches!(probe_reparse_leaf(&leaf.join("marker.bin")),Err(lpm_os_win::ProbeError::AncestorReparsePoint)));
    assert!(!real_file.is_directory&&!real_file.is_reparse_point);
    let link_file=probe_file_identity(&leaf).unwrap();
    let real_dir=probe_file_identity(&target).unwrap();
    assert!(link_file.is_directory&&link_file.is_reparse_point);
    assert!(real_dir.is_directory&&!real_dir.is_reparse_point);
    assert_ne!(link_file.file_index,real_dir.file_index);
    assert!(matches!(probe_file_identity(&leaf.join("marker.bin")),Err(lpm_os_win::ProbeError::AncestorReparsePoint)));
}

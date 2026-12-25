//! Explicit local-snapshot consumer of the same library contract used by a GUI.
use pandian_discovery_panel_read::query;
use rusqlite::{Connection,OpenFlags};
use serde_json::{json,Value};
use std::{fs,io::{self,Read,Write},path::{Component,Path,PathBuf}};
fn ordinary(path:&Path)->bool {
    if !path.is_absolute()||path.components().any(|p|matches!(p,Component::ParentDir|Component::CurDir)){return false}
    #[cfg(windows)]{
        use std::path::Prefix;
        let Some(Component::Prefix(prefix))=path.components().next()else{return false};
        let Prefix::Disk(d)=prefix.kind()else{return false};
        if !matches!(unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW([u16::from(d),58,92,0].as_ptr())},2|3|6){return false}
    }
    for p in path.ancestors(){
        let Ok(m)=fs::symlink_metadata(p)else{return false};
        if m.is_symlink()||if p==path{!m.is_file()}else{!m.is_dir()}{return false}
        #[cfg(windows)] {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes()&0x400!=0{return false}
        }
    }
    true
}
fn closed(path:&Path)->bool{
    let Some(name)=path.file_name()else{return false};
    ["-wal","-shm","-journal"].into_iter().all(|suffix|{
        let mut filename=name.to_os_string();filename.push(suffix);
        matches!(fs::symlink_metadata(path.with_file_name(filename)),Err(e) if e.kind()==io::ErrorKind::NotFound)
    })
}
fn immutable_uri(path:&Path)->Result<String,&'static str>{
    let raw=path.to_str().ok_or("ERR_INVALID_SNAPSHOT_LOCATION")?;
    #[cfg(windows)]
    let raw=raw.replace('\\',"/");
    let mut encoded=if cfg!(windows){"file:///".to_owned()}else{"file:".to_owned()};
    for (i,b) in raw.bytes().enumerate(){
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) || cfg!(windows)&&i==1&&b==b':' {
            encoded.push(b as char);
        }else{encoded.push_str(&format!("%{b:02X}"));}
    }
    encoded.push_str("?mode=ro&immutable=1");
    Ok(encoded)
}
fn run()->Result<Value,&'static str>{
    let mut a=std::env::args_os().skip(1);
    if a.next().as_deref()!=Some(std::ffi::OsStr::new("--db")){return Err("ERR_VALIDATION")}
    let path=PathBuf::from(a.next().ok_or("ERR_VALIDATION")?);
    if a.next().is_some(){return Err("ERR_VALIDATION")}
    if !ordinary(&path){return Err("ERR_INVALID_SNAPSHOT_LOCATION")}
    if !closed(&path){return Err("ERR_SNAPSHOT_MUST_BE_CLOSED")}
    let metadata=fs::symlink_metadata(&path).map_err(|_|"ERR_INVALID_SNAPSHOT_LOCATION")?;
    let initial=(metadata.len(),metadata.modified().map_err(|_|"ERR_INVALID_SNAPSHOT_LOCATION")?);
    let mut input=Vec::new();
    io::stdin().lock().take(128*1024+1).read_to_end(&mut input).map_err(|_|"ERR_VALIDATION")?;
    if input.len()>128*1024{return Err("ERR_VALIDATION")}
    let call=serde_json::from_slice(&input).map_err(|_|"ERR_VALIDATION")?;
    let c=Connection::open_with_flags(immutable_uri(&path)?,OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NOFOLLOW|OpenFlags::SQLITE_OPEN_URI)
        .map_err(|_|"ERR_READ_UNAVAILABLE")?;
    if !closed(&path){return Err("ERR_SNAPSHOT_MUST_BE_CLOSED")}
    c.pragma_update(None,"query_only",true).map_err(|_|"ERR_READ_UNAVAILABLE")?;
    let data=query(&c,call).map_err(|e|e.code)?;
    let end=fs::symlink_metadata(&path).map_err(|_|"ERR_SNAPSHOT_CHANGED")?;
    if !ordinary(&path)||!closed(&path)||(end.len(),end.modified().map_err(|_|"ERR_SNAPSHOT_CHANGED")?)!=initial{
        return Err("ERR_SNAPSHOT_CHANGED");
    }
    Ok(data)
}
fn main(){
    let (data,code)=match run(){Ok(v)=>(v,0),Err(code)=>(json!({"schema":"pandian-discovery-read/1","error":{"code":code}}),2)};
    let mut w=io::stdout().lock();
    let _=writeln!(w,"{data}");let _=w.flush();
    std::process::exit(code);
}

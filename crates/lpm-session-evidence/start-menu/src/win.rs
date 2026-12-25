use super::*;use lpm_os_win::{with_pinned,read_shortcut_scoped,ShortcutError};
use std::{ffi::OsString,fs,os::windows::ffi::OsStringExt};
use windows_sys::{core::GUID,Win32::{UI::Shell::{SHGetKnownFolderPath,FOLDERID_Programs,FOLDERID_CommonPrograms,KF_FLAG_DONT_VERIFY},System::Com::{CoTaskMemFree,CoInitializeEx,CoUninitialize,COINIT_APARTMENTTHREADED}}};
struct Co(bool);
impl Drop for Co{fn drop(&mut self){if self.0{unsafe{CoUninitialize()}}}}
struct Wide(*mut u16);
impl Drop for Wide{fn drop(&mut self){if !self.0.is_null(){unsafe{CoTaskMemFree(self.0.cast())}}}}
fn known(id:&GUID)->Option<PathBuf>{
 let mut p=std::ptr::null_mut();
 let hr=unsafe{SHGetKnownFolderPath(id,KF_FLAG_DONT_VERIFY as u32,std::ptr::null_mut(),&mut p)};let w=Wide(p);
 if hr<0||w.0.is_null(){return None}let mut n=0;while n<32760&&unsafe{*w.0.add(n)}!=0{n+=1}
 if n==0||n>=32760{return None}let v=PathBuf::from(OsString::from_wide(unsafe{std::slice::from_raw_parts(w.0,n)}));key(&v)?;Some(v)
}
struct Real;
impl ReadMenu for Real{
 fn list(&mut self,p:&Path,remaining:usize)->Result<(Vec<Node>,bool),Issue>{
  with_pinned(p,true,|_,_|{
   let it=fs::read_dir(p).map_err(|_|Issue::UnverifiedFolder)?;let mut rows=vec![];let mut complete=true;
   for x in it{if rows.len()>=remaining{complete=false;break}let Ok(x)=x else{complete=false;break};let v=x.path();
    use std::os::windows::fs::MetadataExt;let kind=match fs::symlink_metadata(&v){
    Ok(md) if md.file_attributes()&0x400!=0=>Kind::Other,
    Ok(md) if md.is_dir()=>Kind::Directory,
    Ok(md) if md.is_file()&&v.extension().is_some_and(|n|n.eq_ignore_ascii_case("lnk"))=>Kind::Link,
    Ok(_)=>Kind::Other,Err(_)=>{complete=false;Kind::Other}};
    rows.push(Node{path:v,kind})
   }
   Ok((rows,complete))
  }).map_err(|_|Issue::UnverifiedFolder)?
 }
 fn shortcut(&mut self,p:&Path,allow:&BTreeMap<String,KnownFile>)->Result<(String,String),Issue>{
  let f=read_shortcut_scoped(p,&|t|key(t).is_some_and(|k|allow.contains_key(&k))).map_err(|v|match v{
   ShortcutError::Rejected{stage:"exact_target_not_in_selected_observations"}=>Issue::NotInScope,_=>Issue::Untrusted})?;
  // A nondefault working directory may itself change meaning; accept only exact target parent.
  let target=PathBuf::from(f.target);let k=key(&target).ok_or(Issue::NotInScope)?;
  if !f.arguments.is_empty(){return Err(Issue::ArgumentsOrWorkingDirectory)}
  if let Some(cwd)=f.working_directory{let parent=target.parent().and_then(key).ok_or(Issue::Untrusted)?;
   if key(Path::new(&cwd)).as_ref()!=Some(&parent){return Err(Issue::ArgumentsOrWorkingDirectory)}
  }
  let file=allow.get(&k).ok_or(Issue::NotInScope)?;
  let id=with_pinned(&target,false,|i,_|(format!("win-{:08x}",i.volume_serial),format!("{:016x}",i.file_index))).map_err(|_|Issue::TargetChanged)?;
  if id.0!=file.volume_id||id.1!=file.file_id{return Err(Issue::TargetChanged)} Ok(id)
 }
}
pub(super) fn collect(files:&[KnownFile],out:&mut Output){
 let hr=unsafe{CoInitializeEx(std::ptr::null(),COINIT_APARTMENTTHREADED as u32)};
 // RPC_E_CHANGED_MODE: the caller already owns a different initialized apartment.
 if hr<0&&hr!=0x80010106u32 as i32{out.incomplete("menu_com_unavailable");return}
 let _co=Co(hr>=0);let mut roots=vec![];out.coverage_complete=true;
 for (source,id) in [(Source::CurrentUserPrograms,FOLDERID_Programs),(Source::CommonPrograms,FOLDERID_CommonPrograms)]{
  if let Some(p)=known(&id){roots.push((source,p));}else{out.incomplete("menu_known_folder_unavailable");}
 }
 walk(&mut Real,roots,files,4096,128,4,Instant::now()+Duration::from_millis(1000),out)
}

struct StreamCursor{directory:PathBuf,expected:lpm_os_win::FileIdentity,entries:fs::ReadDir,buffer:std::collections::VecDeque<Node>}
impl paged::MenuStream for Real{
    type Cursor=StreamCursor;
    fn open(&mut self,dir:&Path)->Result<Self::Cursor,Issue>{
        key(dir).ok_or(Issue::UnverifiedFolder)?;
        with_pinned(dir,true,|expected,_|Ok(StreamCursor{directory:dir.to_owned(),expected,
            entries:fs::read_dir(dir).map_err(|_|Issue::UnverifiedFolder)?,buffer:std::collections::VecDeque::new()}))
            .map_err(|_|Issue::UnverifiedFolder)?
    }
    fn next(&mut self,c:&mut StreamCursor)->Result<Option<Node>,Issue>{
        use std::os::windows::fs::MetadataExt;
        if let Some(node)=c.buffer.pop_front(){return Ok(Some(node))}
        with_pinned(&c.directory,true,|seen,_|{
            if seen!=c.expected{return Err(Issue::UnverifiedFolder);}
            for _ in 0..32 {
                let Some(item)=c.entries.next()else{break;};
                let p=item.map_err(|_|Issue::UnverifiedFolder)?.path();
                let md=fs::symlink_metadata(&p).map_err(|_|Issue::UnverifiedFolder)?;
                let k=if md.file_attributes()&0x400!=0{Kind::Other}else if md.is_dir(){Kind::Directory}
                    else if md.is_file()&&p.extension().is_some_and(|s|s.eq_ignore_ascii_case("lnk")){Kind::Link}else{Kind::Other};
                c.buffer.push_back(Node{path:p,kind:k});
            }
            Ok(c.buffer.pop_front())
        }).map_err(|_|Issue::UnverifiedFolder)?
    }
    fn shortcut(&mut self,c:&mut StreamCursor,p:&Path,a:&BTreeMap<String,KnownFile>)->Result<(String,String),Issue>{
        let parent=p.parent().and_then(key).ok_or(Issue::UnverifiedFolder)?;
        if key(&c.directory).as_deref()!=Some(&parent){return Err(Issue::UnverifiedFolder)}
        with_pinned(&c.directory,true,|seen,_|{
            if seen!=c.expected{return Err(Issue::TargetChanged);}
            <Self as ReadMenu>::shortcut(self,p,a)
        }).map_err(|_|Issue::TargetChanged)?
    }

}
pub(super) fn collect_paged(files:&[KnownFile],limits:paged::Limits,mut stop:impl FnMut()->bool)->paged::ResultData{
    let hr=unsafe{CoInitializeEx(std::ptr::null(),COINIT_APARTMENTTHREADED as u32)};
    if hr<0&&hr!=0x80010106u32 as i32{return paged::empty("menu_com_unavailable",false)}
    let _co=Co(hr>=0);let mut roots=vec![];let mut unavailable=0;
    for (source,id) in [(Source::CurrentUserPrograms,FOLDERID_Programs),(Source::CommonPrograms,FOLDERID_CommonPrograms)]{
        if let Some(p)=known(&id){roots.push((source,p));}else{unavailable+=1;}
    }
    let mut crawl=paged::Crawl::new(roots,files,limits);let deadline=Instant::now()+Duration::from_millis(limits.max_ms);
    for _ in 0..unavailable{crawl.result.output.incomplete("menu_known_folder_unavailable");}
    let mut backend=Real;
    while !crawl.result.stats.done{
        crawl.page(&mut backend,&mut ||stop()||Instant::now()>=deadline);
    }
    crawl.result
}

use super::*;
use std::{fs,io::Read};
use sha2::{Digest,Sha256};
use lpm_os_win::{FileIdentity,read_uninstall_registry_scoped,read_shortcut_scoped,with_pinned,pinned_identity_chain,RegistryHive,RegistryView};

const MAX_MATCHED_SHORTCUTS:usize=256;
const MAX_ENUMERATED_SHORTCUT_ITEMS:usize=2048;
const MAX_ROOT_PE_BYTES:usize=32*1024*1024;
struct Budget<'a> { file:&'a mut fs::File, bytes:&'a mut usize }
impl std::io::Seek for Budget<'_> {
    fn seek(&mut self,position:std::io::SeekFrom)->std::io::Result<u64>{self.file.seek(position)}
}
impl std::io::Read for Budget<'_> {
    fn read(&mut self,out:&mut[u8])->std::io::Result<usize>{
        if *self.bytes==0&&!out.is_empty(){return Err(std::io::Error::other("version read budget"));}
        let cap=(*self.bytes).min(out.len());
        let n=self.file.read(&mut out[..cap])?;
        *self.bytes-=n;
        Ok(n)
    }
}

fn local_fixed(path:&Path)->bool{
    let Some(k)=key(path)else{return false;};
    let root=[k.as_bytes()[0] as u16,58,92,0];
    matches!(unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr())},2|3|5|6)
}
fn ids(i:FileIdentity)->(String,String){
    (format!("win-{:08x}",i.volume_serial),format!("{:016x}",i.file_index))
}
fn issue(out:&mut Capture,code:&'static str){
    if let Some(p)=out.issues.iter_mut().find(|p|p.code==code){p.count+=1;}
    else{out.issues.push(Reason{code,count:1});}
}
fn registry_for(parents:&BTreeSet<String>)->RegistrySession{
    let mut result=RegistrySession::default();
    if parents.is_empty(){return result}
    if let Ok(inv)=read_uninstall_registry_scoped(&|path|key(Path::new(path)).is_some_and(|k|parents.contains(&k))){
        for err in inv.issues {
            let code=match err.phase{
                "view_unavailable"=>"registry_view_unavailable","view_missing"=>"registry_view_missing",
                "value_read"|"key_open"|"value_invalid"=>"registry_partial_entry",
                "view_budget"=>"registry_view_budget",_=>"registry_provider_partial",
            };
            if let Some(r)=result.issues.iter_mut().find(|r|r.code==code){r.count+=1;}
            else{result.issues.push(Reason{code,count:1});}
        }
        for r in inv.records{
            let Some(p)=r.install_location.map(PathBuf::from)else{continue};
            let Some(k)=key(&p).filter(|k|parents.contains(k))else{continue};
            let view=match(r.hive,r.view){
                (RegistryHive::CurrentUser,RegistryView::Wow32)=>"hkcu32",(RegistryHive::CurrentUser,RegistryView::Wow64)=>"hkcu64",
                (RegistryHive::LocalMachine,RegistryView::Wow32)=>"hklm32",(RegistryHive::LocalMachine,RegistryView::Wow64)=>"hklm64",
            };
            result.records.entry(k).or_default().push(RegistryFact{install_root:p,name:r.display_name,publisher:r.publisher,version:r.display_version,view,
                system_component:r.system_component.unwrap_or(false)});
        }
    }else{result.issues.push(Reason{code:"registry_provider_unavailable",count:1});}
    result
}
pub(super) fn registry_session(requests:&[Request])->RegistrySession {
    let mut parents=BTreeSet::new();
    for r in requests {
        if !r.include_user_sources {continue}
        let Some(root)=key(&r.root)else{continue};
        let dirs:BTreeSet<_>=r.directories.iter().filter_map(|d|key(&d.path)).collect();
        for e in r.inputs.iter().take(MAX_INPUT){
            let Some(exe)=key(&e.path).filter(|p|within(p,&root))else{continue};
            let mut next=parent_key(&exe);
            while let Some(dir)=next{
                if !within(&dir,&root){break}
                if dirs.contains(&dir){parents.insert(dir.clone());}
                if dir==root{break}
                next=parent_key(&dir);
            }
        }
    }
    registry_for(&parents)
}
pub(super) fn capture(req:&Request,cached:Option<&RegistrySession>)->Capture{
    let mut out=Capture::default();
    if req.inputs.len()>MAX_INPUT||req.shortcut_dirs.len()>MAX_SHORTCUT_DIRS||req.shortcut_inputs.len()>MAX_SCOPED_SHORTCUTS||req.shortcut_inputs_incomplete{
        issue(&mut out,"source_budget");
    }
    let Some(root)=key(&req.root)else{issue(&mut out,"selected_root_not_local_absolute");return out;};
    if !local_fixed(&req.root){issue(&mut out,"selected_root_not_local_volume");return out;}
    if with_pinned(&req.root,true,|owner,_file|{
        let mut index=BTreeMap::new();
        let mut fields=BTreeMap::new();
        let mut pe_bytes=MAX_ROOT_PE_BYTES;
        for o in req.inputs.iter().take(MAX_INPUT) {
            let Some(k)=key(&o.path).filter(|p|within(p,&root)&&p.ends_with(".exe"))else{continue;};
            if o.size>16*1024*1024*1024||!token(&o.volume_id)||!token(&o.file_id){issue(&mut out,"pe_input_unverified_or_large");continue;}
            if let Some(old)=index.insert(k.clone(),o){
                issue(&mut out,"duplicate_observation_untrusted");
                if old.volume_id!=o.volume_id||old.file_id!=o.file_id{fields.remove(&k);}
                continue;
            }
            let found=with_pinned(&o.path,false,|i,f|{
                let (vol,id)=ids(i);
                if i.file_index==0||i.volume_serial!=owner.volume_serial||vol!=o.volume_id||id!=o.file_id{
                    return None;
                }
                let a=f.metadata().ok()?;
                let modified=a.modified().ok()?;
                if a.len()!=o.size{return None;}
                let pe_read_attempted=pe_bytes>0;
                let version=if !pe_read_attempted {Err(pe::Error::Limit)}else{
                    let result=pe::read(&mut Budget{file:f,bytes:&mut pe_bytes},a.len());
                    if pe_bytes==0&&result.is_err(){Err(pe::Error::Limit)}else{result}
                };
                let b=f.metadata().ok()?;
                if b.len()!=a.len()||b.modified().ok()!=Some(modified){return None;}
                Some((vol,id,version,pe_read_attempted))
            });
            match found{
                Ok(Some((volume_id,file_id,result,pe_read_attempted)))=>{
                    let pe=match result{Ok(v)=>Some(v),Err(e)=>{issue(&mut out,e.code());None}};
                    fields.insert(k.clone(),(volume_id.clone(),file_id.clone()));
                    out.files.push(FileEvidence{path:o.path.clone(),volume_id,file_id,size:o.size,pe,pe_read_attempted});
                },
                _=>issue(&mut out,"provider_identity_changed_or_unverified"),
            }
        }
        let mut parents:BTreeSet<String>=index.keys().filter(|p|fields.contains_key(*p)).filter_map(|p|parent_key(p)).collect();
        // Reopen only directories already observed in this session and needed by
        // an observed executable's parent chain; never open from a registry value.
        let mut ancestors=BTreeSet::new();
        for p in &parents {
            let mut next=Some(p.clone());
            while let Some(dir)=next {
                if !within(&dir,&root)||!ancestors.insert(dir.clone())||dir==root{break}
                next=parent_key(&dir);
            }
        }
        if req.include_user_sources{
            const LIMIT:usize=2048;
            let mut checked=0;
            let mut exact_dirs=BTreeMap::new();
            for d in &req.directories {
                if let Some(k)=key(&d.path).filter(|x|ancestors.contains(x)){
                    if exact_dirs.insert(k,Some(d)).is_some(){
                        if let Some(k)=key(&d.path){exact_dirs.insert(k,None);}
                    }
                }
            }
            for (k,d) in exact_dirs {
                let Some(d)=d else{issue(&mut out,"nested_directory_ambiguous");continue;};
                if checked>=LIMIT{issue(&mut out,"nested_directory_budget");break;}
                checked+=1;
                let ok=with_pinned(&d.path,true,|i,_|i.file_index!=0&&i.volume_serial==owner.volume_serial&&ids(i)==(d.volume_id.clone(),d.file_id.clone())).unwrap_or(false);
                if ok{parents.insert(k);out.checked_dirs.push(d.clone());}
                else{issue(&mut out,"nested_directory_identity_unverified");}
            }
            let confirmed:BTreeMap<_,_>=out.checked_dirs.iter().filter_map(|d|Some((key(&d.path)?,(d.volume_id.clone(),d.file_id.clone())))).collect();
            for (exe,ids_exe) in &fields {
                let Some(o)=index.get(exe)else{continue};
                let match_chain=|mut chain:Vec<FileIdentity>|{
                    let Some(e)=chain.pop()else{return false;};
                    if e.is_directory||ids(e)!=*ids_exe{return false;}
                    let mut par=parent_key(exe);
                    for i in chain.into_iter().rev(){
                        let Some(p)=par else{return false;};
                        if !i.is_directory||i.volume_serial!=owner.volume_serial||confirmed.get(&p)!=Some(&ids(i)){return false;}
                        if p==root{return true;}
                        par=parent_key(&p);
                    }
                    false
                };
                if pinned_identity_chain(&o.path).ok().is_some_and(match_chain){out.anchored_exes.insert(o.path.clone());}
            }
            // Keep observed possible registered boundaries even if their individual
            // handle check failed. These can withhold a proof, never grant it.
            let observed_candidates:BTreeSet<_>=req.directories.iter().filter_map(|d|key(&d.path)).filter(|k|ancestors.contains(k)).collect();
            parents.extend(observed_candidates);

            let owned;
            let registry=if let Some(c)=cached{c}else{owned=registry_for(&parents);&owned};
            for r in &registry.issues { for _ in 0..r.count { issue(&mut out,r.code); } }
            out.registry_counts.insert("registry_session_scope_root_lookups",parents.len());
            for parent in &parents {if let Some(rows)=registry.records.get(parent){out.registry.extend(rows.iter().cloned());}}
            out.registry_counts.insert("registry_session_scope_rows_materialized",out.registry.len());
            let app_paths=crate::app_paths::read(&fields,&req.inputs,&root,&mut |code|issue(&mut out,code));
            out.app_paths=app_paths;
        }
        // New production route: only ordinary .lnk files explicitly observed
        // during the same selected-root scan. Do not enumerate additional
        // shortcuts, follow Shell/COM, resolve dynamic paths or read external
        // link targets. Hold source and ancestor handles against write/delete.
        for source in req.shortcut_inputs.iter().take(MAX_SCOPED_SHORTCUTS){
            if out.shortcuts.len()>=MAX_MATCHED_SHORTCUTS{issue(&mut out,"shortcut_source_budget");break}
            let Some(sk)=key(&source.path).filter(|k|within(k,&root)&&k.ends_with(".lnk"))else{issue(&mut out,"shortcut_source_identity_unverified");continue};
            if parent_key(&sk)!=key(&source.parent)||!token(&source.volume_id)||!token(&source.file_id)||source.size>1024*1024{issue(&mut out,"shortcut_source_identity_unverified");continue}
            let permitted=|target:&Path|key(target).is_some_and(|t|fields.contains_key(&t));
            let gated=with_pinned(&source.path,false,|id,f|{
                if id.volume_serial!=owner.volume_serial||ids(id)!=(source.volume_id.clone(),source.file_id.clone())||f.metadata().ok().map(|m|m.len())!=Some(source.size){return None}
                let mut raw=Vec::new();f.take(source.size+1).read_to_end(&mut raw).ok()?;
                if raw.len() as u64!=source.size{return None}
                let hash=format!("{:x}",Sha256::digest(&raw));
                Some(read_shortcut_scoped(&source.path,&permitted).map(|v|(v,hash)))
            });
            let (v,hash)=match gated{
                Ok(Some(Ok(v)))=>v,
                Ok(Some(Err(lpm_os_win::ShortcutError::Rejected{stage:"exact_target_not_in_selected_observations"})))=>{issue(&mut out,"shortcut_target_out_of_scope");continue},
                Ok(Some(Err(_)))=>{issue(&mut out,"shortcut_not_safely_parsed");continue},
                _=>{issue(&mut out,"shortcut_source_identity_changed");continue}
            };
            if !v.arguments.is_empty(){issue(&mut out,"shortcut_arguments_withheld");continue}
            let target=PathBuf::from(v.target);let Some(k)=key(&target)else{continue};
            if v.working_directory.as_ref().is_some_and(|cwd|key(Path::new(cwd)).zip(parent_key(&k)).is_none_or(|(a,b)|a!=b)){issue(&mut out,"shortcut_custom_working_directory_withheld");continue}
            let Some((vid,fid))=fields.get(&k)else{continue};
            if with_pinned(&target,false,|i,_|ids(i)).ok().as_ref()!=Some(&(vid.clone(),fid.clone())){issue(&mut out,"shortcut_target_identity_changed");continue}
            out.shortcuts.push(ShortcutFact{source_path:source.path.clone(),source_identity:Some((source.volume_id.clone(),source.file_id.clone())),source_receipt:Some((source.size,hash)),target_path:target,volume_id:vid.clone(),file_id:fid.clone()});
        }
        let mut enumerated=0usize;
        'directories:for dir in req.shortcut_dirs.iter().take(MAX_SHORTCUT_DIRS){
            if !local_fixed(dir){issue(&mut out,"shortcut_dir_not_local");continue;}
            let rows=with_pinned(dir,true,|directory_identity,_file|{
                let mut entries=Vec::new();
                let Ok(it)=fs::read_dir(dir)else{issue(&mut out,"shortcut_dir_unavailable");return (directory_identity,entries);};
                for row in it{
                    enumerated+=1;
                    if enumerated>MAX_ENUMERATED_SHORTCUT_ITEMS{issue(&mut out,"shortcut_enumeration_budget");break;}
                    let Ok(row)=row else{issue(&mut out,"shortcut_enumeration_incomplete");continue;};
                    let p=row.path();
                    if p.extension().and_then(|v|v.to_str()).is_some_and(|v|v.eq_ignore_ascii_case("lnk")){
                        entries.push(p);
                    }
                }
                (directory_identity,entries)
            });
            let Ok((shortcut_dir_id,mut rows))=rows else{issue(&mut out,"shortcut_dir_unavailable");continue;};
            rows.sort();
            for source in rows {
                if out.shortcuts.len()>=MAX_MATCHED_SHORTCUTS{issue(&mut out,"shortcut_result_budget");break 'directories;}
                let permitted=|target:&Path|key(target).is_some_and(|t|fields.contains_key(&t));
                let gated=with_pinned(dir,true,|current,_|
                    (current==shortcut_dir_id).then(||read_shortcut_scoped(&source,&permitted)));
                let fields_read=match gated {
                    Ok(Some(Ok(f)))=>f,
                    Ok(Some(Err(lpm_os_win::ShortcutError::Rejected{stage:"exact_target_not_in_selected_observations"})))=>{issue(&mut out,"shortcut_target_out_of_scope");continue;},
                    Ok(Some(Err(_)))=>{issue(&mut out,"shortcut_not_safely_parsed");continue;},
                    _=>{issue(&mut out,"shortcut_directory_identity_changed");continue;},
                };
                // Arguments are explicitly never propagated; such shortcuts cannot
                // safely corroborate an ordinary executable identity in this slice.
                if !fields_read.arguments.is_empty(){issue(&mut out,"shortcut_arguments_withheld");continue;}
                let link_target=PathBuf::from(fields_read.target);
                let Some(k)=key(&link_target)else{continue;};
                if fields_read.working_directory.as_ref().is_some_and(|cwd|key(Path::new(cwd)).zip(parent_key(&k)).is_none_or(|(a,b)|a!=b)){
                    issue(&mut out,"shortcut_custom_working_directory_withheld");continue;
                }
                let Some((vid,fid))=fields.get(&k)else{continue;};
                if with_pinned(&link_target,false,|i,_|ids(i)).ok().as_ref()!=Some(&(vid.clone(),fid.clone())){
                    issue(&mut out,"shortcut_target_identity_changed");continue;
                }
                out.shortcuts.push(ShortcutFact{source_path:source,source_identity:None,source_receipt:None,target_path:link_target,volume_id:vid.clone(),file_id:fid.clone()});
            }
            if enumerated>MAX_ENUMERATED_SHORTCUT_ITEMS{break;}
        }
    }).is_err(){issue(&mut out,"selected_root_unverified");}
    out
}

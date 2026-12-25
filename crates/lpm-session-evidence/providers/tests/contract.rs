use pandian_m1_win_providers::{correlate,pe,Capture,FileEvidence,ObservedDir,ObservedFile,RegistryFact,Request,ShortcutFact,VersionEvidence};
use std::{io::Cursor,path::PathBuf};

fn request()->Request{
    Request{directories:vec![ObservedDir{path:"C:/Sandbox".into(),volume_id:"win-00000100".into(),file_id:"0000000000000100".into()},ObservedDir{path:"C:/Sandbox/App".into(),volume_id:"win-00000100".into(),file_id:"0000000000000101".into()}],root:"C:\\Sandbox".into(),inputs:vec![ObservedFile{
        path:"C:\\Sandbox\\App\\main.exe".into(),parent:"C:\\Sandbox\\App".into(),
        volume_id:"win-00000100".into(),file_id:"0000000000000001".into(),size:2048,
    }],shortcut_inputs:vec![],shortcut_inputs_incomplete:false,shortcut_dirs:vec!["C:\\QA\\Links".into()],include_user_sources:true}
}
fn version()->VersionEvidence{
    VersionEvidence{product_name:Some("Example Utility".into()),company_name:Some("Example Publisher".into()),
        file_version:Some("1.5.2.0".into()),product_version:Some("1.5.2".into())}
}
fn registry(dir:&str,publisher:&str,view:&'static str)->RegistryFact{
    RegistryFact{install_root:dir.into(),name:"Example Utility".into(),publisher:Some(publisher.into()),
                  version:Some("1.5.2".into()),view,system_component:false}
}
fn native_shape()->Capture{
    Capture{
        app_paths:Vec::new(),checked_dirs:request().directories,
        files:vec![FileEvidence{path:"C:\\Sandbox\\App\\main.exe".into(),volume_id:"win-00000100".into(),
            file_id:"0000000000000001".into(),size:2048,pe:Some(version()),pe_read_attempted:true}],
        registry:vec![registry("C:\\Sandbox\\App","Example Publisher","hkcu32"),
                      registry("c:\\sandbox\\app","Example Publisher","hklm64")],
        shortcuts:vec![ShortcutFact{source_identity:None,source_receipt:None,source_path:"C:\\QA\\Links\\Display.lnk".into(),target_path:"C:\\Sandbox\\App\\main.exe".into(),
                                    volume_id:"win-00000100".into(),file_id:"0000000000000001".into()}],
        path_dirs:vec!["c:\\Sandbox\\APP".into()],issues:vec![],..Capture::default()
    }
}
#[test]
fn real_identity_scoped_association_and_view_dedup_contract(){
    let found=correlate(&request(),native_shape());
    let r=&found.records[0];
    assert_eq!(r.installed.len(),1);
    assert_eq!(r.installed[0].views,vec!["hkcu32","hklm64"]);
    assert!(r.installed[0].strong);
    assert!(r.path_membership);
    assert_eq!(r.shortcuts.len(),1);assert!(!r.shortcuts[0].maintenance_name_hint);
}
#[test]
fn registry_only_or_wrong_publisher_and_prefix_path_do_not_prove_identity(){
    let mut c=native_shape();
    c.registry=vec![registry("c:/sandbox/App","unrelated","hklm64"),
        registry("c:/sandbox/App/Elsewhere","Example Publisher","hkcu64")];
    c.shortcuts[0].source_path=PathBuf::from("C:\\QA\\Links-Extra\\Display.lnk");
    c.path_dirs=vec!["C:\\Sandbox\\AppOne".into()];
    let f=correlate(&request(),c);
    assert_eq!(f.records[0].installed.len(),1);assert!(!f.records[0].installed[0].strong);
    assert!(f.records[0].shortcuts.is_empty());assert!(!f.records[0].path_membership);
    let mut c=native_shape();c.files[0].pe=None;
    let attempted=correlate(&request(),c);
    assert!(!attempted.records[0].installed[0].strong);
    assert!(attempted.records[0].pe.is_none()&&attempted.records[0].pe_read_attempted);
    let mut c=native_shape();c.files[0].pe=None;c.files[0].pe_read_attempted=false;
    let never_read=correlate(&request(),c);
    assert!(never_read.records[0].pe.is_none()&&!never_read.records[0].pe_read_attempted);
}
#[test]
fn changed_files_scope_uncertain_roles_and_opted_out_registry_abstain(){
    let mut c=native_shape();c.files[0].file_id="0000000000000002".into();
    let r=correlate(&request(),c);
    assert!(r.records.is_empty());
    assert!(r.unavailable.iter().any(|e|e.code=="provider_identity_changed_or_unverified"));
    let mut c=native_shape();c.shortcuts[0].source_path="C:\\QA\\Links\\Uninstall utility.lnk".into();
    let mut q=request();q.include_user_sources=false;
    let r=correlate(&q,c);
    assert!(r.records[0].installed.is_empty());assert!(!r.records[0].path_membership);
    assert!(r.records[0].shortcuts[0].maintenance_name_hint);
    q.root=r"\\server\share".into();
    assert!(correlate(&q,native_shape()).records.is_empty());
}
#[cfg(not(windows))]
#[test]
fn unsupported_platform_reports_no_live_records(){
    let report=pandian_m1_win_providers::collect(&request());
    assert!(report.records.is_empty());
    assert_eq!(report.unavailable[0].code,"windows_provider_unavailable");
}
fn word(buf:&mut [u8],offset:usize,n:u16){buf[offset..offset+2].copy_from_slice(&n.to_le_bytes());}
fn dword(buf:&mut [u8],offset:usize,n:u32){buf[offset..offset+4].copy_from_slice(&n.to_le_bytes());}
fn padded(buf:&mut Vec<u8>){buf.resize((buf.len()+3)&!3,0);}
fn wide(s:&str)->Vec<u8>{s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect()}
fn block(key:&str,typ:u16,val:&[u8],children:&[Vec<u8>])->Vec<u8>{
    let mut out=vec![0;6];out.extend(wide(key));padded(&mut out);out.extend(val);
    for child in children {padded(&mut out);out.extend(child);}
    let len=out.len() as u16;word(&mut out,0,len);word(&mut out,2,(val.len()/if typ==1{2}else{1}) as u16);word(&mut out,4,typ);out
}
fn language(company:&str)->Vec<u8>{
    let mut fixed=vec![0;52];
    dword(&mut fixed,0,0xfeef04bd);
    dword(&mut fixed,8,65536+5);dword(&mut fixed,12,2<<16);
    dword(&mut fixed,16,65536+5);dword(&mut fixed,20,2<<16);
    let en=block("040904b0",1,&[],&[
        block("CompanyName",1,&wide(company),&[]),block("ProductName",1,&wide("Example Utility"),&[]),
        block("ProductVersion",1,&wide("1.5.2"),&[]),block("Comments",1,&wide("not an interpreted field"),&[]),
    ]);
    let tables=block("StringFileInfo",1,&[],&[en]);
    block("VS_VERSION_INFO",0,&fixed,&[tables])
}
fn synthetic_pe(resource:&[u8])->Vec<u8>{
    let mut b=vec![0u8;2048];
    b[..2].copy_from_slice(b"MZ");dword(&mut b,60,128);
    b[128..132].copy_from_slice(b"PE\0\0");word(&mut b,134,1);word(&mut b,148,240);
    word(&mut b,152,0x20b);dword(&mut b,152+108,16);
    dword(&mut b,152+128,0x1000);dword(&mut b,152+132,1024);
    let s=152+240;b[s..s+5].copy_from_slice(b".rsrc");
    dword(&mut b,s+12,0x1000);dword(&mut b,s+16,1024);dword(&mut b,s+20,512);
    let r=512;for (p,key,next) in [(0,16,0x80000000|24),(24,1,0x80000000|48),(48,1033,72)]{
        word(&mut b,r+p+14,1);dword(&mut b,r+p+16,key);dword(&mut b,r+p+20,next);
    }
    dword(&mut b,r+72,0x1000+88);dword(&mut b,r+76,resource.len() as u32);
    b[r+88..r+88+resource.len()].copy_from_slice(resource);b
}
#[test]
fn portable_standard_pe_version_decode_is_bounded_exact_fields_only(){
    let v=language("Example Publisher");
    assert!(pe::version(&v).ok().as_ref()==Some(&version()));
    let bytes=synthetic_pe(&v);let n=bytes.len() as u64;
    assert!(pe::read(&mut Cursor::new(bytes.clone()),n).ok().as_ref()==Some(&version()));
    assert!(pe::read(&mut Cursor::new(&bytes[..600]),600).is_err());
    assert!(pe::read(&mut Cursor::new(&[0u8;128]),128).is_err());
}

#[test]
#[ignore = "requires independently compiled cloud-only tests/pe-fixture, never run that executable"]
fn actual_windres_binary_has_finitely_decoded_version_fields() {
    let p=std::env::var_os("PANDIAN_QA_COMPILED_PE_FILE").expect("synthetic fixture path");
    let mut raw=std::fs::File::open(p).unwrap();
    let n=raw.metadata().unwrap().len();
    let info=pe::read(&mut raw,n).unwrap();
    assert!(info==version());
}

#[test]
fn metadata_repeated_by_companion_exes_is_not_a_unique_registry_match() {
    let mut q=request();
    let mut c=native_shape();
    let mut app=q.inputs[0].clone();
    app.path="C:\\Sandbox\\App\\another.exe".into();
    app.file_id="0000000000000008".into();
    c.files.push(FileEvidence{path:app.path.clone(),volume_id:app.volume_id.clone(),file_id:app.file_id.clone(),
                              size:app.size,pe:Some(version()),pe_read_attempted:true});
    q.inputs.push(app);
    let r=correlate(&q,c);
    assert_eq!(r.records.len(),2);
    assert!(r.records.iter().flat_map(|s|s.installed.iter()).all(|i|!i.strong&&i.shared_product_concordance));
    assert!(r.unavailable.iter().any(|i|i.code=="registry_exact_entry_ambiguous"));
}

#[test]
fn scoped_shortcut_requires_its_own_physical_source_receipt_and_target() {
    let mut q=request();let mut c=native_shape();
    q.shortcut_dirs.clear();
    q.shortcut_inputs=vec![ObservedFile{path:"C:/Sandbox/start.lnk".into(),parent:"C:/Sandbox".into(),volume_id:"win-00000100".into(),file_id:"0000000000000099".into(),size:128}];
    c.shortcuts[0].source_path=q.shortcut_inputs[0].path.clone();
    c.shortcuts[0].source_identity=Some((q.shortcut_inputs[0].volume_id.clone(),q.shortcut_inputs[0].file_id.clone()));
    c.shortcuts[0].source_receipt=Some((128,"a".repeat(64)));
    assert_eq!(correlate(&q,c).records[0].shortcuts.len(),1);
    for mode in 0..4{
        let mut c=native_shape();
        c.shortcuts[0].source_path=q.shortcut_inputs[0].path.clone();
        c.shortcuts[0].source_identity=Some((q.shortcut_inputs[0].volume_id.clone(),q.shortcut_inputs[0].file_id.clone()));
        c.shortcuts[0].source_receipt=Some((128,"a".repeat(64)));
        match mode{0=>c.shortcuts[0].source_identity.as_mut().unwrap().1="badsource".into(),1=>c.shortcuts[0].source_receipt.as_mut().unwrap().0=129,2=>c.shortcuts[0].source_receipt.as_mut().unwrap().1="bad".into(),3=>c.shortcuts[0].file_id="wrongtarget".into(),_=>unreachable!()}
        assert_eq!(correlate(&q,c).records[0].shortcuts.len(),0,"mode {mode}");
    }
}

#[test]
fn indexed_parent_requires_current_directory_identity_and_same_volume(){
 for mode in 0..5{
  let mut q=request();let mut c=native_shape();
  match mode{0=>c.checked_dirs[1].file_id="changed".into(),1=>c.checked_dirs[1].volume_id="other-volume".into(),2=>c.checked_dirs.clear(),3=>q.directories.push(q.directories[1].clone()),4=>{let mut d=q.directories[1].clone();d.path="C:/Sandbox".into();q.directories[0]=d.clone();c.checked_dirs[0]=d;},_=>unreachable!()}
  let r=correlate(&q,c);assert!(r.records[0].installed.is_empty(),"mode={mode}");assert!(r.unavailable.iter().any(|e|e.code=="registry_direct_boundary_identity_unverified"));assert!(!r.scoped_registry.is_empty());
 }
}
#[test]
fn indexed_late_8193rd_fact_is_not_silently_truncated_and_excess_is_explicit(){
 let mut q=request();let mut c=native_shape();let each=16;let mut inputs=vec![];let mut files=vec![];let mut dirs=vec![q.directories[0].clone()];let mut facts=vec![];
 // 513 distinct observed roots not possible from 512 input; 511 roots, 17
 // rows per root fits candidate bucket and exceeds the old 8192 loop.
 for i in 0..511{let path=format!("C:/Sandbox/目录{i:04}");let d=ObservedDir{path:path.clone().into(),volume_id:"win-00000100".into(),file_id:format!("{:016x}",i+1000)};dirs.push(d);let exe=ObservedFile{path:format!("{path}/main.exe").into(),parent:path.clone().into(),volume_id:"win-00000100".into(),file_id:format!("{:016x}",i+5000),size:2048};files.push(FileEvidence{path:exe.path.clone(),volume_id:exe.volume_id.clone(),file_id:exe.file_id.clone(),size:exe.size,pe:Some(version()),pe_read_attempted:true});inputs.push(exe);for _ in 0..each+1{facts.push(registry(&path,"Example Publisher","hklm64"));}}
 assert!(facts.len()>8192);q.inputs=inputs;q.directories=dirs.clone();q.shortcut_dirs.clear();c.checked_dirs=dirs;c.files=files;c.shortcuts.clear();c.registry=facts;
 let late=correlate(&q,c);assert_eq!(late.records.len(),511);assert!(late.records.iter().all(|r|r.installed.len()==1&&r.installed[0].strong));assert_eq!(late.registry_counts["registry_index_candidate_rows_compared"],511*(each+1));
 let mut c=native_shape();c.registry=vec![registry("C:/Sandbox/App","Example Publisher","hklm64");513];let r=correlate(&request(),c);assert!(r.records[0].installed.is_empty());assert!(r.unavailable.iter().any(|e|e.code=="registry_index_bucket_budget"));
 let mut c=native_shape();c.registry=vec![registry("C:/Sandbox/App","Example Publisher","hklm64");32769];let r=correlate(&request(),c);assert!(r.records[0].installed.is_empty()&&r.scoped_registry.is_empty());assert!(r.unavailable.iter().any(|e|e.code=="registry_index_capture_budget"));
}
#[test]
fn nearest_ancestor_stays_raw_boundary_not_direct_entry(){
 let mut q=request();let mut c=native_shape();q.directories.push(ObservedDir{path:"C:/Sandbox/App/bin".into(),volume_id:"win-00000100".into(),file_id:"0000000000000102".into()});q.inputs[0].path="C:/Sandbox/App/bin/main.exe".into();q.inputs[0].parent="C:/Sandbox/App/bin".into();c.files[0].path=q.inputs[0].path.clone();c.checked_dirs=q.directories.clone();c.registry.push(registry("C:/Sandbox/AppOne","Example Publisher","hklm64"));c.registry.push(registry("D:/Sandbox/App","Example Publisher","hklm64"));
 let r=correlate(&q,c);assert!(r.records[0].installed.is_empty());assert_eq!(r.scoped_registry.len(),2);assert!(r.unavailable.iter().any(|x|x.code=="registry_provider_partial_scope"&&x.count==2));
 // A separately registered nested boundary may be its own direct product;
 // outer same-name registration must never be counted as direct owner.
 let mut c=native_shape();c.files[0].path=q.inputs[0].path.clone();c.checked_dirs=q.directories.clone();c.registry.push(registry("C:/Sandbox/App/bin","Example Publisher","hklm64"));let r=correlate(&q,c);assert_eq!(r.records[0].installed.len(),1);assert_eq!(r.records[0].installed[0].install_root,q.inputs[0].parent);assert_eq!(r.scoped_registry.len(),3);
}

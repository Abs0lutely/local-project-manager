//! Static AI bundle candidates reuse the v11 directory observation store.
use super::{invalid_report,required_text,R,resource_collections as dirs};
use rusqlite::Transaction;
use serde_json::Value;
use std::collections::BTreeSet;

fn member(v:&Value,root:&Value)->bool{
    v["relative_path"].as_str().is_some_and(|p|p!="."&&dirs::relative(p))&&
    dirs::local_id(&v["identity"],root)&&v["size_bytes"].as_u64().is_some_and(|n|n>0)
}
fn verified_path(v:&Value,suffix:&str)->bool{v["relative_path"].as_str().is_some_and(|p|p.to_ascii_lowercase().ends_with(suffix))}
fn valid_conda(proof:&Value,root:&Value)->bool{
    let Some(files)=proof["conda_files"].as_array() else{return false};
    let paths=pandian_scanner::conda_base::FILES;
    let mut ids=BTreeSet::new();
    files.len()==paths.len() && files.iter().zip(paths).all(|(f,path)|
        member(f,root)&&f["relative_path"]==path&&ids.insert(f["identity"]["file_id"].as_str().unwrap_or_default())&&
        (!path.ends_with(".exe")||(f["pe"]["bytes_checked"]==pandian_scanner::shallow_independent_entry::PE_BYTES_CHECKED&&
            matches!(f["pe"]["subsystem"].as_u64(),Some(2|3)))))
}
fn validated(report:&Value,root:&Value)->R<Option<(String,Vec<Value>)>>{
    let Some(c)=report.get("bundle_collections")else{return Ok(None)};
    let instance=required_text(c,"volume_instance")?;let items=c["items"].as_array().ok_or_else(invalid_report)?;
    if c["policy"]!=crate::shallow_ai_bundle::POLICY||c["root_identity"]!=*root||
       c["name_candidates"].as_u64().and_then(|n|n.checked_sub(c["withheld"].as_u64()?))!=Some(items.len() as u64){return Err(invalid_report())}
    let mut paths=BTreeSet::new();let mut ids=BTreeSet::new();
    for row in items{
        let path=required_text(row,"relative_root")?;let p=&row["proof"];
        let id=required_text(&p["directory_identity"],"file_id")?;
        let l=&p["launcher"];let rt=&p["runtime"];let app=&p["application"];let r=&p["resource"];let tool=&p["supporting_tool"];
        let bound=member(l,root)&&member(rt,root)&&member(app,root)&&
           (verified_path(l,".bat")||verified_path(l,".cmd"))&&l["size_bytes"].as_u64().is_some_and(|n|n<=pandian_scanner::shallow_ai_bundle::MAX_LAUNCHER_BYTES as u64)&&
           verified_path(rt,"/python.exe")&&verified_path(app,".py");
        let given=p["resource_binding"].as_str();
        let probe_ok=p.get("resource_probe").is_none_or(|h|{
            let parent=r["relative_path"].as_str().and_then(|s|s.rsplit_once('/')).map(|(d,_)|d);
            let n=h["headers_checked"].as_u64().unwrap_or(0);
            h["policy"]=="observed_model_folder_pytorch_metadata_v1"&&p["status"]=="verified"&&
            parent.is_some_and(pandian_scanner::shallow_ai_bundle::resource_dir)&&h["model_payload_read"]==false&&
            (1..=3).contains(&n)&&h["directories_considered"].as_u64().is_some_and(|v|(1..=4).contains(&v))&&
            h["metadata_bytes_read"].as_u64().is_some_and(|v|v>0&&v<=n*4096)
        });
        let resource=probe_ok&&member(r,root)&&r["relative_path"].as_str().is_some_and(pandian_scanner::shallow_ai_bundle::model_resource_path);
        let tool_ok=member(tool,root)&&verified_path(tool,"/ffmpeg.exe")&&tool["identity"]!=rt["identity"]&&
            tool["relative_path"].as_str().and_then(|s|s.rsplit_once('/')).map(|(d,_)|d)==rt["relative_path"].as_str().and_then(|s|s.rsplit_once('/')).map(|(d,_)|d);
        let explicit=p["resource_reference"].as_str().is_some_and(|path|{
            if path=="."||!dirs::relative(path){return false}
            let path=path.to_ascii_lowercase();r["relative_path"].as_str().is_some_and(|rel|{
                let rel=rel.to_ascii_lowercase();rel==path||rel.strip_prefix(&path).is_some_and(|suffix|suffix.starts_with('/'))
            })
        });
        let status=match (p["status"].as_str(),p["reason"].as_str()){
            (Some("verified"),Some("ai_python_bundle_structure_v1"))=>bound&&resource&&
                (given==Some("explicit_model_argument")&&explicit||given==Some("local_tool_and_model_layout")&&tool_ok&&p["resource_reference"].is_null())&&
                [l,rt,app,r].iter().map(|v|v["identity"]["file_id"].as_str()).collect::<BTreeSet<_>>().len()==4,
            (Some("independent"),Some(crate::conda_base::REASON))=>path!="."&&!path.contains('/')&&
                l.is_null()&&rt.is_null()&&app.is_null()&&r.is_null()&&valid_conda(p,root),
            (Some("pending"),Some("ai_bundle_static_binding_unconfirmed"))=>l.is_null()&&rt.is_null()&&app.is_null()&&r.is_null(),
            (Some("pending"),Some("ai_bundle_resource_unconfirmed"))=>bound&&r.is_null(),
            _=>false
        };
        if !dirs::relative(path)||!paths.insert(path)||!ids.insert(id)||!dirs::local_id(&p["directory_identity"],root)||
            (path==".")!=(p["directory_identity"]==*root)||p["directory_stamp"]["identity"]!=p["directory_identity"]||
            !probe_ok||!status||p["launcher_text_retained"]!=false||p["resource_contents_read"]!=false||p["execution_verified"]!=false||
            !p["launcher_bytes_read"].as_u64().is_some_and(|n|n<=((pandian_scanner::shallow_ai_bundle::MAX_LAUNCHER_BYTES*pandian_scanner::shallow_ai_bundle::MAX_LAUNCHERS) as u64)&&(!bound||n>=l["size_bytes"].as_u64().unwrap_or(u64::MAX))){return Err(invalid_report())}
    }
    Ok(Some((instance.to_owned(),items.clone())))
}
pub(super) fn prepare(report:&Value,root:&Value)->R<Option<(String,Vec<Value>)>>{validated(report,root)}
pub(super) fn persist(tx:&Transaction<'_>,root:&Value,records:&Option<(String,Vec<Value>)>,key:&str,seen:&str,revision:i64)->R<(usize,usize)>{
    dirs::persist_family(tx,root,records,key,seen,revision,"bundle_collections")
}
pub(super) fn collect_basis(out:&mut dirs::Basis,key:&str,text:&str,report:&Value,root:&Value)->R<()>{
    let Some((instance,items))=validated(report,root)?else{return Ok(())};
    dirs::collect_family(out,key,text,root,instance,items)
}
pub(super) fn list(tx:&Transaction<'_>,basis:&dirs::Basis)->R<Vec<Value>>{
    let mut rows=dirs::list_family(tx,basis,"bundle_collections","bundle","bundle_evidence")?;
    for row in &mut rows{
        if row["bundle_evidence"]["proof"]["status"]=="independent"{row["category"]=Value::from("independent");}
    }
    Ok(rows)
}
/// Only the verified physical bundle's raw same-root name heuristics and
/// exclusively bound runtime helper paths are omitted from normal view.
pub(super) fn project(items:&mut Vec<Value>,bundles:Vec<Value>){
    items.retain(|row|{
        if !matches!(row["source_family"].as_str(),Some("project_names"|"software_names"))||
            row["group_evidence"]["automatic_installed_classification"]["category"]=="installed"||row.get("automatic_component_role").is_some(){return true;}
        !bundles.iter().any(|b|{
            if !matches!(b["category"].as_str(),Some("bundle"|"unclassified"|"independent"))||b["root_identity"]!=row["root_identity"]||
                !row["last_seen_revision"].as_i64().zip(b["last_seen_revision"].as_i64()).is_some_and(|(a,z)|a<=z){return false;}
            let p=&b["bundle_evidence"]["proof"];
            if b["relative_group_path"]==row["relative_group_path"]{
                let classification=&row["group_evidence"]["automatic_classification"];
                let prior=&classification["proof"]["directory_identity"];
                // Pending bundle evidence replaces only a same-path weak
                // unclassified clue, never a positively classified project.
                let rust=&row["group_evidence"]["automatic_rust_classification"];
                let rust_prior=&rust["proof"]["directory_identity"];
                let node=&row["group_evidence"]["automatic_node_classification"];
                let node_prior=&node["proof"]["directory_identity"];
                if b["category"]=="unclassified"&&(classification["category"]=="project"||rust["category"]=="project"||node["category"]=="project"){return false;}
                return (!prior.is_object()||*prior==p["directory_identity"])&&(!rust_prior.is_object()||*rust_prior==p["directory_identity"])&&(!node_prior.is_object()||*node_prior==p["directory_identity"]);
            }
            // Do not merge unknown descendants. Only a group whose entire
            // observed name evidence is the explicitly bound python/tool.
            if b["category"]!="bundle"||row["source_family"]!="software_names"||row["last_seen_revision"]!=b["last_seen_revision"]{return false}
            let Some(base)=b["relative_group_path"].as_str()else{return false};
            let owned:Vec<_>=[&p["runtime"],&p["supporting_tool"]].iter().filter_map(|v|v["relative_path"].as_str())
                .map(|path|if base=="."{path.to_owned()}else{format!("{base}/{path}")}).collect();
            let Some(members)=row["group_evidence"]["observed_members"].as_array()else{return false};
            !members.is_empty()&&members.iter().all(|m|m["evidence"].as_array().is_some_and(|ev|!ev.is_empty()&&ev.iter().all(|e|
                e["relative_path"].as_str().is_some_and(|path|owned.iter().any(|v|v==path)))))
        })
    });
    items.extend(bundles);
}

#[cfg(all(test,target_os="linux"))]
mod tests{
 use super::super::{connection,QualificationCatalog};
 use std::{fs,os::fd::AsRawFd,path::Path};
 fn scan(root:&Path)->crate::shallow_project_preview::TrustedShallowReport{
    let id=pandian_scanner::observe_item_identity(root).unwrap();
    let h=fs::File::open(root).unwrap();
    let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
    let mount=info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim();
    crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&format!("mount-{mount}"),&mut |_,_|{}).unwrap()
 }
 fn pe()->Vec<u8>{
    // Synthetic inert PE-shaped header, never executed or claimed installable.
    let mut x=vec![0u8;256];x[..2].copy_from_slice(b"MZ");x[60..64].copy_from_slice(&64u32.to_le_bytes());
    x[64..68].copy_from_slice(b"PE\0\0");x[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    x[70..72].copy_from_slice(&1u16.to_le_bytes());x[84..86].copy_from_slice(&112u16.to_le_bytes());
    x[88..90].copy_from_slice(&0x20bu16.to_le_bytes());x
 }
 fn layout(root:&Path,script:&str,with_resource:bool,tool:bool,real_runtime:bool){
    fs::create_dir_all(root.join("runtime")).unwrap();fs::create_dir(root.join("models")).unwrap();
    fs::write(root.join("start.bat"),script).unwrap();
    fs::write(root.join("runtime/python.exe"),if real_runtime{pe()}else{b"plain text".to_vec()}).unwrap();
    fs::write(root.join("webui.py"),b"APPLICATION_SOURCE_NOT_READ").unwrap();
    fs::write(root.join("package.json"),b"{}").unwrap();
    if tool{fs::write(root.join("runtime/ffmpeg.exe"),pe()).unwrap();}
    if with_resource{fs::write(root.join("models/weights.pth"),b"MODEL_PAYLOAD_NOT_READ").unwrap();}
 }
 #[test]fn s4a_projection_preserves_reliable_and_unbound_rows(){
    use serde_json::json;
    let root=json!({"volume_id":"v","file_id":"r"});
    let mut weak=json!({"source_family":"project_names","root_identity":root,"relative_group_path":"Bundle","last_seen_revision":4});
    let mut installed=weak.clone();installed["source_family"]=json!("software_names");
    installed["group_evidence"]=json!({"automatic_installed_classification":{"category":"installed"}});
    let mut project=weak.clone();project["group_evidence"]=json!({"automatic_classification":{"category":"project","proof":{"directory_identity":{"volume_id":"v","file_id":"other"}}}});
    let mut newer=weak.clone();newer["last_seen_revision"]=json!(5);
    let mut runtime=weak.clone();runtime["source_family"]=json!("software_names");runtime["relative_group_path"]=json!("Bundle/runtime");
    runtime["group_evidence"]=json!({"observed_members":[{"evidence":[{"relative_path":"Bundle/runtime/python.exe"},{"relative_path":"Bundle/runtime/ffmpeg.exe"}]}]});
    let mut unrelated=runtime.clone();unrelated["group_evidence"]["observed_members"][0]["evidence"].as_array_mut().unwrap().push(json!({"relative_path":"Bundle/runtime/other.exe"}));
    let bundle=json!({"source_family":"bundle_collections","category":"bundle","root_identity":root,"relative_group_path":"Bundle","last_seen_revision":4,
        "bundle_evidence":{"proof":{"directory_identity":{"volume_id":"v","file_id":"new"},"runtime":{"relative_path":"runtime/python.exe"},"supporting_tool":{"relative_path":"runtime/ffmpeg.exe"}}}});
    let mut rows=vec![weak.clone(),installed.clone(),project.clone(),newer.clone(),runtime.clone(),unrelated.clone()];
    super::project(&mut rows,vec![bundle.clone()]);
    assert_eq!(rows,vec![installed.clone(),project.clone(),newer,unrelated,bundle.clone()]);
    let mut pending=bundle;pending["category"]=json!("unclassified");
    weak["group_evidence"]=json!({"automatic_classification":{"category":"project","proof":{"directory_identity":{"volume_id":"v","file_id":"new"}}}});
    let mut rows=vec![weak.clone(),installed.clone(),project.clone(),runtime.clone()];super::project(&mut rows,vec![pending.clone()]);
    assert_eq!(rows,vec![weak,installed,project,runtime,pending]);
 }
 #[test]fn s4a_real_static_bundle_candidates_persist_reopen_and_keep_vault(){
    let temp=tempfile::tempdir().unwrap();let root=temp.path().join("root");let data=temp.path().join("catalog");
    fs::create_dir(&root).unwrap();fs::create_dir(&data).unwrap();
    layout(&root.join("Bound"),r#""%~dp0runtime\python.exe" "%~dp0webui.py" --model-dir "%~dp0models""#,true,false,true);
    layout(&root.join("ToolLayout"),r"runtime\python.exe webui.py",true,true,true);
    layout(&root.join("NoResource"),r"runtime\python.exe webui.py",false,false,true);
    layout(&root.join("External"),r"C:\External\python.exe webui.py --model-dir models",true,true,true);
    layout(&root.join("FakeRuntime"),r"runtime\python.exe webui.py --model-dir models",true,false,false);
    layout(&root.join("WrongModelPath"),r"runtime\python.exe webui.py --model-dir elsewhere",true,false,true);
    layout(&root.join("Complex"),r"runtime\python.exe webui.py --model-dir models & calc",true,true,true);
    fs::create_dir_all(root.join("Green/runtime")).unwrap();
    fs::write(root.join("Green/start.bat"),b"MyApp.exe").unwrap();fs::write(root.join("Green/MyApp.exe"),pe()).unwrap();fs::write(root.join("Green/runtime/java.exe"),pe()).unwrap();
    fs::create_dir_all(root.join("Source/.venv")).unwrap();
    fs::write(root.join("Source/run.bat"),b".venv\\python.exe app.py").unwrap();fs::write(root.join("Source/.venv/python.exe"),pe()).unwrap();fs::write(root.join("Source/app.py"),b"ordinary source").unwrap();
    fs::create_dir_all(root.join("ReadmeOnly")).unwrap();fs::write(root.join("ReadmeOnly/README.md"),b"AI bundle").unwrap();
    fs::create_dir_all(root.join("Vault/.obsidian")).unwrap();fs::write(root.join("Vault/.obsidian/app.json"),b"fixture").unwrap();fs::write(root.join("Vault/note.md"),b"note").unwrap();
    layout(&root.join("a/b/c/d/Deep"),r"runtime\python.exe webui.py --model-dir models",true,false,true);
    // A linked interpreter never becomes a candidate runtime witness.
    fs::create_dir_all(root.join("Link/runtime")).unwrap();
    std::os::unix::fs::symlink(root.join("Bound/runtime/python.exe"),root.join("Link/runtime/python.exe")).unwrap();
    fs::write(root.join("Link/start.bat"),b"runtime\\python.exe webui.py").unwrap();fs::write(root.join("Link/webui.py"),b"source").unwrap();
    crate::initialize(&data).unwrap();
    let c=connection(&data,true).unwrap();
    c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('manual','manual','Manual','app','keep me','now','now')",[]).unwrap();drop(c);
    let observed=scan(&root);let bundles=&observed.as_json()["bundle_collections"];let items=bundles["items"].as_array().unwrap();
    assert_eq!(items.len(),7,"{bundles}");
    for (path,binding) in [("Bound","explicit_model_argument"),("ToolLayout","local_tool_and_model_layout")]{
        assert!(items.iter().any(|i|i["relative_root"]==path&&i["proof"]["status"]=="verified"&&i["proof"]["resource_binding"]==binding),"{bundles}");
    }
    for p in ["NoResource","External","FakeRuntime","WrongModelPath","Complex"]{
        assert!(items.iter().any(|i|i["relative_root"]==p&&i["proof"]["status"]=="pending"),"{bundles}");
    }
    assert!(items.iter().all(|i|i["proof"]["execution_verified"]==false&&i["proof"]["resource_contents_read"]==false&&i["proof"]["launcher_text_retained"]==false));
    assert!(!bundles.to_string().contains("APPLICATION_SOURCE_NOT_READ"));assert!(!bundles.to_string().contains("MODEL_PAYLOAD_NOT_READ"));
    let cat=QualificationCatalog::open(&data).unwrap();let saved=cat.save(&observed).unwrap();assert_eq!(saved["inserted"],saved["candidates_observed"]);
    let normal=cat.list_normal_roles().unwrap();let rows=normal["items"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|i|i["category"]=="bundle").count(),2);
    assert_eq!(rows.iter().filter(|i|i["source_family"]=="bundle_collections"&&i["category"]=="unclassified").count(),5);
    for path in ["NoResource","External","FakeRuntime","WrongModelPath","Complex","Bound","ToolLayout"]{
        assert_eq!(rows.iter().filter(|i|i["relative_group_path"]==path).count(),1,"same root: {path}");
    }
    assert!(rows.iter().any(|i|i["source_family"]=="resource_collections"&&i["relative_group_path"]=="Vault"&&i["category"]=="resource"));
    assert!(!rows.iter().any(|i|i["source_family"]=="project_names"&&i["relative_group_path"]=="Bound"));
    assert!(cat.list().unwrap()["items"].as_array().unwrap().iter().any(|i|i["source_family"]=="project_names"&&i["relative_group_path"]=="Bound"));
    let ids:std::collections::BTreeSet<_>=rows.iter().filter(|r|r["source_family"]=="bundle_collections").map(|r|r["provisional_id"].to_string()).collect();
    drop(cat);let cat=QualificationCatalog::open(&data).unwrap();assert_eq!(cat.list_normal_roles().unwrap(),normal);
    assert_eq!(cat.save(&scan(&root)).unwrap()["inserted"],0);
    let repeat=cat.list_normal_roles().unwrap();
    assert_eq!(repeat["items"].as_array().unwrap().iter().filter(|r|r["source_family"]=="bundle_collections").map(|r|r["provisional_id"].to_string()).collect::<std::collections::BTreeSet<_>>(),ids);
    let c=connection(&data,false).unwrap();
    assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='manual'",[],|r|r.get::<_,String>(0)).unwrap(),"keep me");
    assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
    assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),11);
    println!("S4A_NORMAL_LIST={repeat}");
 }
}

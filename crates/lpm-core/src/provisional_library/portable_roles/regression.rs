#[cfg(target_os="linux")]
#[test]
fn r07_ordinary_source_projection_reopens_real_sqlite_without_auto_launch(){
    use super::*;
    use crate::{provisional_library::QualificationCatalog,shallow_project_preview::observe_expected_root_with_archives};
    use std::{fs,os::fd::AsRawFd};
    // The minimal header has no actual program; no fixture is ever executed.
    fn pe()->Vec<u8>{
        let mut b=vec![0u8;512];b[..2].copy_from_slice(b"MZ");b[60..64].copy_from_slice(&64u32.to_le_bytes());
        b[64..68].copy_from_slice(b"PE\0\0");b[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        b[70..72].copy_from_slice(&1u16.to_le_bytes());b[84..86].copy_from_slice(&112u16.to_le_bytes());
        b[86..88].copy_from_slice(&0x22u16.to_le_bytes());b[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        b[156..158].copy_from_slice(&2u16.to_le_bytes());b
    }
    fn write(root:&Path,dir:&str,exe:&str,doc:&str){
        let p=root.join(dir);fs::create_dir_all(&p).unwrap();if !exe.is_empty(){fs::write(p.join(exe),pe()).unwrap();}
        fs::write(p.join("README.md"),doc).unwrap();
    }
    fn one<'a>(list:&'a Value,path:&str)->&'a Value{
        let rows=list["items"].as_array().unwrap().iter().filter(|x|x["relative_group_path"]==path).collect::<Vec<_>>();
        assert_eq!(rows.len(),1,"single group {path}: {rows:?}");rows[0]
    }
    let tmp=tempfile::tempdir().unwrap();let root=tmp.path().join("tree");let db=tmp.path().join("db");
    fs::create_dir(&root).unwrap();fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
    let original="PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。";
    write(&root,"PhotoKit","PhotoKit.exe",original);
    write(&root,"星图 非凡版","星图 非凡版.exe","星图 非凡版 官方便携版，解压并启动 星图 非凡版.exe。勿使用第三方整合包。");
    write(&root,"English","Main.exe","Official portable edition distributed directly by the publisher; unzip and run Main.exe.");
    write(&root,"NewHoldout","North Edit.exe","North Edit 官方便携版, 解压后启动 North Edit.exe。");
    write(&root,"Empty","Empty.exe","Empty 官方便携版，解压后直接运行 Empty.exe。");
    fs::write(root.join("Empty/Empty.exe"),[]).unwrap();
    for (dir,n,doc) in [
        ("Plain","App.exe","Version information."),
        ("NonOfficial","PhotoKit 非.exe","PhotoKit 非官方便携版，解压后直接运行 PhotoKit 非.exe。"),
        ("NonOfficialSimple","PhotoKit.exe","PhotoKit 非官方便携版，解压后直接运行 PhotoKit.exe。"),
        ("NonOfficialSpaced","PhotoKit 非.exe","PhotoKit 非 官方便携版，解压后直接运行 PhotoKit 非.exe。"),
        ("NoEntryMatch","Other.exe","PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。"),
        ("WarningOnly","PhotoKit.exe","请勿下载第三方整合包。"),
        ("Example","PhotoKit.exe","示例：PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。"),
        ("Conflicted","PhotoKit.exe","PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。第三方整合包。"),
        ("ThirdParty","PhotoKit.exe","Third-party repack by Some Studio; run start.cmd."),
        ("SideConflict","PhotoKit.exe",original),
    ]{write(&root,dir,n,doc)}
    write(&root,"TooLong","PhotoKit.exe",&format!("{original}{}","字".repeat(8192)));
    fs::write(root.join("ThirdParty/start.cmd"),"REM inert").unwrap();
    fs::write(root.join("SideConflict/README.more.md"),"Third-party repack by Some Studio; run start.cmd.").unwrap();
    // The existing source-manifest path is exercised on the very same observation.
    write(&root,"Source","Source.exe","Source 官方便携版，解压后直接运行 Source.exe。");
    fs::write(root.join("Source/package.json"),r#"{"name":"ordinary-source","private":true,"scripts":{"start":"node src/index.js"}}"#).unwrap();
    fs::create_dir(root.join("Source/src")).unwrap();
    fs::write(root.join("Source/src/index.js"),"// inert").unwrap();
    for (name,manifest,src,text) in [
        ("NodeProject",r#"{"name":"ordinary-source","private":true,"scripts":{"start":"node src/index.js"}}"#,"src/index.js","// inert"),
        ("RustProject","[package]\nname='rust_fixture'\nversion='0.1.0'","src/lib.rs","pub fn demo(){}"),
    ]{
        let dir=root.join(name);let file=dir.join(src);fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(dir.join(if name=="NodeProject"{"package.json"}else{"Cargo.toml"}),manifest).unwrap();fs::write(file,text).unwrap();
    }
    let python=root.join("PythonProject");fs::create_dir_all(python.join(".git")).unwrap();
    fs::write(python.join(".git/HEAD"),b"ref: refs/heads/main\n").unwrap();
    fs::write(python.join("requirements.txt"),b"fastapi==0.1\nuvicorn>=0.2").unwrap();fs::write(python.join("README.md"),b"fixture").unwrap();
    fs::write(python.join("web.py"),b"import fastapi\ndef index():\n    return 1\n").unwrap();
    let bundle=root.join("KnownBundle");fs::create_dir_all(bundle.join("runtime")).unwrap();fs::create_dir_all(bundle.join("models")).unwrap();
    fs::write(bundle.join("runtime/python.exe"),pe()).unwrap();fs::write(bundle.join("webui.py"),b"APPLICATION_SOURCE_NOT_READ").unwrap();
    fs::write(bundle.join("models/weights.pth"),b"MODEL_PAYLOAD_NOT_READ").unwrap();
    fs::write(bundle.join("start.bat"),r#""%~dp0runtime\python.exe" "%~dp0webui.py" --model-dir "%~dp0models""#).unwrap();
    fs::write(bundle.join("package.json"),b"{}").unwrap();
    let root_id=pandian_scanner::observe_item_identity(&root).unwrap();
    let exe=root.join("PhotoKit/PhotoKit.exe");
    let exe_id=pandian_scanner::observe_item_identity(&exe).unwrap();
    let dir_id=pandian_scanner::observe_item_identity(&root.join("PhotoKit")).unwrap();
    let handle=fs::File::open(&root).unwrap();
    let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",handle.as_raw_fd())).unwrap();
    let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
    let scan=||{
        let mut report=observe_expected_root_with_archives(&root,&root_id,&instance,&mut |_,_|{}).unwrap();
        // Same platform-independent functions used by the production ordinary
        // path; no registry or Windows lease is simulated.
        report.classify_python_stoppable(&root,Some(&instance),None).unwrap();
        report.classify_rust_stoppable(&root,&instance,None).unwrap();
        report.classify_node_stoppable(&root,&instance,None).unwrap();
        let before=std::time::Instant::now();
        report.classify_portable_stoppable(&root,&instance,None).unwrap();
        println!("r07 actual read/parse/classify elapsed_ms={}",before.elapsed().as_millis());
        assert!(report.as_json()["inventory"]["scope_complete"]==true);
        report
    };
    let mut photo_id=None;
    for stage in 1..=5{
        if stage==2{fs::write(root.join("PhotoKit/start.cmd"),"PhotoKit.exe --portable").unwrap();}
        if stage==3{fs::write(root.join("PhotoKit/README.md"),format!("{original}\n请勿下载第三方整合包。")).unwrap();}
        if stage==4{fs::write(root.join("PhotoKit/README.md"),format!("{original}{}","字".repeat(8192))).unwrap();}
        if stage==5{fs::write(root.join("PhotoKit/README.md"),"Version information.").unwrap();}
        let report=scan();let catalog=QualificationCatalog::open(&db).unwrap();
        let receipt=catalog.save(&report).unwrap();assert_eq!(receipt["formal_assets_registered"],0);
        let list=catalog.list_normal_roles().unwrap();let row=one(&list,"PhotoKit");
        assert_eq!(row["category"],"unclassified");
        let role=row.get("automatic_portable_role");
        if stage<4{
            let role=role.expect("native portable source in ordinary projection");
            assert_eq!(role["delivery_form"],"portable");assert_eq!(role["category"],"independent");
            assert_eq!(role["entry_basename"],"PhotoKit.exe");assert_eq!(role["publisher_authenticated"],false);
            let proof=&row["group_evidence"]["automatic_portable_classification"]["proof"];
            assert_eq!(proof["directory_identity"],dir_id);assert_eq!(proof["entry"]["stamp"]["identity"],exe_id);
            assert_eq!(proof["documents"][0]["sha256"],digest(&fs::read(root.join("PhotoKit/README.md")).unwrap()));
            assert_eq!(role["basis_report_digest"],receipt["report_digest"]);
            assert!(row.get("automatic_independent_role").is_none());
            assert!(row["launch_choices"].as_array().is_none_or(|a|a.is_empty()));
        }else if stage==4{
            let previous=role.expect("oversize evidence not rechecked; retain historical source");
            assert_eq!(previous["historical"],true);
            assert_ne!(previous["basis_report_digest"],receipt["report_digest"]);
            assert_eq!(row["group_evidence"]["portable_observation"],"unavailable");
        }else{assert!(role.is_none(),"covered removal must withdraw the prior automatic source receipt");
            assert_eq!(row["group_evidence"]["portable_observation"],"not_confirmed");}
        let id=row["provisional_id"].as_str().unwrap().to_owned();
        assert_eq!(*photo_id.get_or_insert(id.clone()),id);
        for path in ["星图 非凡版","English","NewHoldout"]{assert!(one(&list,path)["automatic_portable_role"].is_object(),"{path}");}
        for path in ["Plain","Empty","NonOfficial","NonOfficialSimple","NonOfficialSpaced","NoEntryMatch","WarningOnly","Example","Conflicted","ThirdParty","SideConflict","TooLong","Source"]{
            assert!(one(&list,path).get("automatic_portable_role").is_none(),"must not promote {path}");
        }
        assert!(one(&list,"NodeProject")["automatic_node_role"].is_object(),"existing Node classification retained");
        assert!(one(&list,"RustProject")["automatic_rust_role"].is_object(),"existing Rust classification retained");
        assert_eq!(one(&list,"PythonProject")["group_evidence"]["automatic_classification"]["category"],"project","existing Python classification retained");
        assert_eq!(one(&list,"KnownBundle")["source_family"],"bundle_collections");assert_eq!(one(&list,"KnownBundle")["category"],"bundle");
        assert_eq!(pandian_scanner::observe_item_identity(&exe).unwrap(),exe_id);
        if stage==1{
            let id=one(&list,"NewHoldout")["provisional_id"].as_str().unwrap();
            catalog.change_candidate_category(id,"resource",list["global_revision"].as_i64().unwrap()).unwrap();
            let current=catalog.list_normal_roles().unwrap();
            catalog.set_candidate_ignored(id,true,current["global_revision"].as_i64().unwrap()).unwrap();
        }
        if stage>1{let h=one(&list,"NewHoldout");assert_eq!(h["manual_category"],"resource");assert_eq!(h["manual_ignored"],true);}
        let expected=catalog.list_normal_roles().unwrap();
        if let Some(out)=std::env::var_os("PANDIAN_R07_ORDINARY_TEST_RECEIPTS"){
            let out=std::path::PathBuf::from(out);assert!(out.is_dir());
            fs::write(out.join(format!("stage-{stage}-list.json")),expected.to_string()).unwrap();
            fs::write(out.join(format!("stage-{stage}-report.json")),report.as_json().to_string()).unwrap();
        }
        drop(catalog);
        let reopened=QualificationCatalog::open(&db).unwrap();assert_eq!(reopened.list_normal_roles().unwrap(),expected);
        // Captured in the raw test log; no user files or database contents.
        println!("r07 stage={stage} receipt={} id={id} portable={} same_identity=true reopened=true windows_registry_verified=false platform_linux=true negative_controls=13 formal_assets=0",receipt["report_digest"],role.is_some());
    }
}

#[cfg(target_os="linux")]
#[test]
fn r07_overlap_real_parent_and_selected_folder(){
    use super::*;
    use crate::{provisional_library::QualificationCatalog,shallow_project_preview::observe_expected_root_with_archives};
    use std::{fs,os::fd::AsRawFd};
    let tmp=tempfile::tempdir().unwrap(); let parent=tmp.path().join("tree");
    let selected=parent.join("Programs");let photo=selected.join("PhotoKit");
    fs::create_dir_all(&photo).unwrap();let exe=photo.join("PhotoKit.exe");
    let mut b=vec![0u8;512];b[..2].copy_from_slice(b"MZ");b[60..64].copy_from_slice(&64u32.to_le_bytes());
    b[64..68].copy_from_slice(b"PE\0\0"); for (n,v) in [(68,0x8664u16),(70,1),(84,112),(86,0x22),(88,0x20b),(156,2)]{b[n..n+2].copy_from_slice(&v.to_le_bytes());}
    fs::write(&exe,b).unwrap();
    let original="PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。";
    let exe_id=pandian_scanner::observe_item_identity(&exe).unwrap();
    let dir_id=pandian_scanner::observe_item_identity(&photo).unwrap();
    let h=fs::File::open(&parent).unwrap();
    let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
    let instance=format!("mount-{}",info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
    let observe=|r:&Path|{
        let id=pandian_scanner::observe_item_identity(r).unwrap();
        let mut report=observe_expected_root_with_archives(r,&id,&instance,&mut |_,_|{}).unwrap();
        report.classify_portable_stoppable(r,&instance,None).unwrap();
        report
    };
    let by_path=|r:&Value|{
        r["items"].as_array().unwrap().iter().filter(|x|matches!(x["relative_group_path"].as_str(),Some("PhotoKit"|"Programs/PhotoKit"))).cloned().collect::<Vec<_>>()
    };
    let effective=|r:&Value|r["automatic_portable_role"].is_object()||r["portable_scope_source"]["automatic_portable_role"].is_object();
    for (scenario,first,next,expected) in [
        ("new-positive","Version information.",original,true),
        ("new-negative",original,"Version information.",false),
        ("manual-preserved","Version information.",original,true),
    ]{
        let db=tmp.path().join(scenario);fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
        let catalog=QualificationCatalog::open(&db).unwrap();
        fs::write(photo.join("README.md"),first).unwrap();catalog.save(&observe(&parent)).unwrap();
        let initial=catalog.list_normal_roles().unwrap();
        let id=by_path(&initial)[0]["provisional_id"].as_str().unwrap().to_owned();
        if scenario=="manual-preserved"{
            catalog.change_candidate_category(&id,"resource",initial["global_revision"].as_i64().unwrap()).unwrap();
            let current=catalog.list_normal_roles().unwrap();
            catalog.set_candidate_ignored(&id,true,current["global_revision"].as_i64().unwrap()).unwrap();
        }
        let steps=[
            ("selected", &selected, next.to_owned(), expected, false),
            ("selected-unavailable",&selected,format!("{original}{}","字".repeat(8192)),expected,expected),
            ("parent-positive",&parent,original.into(),true,false),
            ("selected-negative",&selected,"Version information.".into(),false,false),
            ("selected-no-recheck",&selected,format!("{original}{}","字".repeat(8192)),false,false),
            ("parent-positive-again",&parent,original.into(),true,false),
            ("selected-positive",&selected,original.into(),true,false),
        ];
        for (stage,scope,doc,expected,historical) in steps{
            fs::write(photo.join("README.md"),doc).unwrap();let receipt=catalog.save(&observe(scope)).unwrap();assert_eq!(receipt["formal_assets_registered"],0);
            let after=catalog.list_normal_roles().unwrap();let rows=by_path(&after);
            let all=catalog.list().unwrap();let raw=by_path(&all);
            assert_eq!(raw.len(),2,"two durable observations of one physical directory");
            assert_eq!(rows.len(),1,"one visible representative");
            assert_eq!(rows[0]["provisional_id"],id,"the original visible ID remains stable");
            assert_eq!(pandian_scanner::observe_item_identity(&exe).unwrap(),exe_id);assert_eq!(pandian_scanner::observe_item_identity(&photo).unwrap(),dir_id);
            assert_eq!(effective(&rows[0]),expected,"{scenario}/{stage}: {}", rows[0]);
            if expected{
                let h=rows[0]["portable_scope_historical"]==true||rows[0]["automatic_portable_role"]["historical"]==true;
                assert_eq!(h,historical,"{scenario}/{stage}");
                let role=if rows[0]["portable_scope_source"].is_object(){&rows[0]["portable_scope_source"]["automatic_portable_role"]}else{&rows[0]["automatic_portable_role"]};
                if historical{assert_ne!(role["basis_report_digest"],receipt["report_digest"]);}
                else{assert_eq!(role["basis_report_digest"],receipt["report_digest"]);}
            }
            if scenario=="manual-preserved"{assert_eq!(rows[0]["manual_category"],"resource");assert_eq!(rows[0]["manual_ignored"],true);}
            else{assert!(rows[0]["manual_category"].is_null());}
            assert!(rows[0].get("automatic_independent_role").is_none());
            assert!(rows[0]["launch_choices"].as_array().is_none_or(|a|a.is_empty()));
            println!("overlap {scenario}/{stage}: expected {expected} actual={} historical={historical} primary_id={} other_scopes={} native_windows=false",
             effective(&rows[0]),rows[0]["provisional_id"],rows[0]["other_scope_observations"].as_array().map_or(0,Vec::len));
            if let Some(out)=std::env::var_os("PANDIAN_R07_OVERLAP_RECEIPTS"){
                let out=std::path::PathBuf::from(out);assert!(out.is_dir());
                fs::write(out.join(format!("{scenario}-{stage}.json")),json!({"initial":initial,"after":after,"durable":all,"exe_identity":exe_id,"directory_identity":dir_id,"expected":expected,"historical":historical}).to_string()).unwrap();
            }
        }
        let prior=catalog.list_normal_roles().unwrap();drop(catalog);assert_eq!(QualificationCatalog::open(&db).unwrap().list_normal_roles().unwrap(),prior);
    }
    // Exercise precedence with an explicitly synthetic installation snapshot
    // bound to the real directory identity. This is not a native registry test.
    let db=tmp.path().join("install-priority");fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
    let catalog=QualificationCatalog::open(&db).unwrap();
    fs::write(photo.join("README.md"),original).unwrap();catalog.save(&observe(&parent)).unwrap();
    let id=pandian_scanner::observe_item_identity(&selected).unwrap();
    let mut installed=observe_expected_root_with_archives(&selected,&id,&instance,&mut |_,_|{}).unwrap();
    let mut directory=dir_id.clone();directory["volume_instance"]=json!(instance);
    installed.attach_installed_classification(json!({"policy":crate::provisional_library::INSTALLED_POLICY,
        "root_volume_instance":instance,"registry_complete":true,"registry_fields_complete":true,"registry_counts":{},"scope_counts":{},
        "groups":[{"relative_root":"PhotoKit","category":"installed","reason":crate::provisional_library::INSTALLED_VERIFIED,
            "proof":{"directory_identity":directory,"display_name":"PhotoKit Synthetic","publisher":"Synthetic fixture",
              "version":"1.0","registration_digests":["1".repeat(64)]}}]}));
    installed.classify_portable_stoppable(&selected,&instance,None).unwrap();
    assert_eq!(installed.as_json()["automatic_portable_classification"]["groups"],json!([]));
    catalog.save(&installed).unwrap();
    let list=catalog.list_normal_roles().unwrap();let rows=by_path(&list);
    assert_eq!(rows.len(),1);assert!(!effective(&rows[0]));
    assert_eq!(rows[0]["group_evidence"]["automatic_installed_classification"]["category"],"installed");
    println!("overlap install-priority: synthetic registration bound to real fixture identity wins; native_windows_registry=false");
    if let Some(out)=std::env::var_os("PANDIAN_R07_OVERLAP_RECEIPTS"){
        fs::write(std::path::PathBuf::from(out).join("install-priority.json"),list.to_string()).unwrap();
    }
}

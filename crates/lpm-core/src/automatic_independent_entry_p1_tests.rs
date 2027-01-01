//! P1: anonymized upstream MSI-shaped reconstruction, not current user data.
//! Real shallow directory walk, grouping, PE checks and SQLite; only native
//! registry observations and App Paths are injected on Linux.
use super::*;
use crate::{connection,provisional_library::QualificationCatalog};
use lpm_os_win::{InstallationObservation,InstallationSnapshot,ProductRegistration};
use pandian_m1_scopes::{Directory,Identity};
use std::{collections::BTreeMap,fs,os::fd::AsRawFd};

fn inert_pe()->Vec<u8>{
    let mut b=vec![0u8;512];b[..2].copy_from_slice(b"MZ");b[60..64].copy_from_slice(&64u32.to_le_bytes());
    b[64..68].copy_from_slice(b"PE\0\0");b[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    b[70..72].copy_from_slice(&1u16.to_le_bytes());b[84..86].copy_from_slice(&112u16.to_le_bytes());
    b[86..88].copy_from_slice(&0x22u16.to_le_bytes());b[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
    b[156..158].copy_from_slice(&2u16.to_le_bytes());b
}
#[test]
fn p1_named_location_and_explicit_app_paths_recognize_one_main_program_and_preserve_other_groups(){
    let d=tempfile::tempdir().unwrap();let root=d.path().join("root");let data=d.path().join("catalog");
    for relative in [
        "Example Basic/example.exe","Example Basic/update.exe","Example Basic/runtime/java.exe",
        "Example Basic/runtime/bin/java.exe","Example Basic/runtime/bin/javaw.exe","Example Basic/runtime/bin/keytool.exe",
        "Cloned/example.exe", "Java/java.exe",
        "NoPaths Basic/nopaths.exe",
        "OldPolicy Basic/oldpolicy.exe",
        "Unrelated Basic/stranger.exe",
        "Ambiguous Basic/ambiguous.exe","Ambiguous Basic/ambiguous-basic.exe",
        "OnlyHelper Basic/update.exe",
        "Other/app.exe",
    ]{
        let p=root.join(relative);fs::create_dir_all(p.parent().unwrap()).unwrap();fs::write(p,inert_pe()).unwrap();
    }
    fs::create_dir(&data).unwrap();crate::initialize(&data).unwrap();
    let before_schema=connection(&data,false).unwrap().query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap();
    let physical=pandian_scanner::observe_item_identity(&root).unwrap();
    let handle=fs::File::open(&root).unwrap();let fd=fs::read_to_string(format!("/proc/self/fdinfo/{}",handle.as_raw_fd())).unwrap();
    let instance=format!("mount-{}",fd.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim());
    let scope=Directory{path:"F:\\".into(),identity:Identity{
        volume_id:physical["volume_id"].as_str().unwrap().into(),
        file_id:physical["file_id"].as_str().unwrap().into(),
        volume_instance:Some(instance.clone()),
    }};
    let registered=["Example Basic","Java","NoPaths Basic","OldPolicy Basic","Unrelated Basic","Ambiguous Basic","OnlyHelper Basic"];
    let mut positions=BTreeMap::new();let mut snap=InstallationSnapshot{complete:true,..Default::default()};
    for (i,name) in registered.iter().enumerate(){
        let dest=Directory{path:format!("F:\\{name}"),identity:Identity{
            file_id:pandian_scanner::observe_item_identity(&root.join(name)).unwrap()["file_id"].as_str().unwrap().into(),
            ..scope.identity.clone()
        }};
        let digest=format!("{i:064x}");
        if !matches!(*name,"Java"|"OldPolicy Basic"){snap.named_location_digests.insert(digest.clone());}
        positions.insert(dest.path.clone(),vec![scope.clone(),dest.clone()]);
        snap.observations.push(InstallationObservation{location:dest.path,product:Some(ProductRegistration{
            key_digest:digest,display_name:(*name).into(),publisher:"Example Publisher".into(),version:"5.4.5".into()
        })});
    }
    let lease=|path:&str|positions.get(path).cloned();
    let scan=|snapshot:&InstallationSnapshot|{
        let pinned=crate::automatic_installed_classification::pin(snapshot,&scope,|p|lease(p).map(|c|(c,())));
        let mut witnessed=BTreeMap::new();
        let mut r=crate::shallow_project_preview::observe_expected_root_with_archives(&root,&physical,&instance,&mut|rel,id|{
            if pinned.wants(rel){witnessed.insert(rel.to_owned(),id.clone());}
        }).unwrap();
        r.classify_python_projects(&root,None);
        let mut installed=pinned.classify(r.as_json(),&witnessed,lease);
        let group=|p:&str|installed["groups"].as_array().unwrap().iter().find(|r|r["relative_root"]==p).unwrap().clone();
        assert_eq!(group("Example Basic")["reason"],if snapshot.observations.is_empty(){"no_exact_position"}else{crate::provisional_library::INSTALLED_VERIFIED});
        classify_with(&root,&instance,r.as_json(),&mut installed,|_,path,entry|{
            if path=="NoPaths Basic"{return None}
            assert_eq!(entry["file_identity"]["volume_id"],physical["volume_id"]);
            Some(json!({"policy":"literal_app_paths_four_views_v1","exact_target":true,"physical_match":true,
                "scope_conflict":false,"user_sources":0,"machine_sources":1}))
        });
        r.attach_installed_classification(installed);r
    };
    let old=scan(&InstallationSnapshot{complete:true,..Default::default()});
    let cat=QualificationCatalog::open(&data).unwrap();cat.save(&old).unwrap();
    let first=cat.list_normal_roles().unwrap();
    let find=|v:&Value,path:&str|v["items"].as_array().unwrap().iter().find(|r|r["relative_group_path"]==path).unwrap().clone();
    let original=find(&first,"Example Basic");
    let stable=original["provisional_id"].clone();assert!(original.get("automatic_independent_role").is_none());
    let other=find(&first,"Other");
    let rev=first["global_revision"].as_i64().unwrap();
    cat.change_candidate_category(other["provisional_id"].as_str().unwrap(),"resource",rev).unwrap();
    let fixed=scan(&snap);
    let actual_group=fixed.as_json()["software_groups"]["groups"].as_array().unwrap().iter()
        .find(|g|g["relative_root"]=="Example Basic").unwrap();
    assert!(actual_group["members"].as_array().unwrap().iter().any(|m|m["relative_root"]=="Example Basic/runtime"),
        "one private runtime directory must actually have been observed and grouped");
    let receipt=cat.save(&fixed).unwrap();
    assert_eq!(receipt["inserted"],0);
    let now=cat.list_normal_roles().unwrap();
    let row=find(&now,"Example Basic");
    assert_eq!(row["provisional_id"],stable);
    assert_eq!(row["automatic_independent_role"]["entry_basename"],"example.exe",
        "MSI product position and exact physically observed App Paths ought to resolve main entry without pretending edition-suffixed names match literally");
    assert_eq!(row["group_evidence"]["automatic_installed_classification"]["proof"]["registration_sources"][0]["position_source"],
        "named_msi_product_key_path_version");
    assert_eq!(now["items"].as_array().unwrap().iter().filter(|r|r["relative_group_path"]=="Example Basic").count(),1);
    assert_eq!(find(&now,"Java")["automatic_independent_role"]["entry_basename"],"java.exe");
    for negative in ["Cloned","NoPaths Basic","OldPolicy Basic","Unrelated Basic","Ambiguous Basic"]{
        assert!(find(&now,negative).get("automatic_independent_role").is_none(),"should not promote {negative}");
    }
    assert!(!now["items"].as_array().unwrap().iter().any(|r|
        r["relative_group_path"].as_str().is_some_and(|p|p.starts_with("Example Basic/"))),
        "observed private runtime belongs to the main group, not a second visible row");
    assert!(!now["items"].as_array().unwrap().iter().any(|r|r["relative_group_path"]=="OnlyHelper Basic"&&r.get("automatic_independent_role").is_some()));
    assert_eq!(find(&now,"Other")["manual_category"],"resource");
    drop(cat);let cat=QualificationCatalog::open(&data).unwrap();
    assert_eq!(find(&cat.list_normal_roles().unwrap(),"Example Basic")["provisional_id"],stable);
    assert_eq!(cat.save(&scan(&snap)).unwrap()["inserted"],0);
    assert_eq!(find(&cat.list_normal_roles().unwrap(),"Other")["manual_category"],"resource");
    let c=connection(&data,false).unwrap();
    assert_eq!(c.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
    assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),before_schema);
    println!("P1_NAMED_LOCATION_RECONSTRUCTION: old no_exact_position; reopened one stable main; explicit independent Java; no automatic promotion of missing App Paths/path copy/alias ambiguity; manual category persisted");
}

use super::super::{read_report, QualificationCatalog};
use std::{fs, io::Write, os::fd::AsRawFd, path::Path};
const GGUF: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf"));
const MSI: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../lpm-scanner/src/shallow_msi_format/fixture/basic.msi"));

fn report(root:&Path)->crate::shallow_project_preview::TrustedShallowReport {
    let identity=pandian_scanner::observe_item_identity(root).unwrap();
    let h=fs::File::open(root).unwrap();
    let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",h.as_raw_fd())).unwrap();
    let mount=info.lines().find_map(|l|l.strip_prefix("mnt_id:")).unwrap().trim();
    crate::shallow_project_preview::observe_expected_root_with_archives(root,&identity,&format!("mount-{mount}"),&mut |_,_|{}).unwrap()
}
fn make(header:&str,payload:usize)->Vec<u8>{
    let mut file=(header.len() as u64).to_le_bytes().to_vec();
    file.extend(header.as_bytes());
    file.resize(file.len()+payload,0x72);
    file
}
fn row<'a>(view:&'a serde_json::Value,path:&str)->&'a serde_json::Value{
    view["items"].as_array().unwrap().iter().find(|r|r["relative_file_path"]==path).unwrap()
}
#[test]
fn s2b_safetensors_normal_catalog_keeps_old_gguf_archives_and_pending_after_reopen(){
    let tmp=tempfile::tempdir().unwrap();
    let root=tmp.path().join("scope");
    let data=tmp.path().join("catalog");
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(root.join("a/b/c/d")).unwrap();
    fs::write(root.join("old.gguf"),GGUF).unwrap();
    fs::write(root.join("old.msi"),MSI).unwrap();
    fs::write(root.join("old.zip"),[b"PK\x05\x06".as_slice(),&[0;18]].concat()).unwrap();
    crate::initialize(&data).unwrap();
    let cat=QualificationCatalog::open(&data).unwrap();
    let old_report=report(&root);
    assert_eq!(old_report.as_json()["model_files"]["policy"],"shallow_gguf_model_v1");
    let old_save=cat.save(&old_report).unwrap();
    let old=cat.list_normal_roles().unwrap();
    let valid=make(r#"{"__metadata__":{"format":"pt"},"later":{"dtype":"BF16","shape":[2],"data_offsets":[4,8]},"empty":{"dtype":"U8","shape":[0],"data_offsets":[4,4]},"scalar":{"dtype":"F32","shape":[],"data_offsets":[0,4]}}"#,8);
    fs::write(root.join("a/b/c/Real.SAFETENSORS"),&valid).unwrap();
    fs::hard_link(root.join("a/b/c/Real.SAFETENSORS"),root.join("valid-alias.safetensors")).unwrap();
    fs::write(root.join("a/b/c/d/TooDeep.safetensors"),&valid).unwrap();
    std::os::unix::fs::symlink(root.join("a/b/c/Real.SAFETENSORS"),root.join("linked.safetensors")).unwrap();
    fs::write(root.join("fake.safetensors"),b"renamed plain text file not safetensors").unwrap();
    fs::write(root.join("bad-offset.safetensors"),make(r#"{"tensor":{"dtype":"U8","shape":[1],"data_offsets":[1,2]}}"#,2)).unwrap();
    fs::write(root.join("duplicate.safetensors"),make(r#"{"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]},"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#,1)).unwrap();
    fs::write(root.join("unsupported.safetensors"),make(r#"{"tensor":{"dtype":"F4","shape":[2],"data_offsets":[0,1]}}"#,1)).unwrap();
    fs::write(root.join("truncated.safetensors"),&valid[..12]).unwrap();
    let mut large=fs::File::create(root.join("budget.safetensors")).unwrap();
    large.write_all(&(1024u64*1024+1).to_le_bytes()).unwrap();
    large.write_all(b"{").unwrap();
    large.set_len(8+1024*1024+1).unwrap();
    drop(large);
    let report=report(&root);
    assert_eq!(report.as_json()["model_files"]["policy"],"shallow_model_formats_v2");
    assert_eq!(report.as_json()["model_files"]["name_candidates"],1);
    assert_eq!(report.as_json()["model_files"]["safetensors"]["name_candidates"],8);
    assert_eq!(report.as_json()["model_files"]["safetensors"]["rejected"],3);
    assert_eq!(cat.save(&report).unwrap()["inserted"],4);
    let current=cat.list_normal_roles().unwrap();
    for path in ["old.gguf","old.msi","old.zip"]{
        assert_eq!(row(&old,path)["provisional_id"],row(&current,path)["provisional_id"]);
        assert_eq!(row(&old,path)["file_evidence"],row(&current,path)["file_evidence"]);
        assert_eq!(row(&old,path)["category"],row(&current,path)["category"]);
    }
    let item=row(&current,"a/b/c/Real.SAFETENSORS");
    assert_eq!(item["category"],"model");
    assert_eq!(item["file_evidence"]["proof"]["format"],"safetensors");
    assert_eq!(item["file_evidence"]["proof"]["payload_verified"],false);
    assert_eq!(item["file_evidence"]["aliases"].as_array().unwrap().len(),2);
    for (path,reason) in [
        ("unsupported.safetensors","safetensors_structure_unsupported"),
        ("truncated.safetensors","safetensors_structure_unconfirmed"),
        ("budget.safetensors","safetensors_metadata_budget")
    ]{
        assert_eq!(row(&current,path)["category"],"unclassified");
        assert_eq!(row(&current,path)["file_evidence"]["proof"]["reason"],reason);
    }
    assert_eq!(current["items"].as_array().unwrap().len(),7);
    let old_persisted=read_report(&data,&serde_json::json!({"report_digest":old_save["report_digest"]})).unwrap();
    assert_eq!(old_persisted["report"]["model_files"]["policy"],"shallow_gguf_model_v1");
    assert_eq!(cat.save(&report).unwrap()["inserted"],0);
    let later=cat.list_normal_roles().unwrap();
    drop(cat);
    fs::rename(root,tmp.path().join("offline-scope")).unwrap();
    let reopened=QualificationCatalog::open(&data).unwrap().list_normal_roles().unwrap();
    assert_eq!(reopened,later);
    assert_eq!(reopened["items"].as_array().unwrap().len(),7);
    println!("S2B_NORMAL_LIST={reopened}");
}

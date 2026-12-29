//! Logical GGUF quantization groups are a read-only projection of durable
//! physical file observations. Never merge or rewrite the underlying records.
use super::digest;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn project(items: &[Value]) -> Vec<Value> {
    let mut candidates = BTreeMap::<String, (Value, Vec<Value>)>::new();
    for row in items {
        if row["source_family"] != "model_files" || row["category"] != "model"
            || row["manual_ignored"] == true || row.get("manual_category").is_some()
        { continue; }
        let proof = &row["file_evidence"]["proof"];
        let identity = &proof["gguf_identity"];
        if proof["status"] != "verified" || proof["format"] != "gguf"
            || !pandian_scanner::shallow_gguf_format::valid_identity(identity) {continue;}
        let Some(scope) = row["model_variant_scope"].as_str() else {continue};
        // Keep one observed volume instance/root boundary. Separate installs,
        // copies on other disks and ambiguously scoped roots are not combined.
        let basis = json!({"policy":"gguf_quantization_group_v1",
            "root":row["root_identity"],"volume_instance":scope,
            "fields":identity["fields"],"tensor_count":identity["tensor_count"],
            "shape_sha256":identity["shape_sha256"],"quantization_version":identity["quantization_version"]});
        let key=digest(basis.to_string().as_bytes());
        let (_, members)=candidates.entry(key).or_insert_with(||(basis,Vec::new()));
        members.push(json!({"candidate_id":row["provisional_id"],
            "quantization":identity["quantization"],"file_id":proof["file_identity"]["file_id"]}));
    }
    candidates.into_iter().filter_map(|(group_id,(basis,mut members))|{
        if members.len()<2{return None;}
        // Same quantization in different files could be separate copies;
        // do not guess which one belongs to the logical model.
        let quantizations:BTreeSet<_>=members.iter().map(|m|m["quantization"].as_str()).collect();
        let file_ids:BTreeSet<_>=members.iter().map(|m|m["file_id"].as_str()).collect();
        if quantizations.len()!=members.len()||file_ids.len()!=members.len(){return None;}
        members.sort_unstable_by(|a,b|a["quantization"].as_str().cmp(&b["quantization"].as_str()));
        Some(json!({"group_id":group_id,"name":basis["fields"]["general.name"],
            "architecture":basis["fields"]["general.architecture"],
            "size_label":basis["fields"]["general.size_label"],
            "base_repo":basis["fields"]["general.base_model.0.repo_url"],
            "shape_sha256":basis["shape_sha256"],"tensor_count":basis["tensor_count"],
            "members":members}))
    }).collect()
}

/// Preserve a genuinely witnessed common-scope group after physical rows
/// from overlapping observations were folded. Never infer a group solely
/// from records in disjoint roots or count one physical row twice.
pub(super) fn remap(mut groups:Vec<Value>,items:&[Value],mapping:&BTreeMap<String,String>)->Vec<Value>{
    if mapping.is_empty()&&!items.iter().any(|r|r["cross_scope_conflict"]==true){return groups;}
    let by_id:BTreeMap<_,_>=items.iter().filter_map(|r|Some((r["provisional_id"].as_str()?,r))).collect();
    groups.sort_by(|a,b|b["members"].as_array().map(Vec::len).cmp(&a["members"].as_array().map(Vec::len))
        .then_with(||a["group_id"].as_str().cmp(&b["group_id"].as_str())));
    let mut used=BTreeSet::new();let mut result=Vec::new();
    for mut group in groups{
        let Some(members)=group["members"].as_array_mut()else{continue};
        let mut ids=BTreeSet::new();
        let valid=members.iter_mut().all(|m|{
            let Some(id)=m["candidate_id"].as_str()else{return false};
            let representative=mapping.get(id).map(String::as_str).unwrap_or(id).to_owned();
            let Some(row)=by_id.get(representative.as_str())else{return false};
            if row["manual_ignored"]==true||row.get("manual_category").is_some()||row["cross_scope_conflict"]==true||
                row["file_evidence"]["proof"]["gguf_identity"]["quantization"]!=m["quantization"]||used.contains(&representative)||
                !ids.insert(representative.clone()){return false;}
            m["candidate_id"]=json!(representative);true
        });
        if valid{used.extend(ids);result.push(group);}
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id:&str, ft:u64, quant:&str)->Value{
        json!({"provisional_id":id,"source_family":"model_files","category":"model",
            "model_variant_scope":"disk1","root_identity":{"volume_id":"v","file_id":"root"},
            "file_evidence":{"proof":{"status":"verified","format":"gguf","file_identity":{"file_id":id},
            "gguf_identity":{"policy":"gguf_quantization_identity_v1",
                "fields":{"general.architecture":"llama","general.name":"Example","general.basename":"Example",
                "general.size_label":"1B","general.repo_url":"https://example.invalid/packer",
                "general.base_model.0.name":"Example","general.base_model.0.repo_url":"https://example.invalid/base"},
                "tensor_count":1,"shape_sha256":"a".repeat(64),"quantization_version":2,"file_type":ft,
                "quantization":quant}}}})
    }
    #[test]
    fn c3_groups_distinct_quantizations_with_stable_logical_key_and_no_physical_rewrite(){
        let a=row("file-a",15,"Q4_K_M");let b=row("file-b",17,"Q5_K_M");let original=vec![a.clone(),b.clone()];
        let g=project(&original);assert_eq!(g.len(),1);assert_eq!(g[0]["members"].as_array().unwrap().len(),2);
        assert_eq!(project(&[b.clone(),a.clone()]),g);
        let mut historical=b.clone();historical["normal_observation"]=json!({"state":"not_observed"});
        assert_eq!(project(&[a.clone(),historical]),g);
        let mut changed=b.clone();changed["provisional_id"]=json!("other-id");changed["file_evidence"]["proof"]["file_identity"]["file_id"]=json!("other-id");
        assert_eq!(project(&[a.clone(),changed])[0]["group_id"],g[0]["group_id"]);
        assert_eq!(original,vec![a,b]);
    }
    #[test]
    fn c3_distinct_model_shape_scope_copies_missing_evidence_and_manual_do_not_merge(){
        let a=row("file-a",15,"Q4_K_M");let b=row("file-b",17,"Q5_K_M");
        let changes=[
            ("name",json!("Different")),("source",json!("https://example.invalid/another")),
            ("shape",json!("b".repeat(64))),("scope",json!("disk2")),("root",json!({"volume_id":"v","file_id":"other"})),
            ("ignored",json!(true)),("category",json!("archive")),("no_evidence",Value::Null),
        ];
        for (change,value) in changes{
            let mut other=b.clone();match change{
                "name"=>other["file_evidence"]["proof"]["gguf_identity"]["fields"]["general.name"]=value,
                "source"=>other["file_evidence"]["proof"]["gguf_identity"]["fields"]["general.base_model.0.repo_url"]=value,
                "shape"=>other["file_evidence"]["proof"]["gguf_identity"]["shape_sha256"]=value,
                "scope"=>other["model_variant_scope"]=value,
                "root"=>other["root_identity"]=value,
                "ignored"=>other["manual_ignored"]=value,
                "category"=>other["manual_category"]=value,
                _=>other["file_evidence"]["proof"]["gguf_identity"]=value,
            }
            assert!(project(&[a.clone(),other]).is_empty(),"{change}");
        }
        let copy=row("file-c",15,"Q4_K_M");assert!(project(&[a,b,copy]).is_empty());
    }
}

#[cfg(all(test,windows))]
mod windows_observations {
    use super::*;
    use std::{fs,path::Path};
    use crate::QualificationCatalog;

    fn observe(root:&Path,catalog:&QualificationCatalog)->Value {
        let lease=pandian_m1_scopes::lease(root.to_str().unwrap()).unwrap();
        let directory=lease.directories.last().unwrap();
        let instance=format!("\\\\?\\Volume{{{}}}\\",directory.identity.volume_instance.as_ref().unwrap());
        let id=pandian_scanner::observe_item_identity(root).unwrap();
        let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();
        let saved=catalog.save(&report).unwrap();
        assert_eq!(saved["formal_assets_registered"],0);
        catalog.list_normal_roles().unwrap()
    }
    fn fixture(ft:u32,tensor:u32,source:&str)->Vec<u8>{
        fn text(f:&mut Vec<u8>,s:&str){f.extend((s.len() as u64).to_le_bytes());f.extend(s.as_bytes())}
        let mut f=b"GGUF".to_vec();f.extend(3u32.to_le_bytes());f.extend(1u64.to_le_bytes());f.extend(11u64.to_le_bytes());
        for (k,v) in [("general.architecture","llama"),("general.type","model"),("general.name","Fixture-model"),
            ("general.basename","Fixture-model"),("general.size_label","1B"),("general.repo_url","https://example.invalid/packer"),
            ("general.base_model.0.name","Fixture-model"),("general.base_model.0.repo_url",source)]{
            text(&mut f,k);f.extend(8u32.to_le_bytes());text(&mut f,v);
        }
        for (k,v) in [("general.file_type",ft),("general.base_model.count",1),("general.quantization_version",2)]{
            text(&mut f,k);f.extend(4u32.to_le_bytes());f.extend(v.to_le_bytes());
        }
        text(&mut f,"weight");f.extend(1u32.to_le_bytes());f.extend(256u64.to_le_bytes());f.extend(tensor.to_le_bytes());f.extend(0u64.to_le_bytes());
        let len=f.len().next_multiple_of(32)+if tensor==12{144}else{176};f.resize(len,0);f
    }
    #[test]
    fn c3_real_windows_scan_persist_rescan_reopen_hardlink_and_unobserved_member(){
        let t=tempfile::tempdir().unwrap();let data=t.path().join("data");let root=t.path().join("root");
        fs::create_dir(&data).unwrap();fs::create_dir(&root).unwrap();fs::create_dir(root.join("a")).unwrap();fs::create_dir(root.join("b")).unwrap();
        fs::write(root.join("a/known-first.gguf"),fixture(15,12,"https://example.invalid/base")).unwrap();
        fs::write(root.join("b/known-second.gguf"),fixture(17,13,"https://example.invalid/base")).unwrap();
        fs::hard_link(root.join("a/known-first.gguf"),root.join("alias.gguf")).unwrap();
        fs::write(root.join("different.gguf"),fixture(17,13,"https://example.invalid/different")).unwrap();
        fs::write(root.join("truncated.gguf"),b"GGUF").unwrap();
        crate::initialize(&data).unwrap();let catalog=QualificationCatalog::open(&data).unwrap();
        let first=observe(&root,&catalog);
        let groups=first["model_variant_groups"].as_array().unwrap();assert_eq!(groups.len(),1);assert_eq!(groups[0]["members"].as_array().unwrap().len(),2);
        let id=groups[0]["group_id"].clone();
        let model_rows:Vec<_>=first["items"].as_array().unwrap().iter().filter(|r|r["source_family"]=="model_files").collect();
        assert_eq!(model_rows.len(),4);assert_eq!(model_rows.iter().filter(|r|r["category"]=="model").count(),3);
        assert!(model_rows.iter().any(|r|r["file_evidence"]["aliases"].as_array().unwrap().len()==2));
        drop(catalog);let cat=QualificationCatalog::open(&data).unwrap();
        assert_eq!(cat.list_normal_roles().unwrap()["model_variant_groups"],first["model_variant_groups"]);
        fs::remove_file(root.join("b/known-second.gguf")).unwrap();
        let later=observe(&root,&cat);assert_eq!(later["model_variant_groups"][0]["group_id"],id);
        assert_eq!(later["model_variant_groups"][0]["members"],groups[0]["members"]);
        let prior=groups[0]["members"].as_array().unwrap().iter().find(|r|r["quantization"]=="Q5_K_M").unwrap();
        let unobserved=later["items"].as_array().unwrap().iter().find(|r|r["provisional_id"]==prior["candidate_id"]).unwrap();
        assert_ne!(unobserved["normal_observation"]["state"],"observed");
        assert_eq!(crate::connection(&data,false).unwrap().query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
        println!("C3_WINDOWS_FIXTURE_GROUP={}",later["model_variant_groups"]);
    }
    /// Optional actual machine observation. Run explicitly with a selected
    /// read-only root and an already initialized independent disposable catalog.
    /// This uses the production observer/importer, not hand-authored DB rows.
    #[test]
    #[ignore="requires explicitly authorized external model root and independent catalog"]
    fn c3_windows_selected_root_actual_observation(){
        let root=std::env::var("PANDIAN_C3_REAL_ROOT").expect("selected root");
        let data=std::env::var("PANDIAN_C3_REAL_CATALOG").expect("independent catalog");
        let root=Path::new(&root);let data=Path::new(&data);
        assert!(root.is_absolute()&&data.is_absolute()&&!data.starts_with(root)&&!root.starts_with(data));
        let cat=QualificationCatalog::open(data).unwrap();
        let listing=observe(root,&cat);
        assert!(!listing["model_variant_groups"].as_array().unwrap().is_empty(),"no grouped versions from actual observation");
        println!("C3_ACTUAL_GROUPS={}",listing["model_variant_groups"]);
    }
}

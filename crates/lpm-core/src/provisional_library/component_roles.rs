//! Offline, versioned role projection from already corroborated registration
//! evidence. A component role is not ownership or an independent product.
use super::{digest, observed_groups, verified_installation_proof, INSTALLED_POLICY, INSTALLED_VERIFIED};
use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Rule {
    id: &'static str,
    product: &'static str,
    publisher: &'static str,
    role: &'static str,
    reason: &'static str,
    source: &'static str,
}

const RULES: &[Rule] = &[
    Rule { id: "apple_bonjour", product: "Bonjour", publisher: "Apple Inc.",
        role: "network_discovery_service", reason: "网络发现服务",
        source: "https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/NetServices/Articles/faq.html" },
    Rule { id: "microsoft_silverlight", product: "Microsoft Silverlight", publisher: "Microsoft Corporation",
        role: "browser_plugin", reason: "浏览器插件",
        source: "https://www.microsoft.com/en-us/download/details.aspx?id=3873" },
    Rule { id: "pawnio_driver", product: "PawnIO", publisher: "namazso",
        role: "hardware_access_driver", reason: "硬件访问驱动",
        source: "https://pawnio.eu/" },
    Rule { id: "nvidia_frameview_sdk", product: "NVIDIA FrameView SDK", publisher: "NVIDIA Corporation",
        role: "verification_sdk", reason: "验证测试 SDK",
        source: "https://developer.nvidia.com/rtx/streamline/get-started" },
];

fn decimal_version(s: &str) -> bool {
    s.len() <= 64 && s.contains('.') && s.split('.').all(|part|
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn matched_rule(proof: &Value) -> Option<&'static Rule> {
    let product = proof["display_name"].as_str()?;
    let publisher = proof["publisher"].as_str()?;
    let version = proof["version"].as_str()?;
    RULES.iter().find(|r| publisher.eq_ignore_ascii_case(r.publisher) &&
        (product.eq_ignore_ascii_case(r.product) ||
         (r.id == "nvidia_frameview_sdk" && decimal_version(version) &&
          product.eq_ignore_ascii_case(&format!("{} {}", r.product, version)))))
}

pub(super) fn is_known_component(proof:&Value)->bool {matched_rule(proof).is_some()}

/// Build narrow candidates from the original, content-addressed reports read
/// in the same SQLite transaction as the list. Invalid or absent evidence
/// never adds a component role. No registry or filesystem access.
pub(super) fn collect(
    out: &mut BTreeMap<(String, String), (Value, Value, Value)>,
    stored_digest: &str, original_text: &str, original: &Value, identity: &Value,
) {
    let classification = &original["automatic_installed_classification"];
    if classification["policy"] != INSTALLED_POLICY || classification["registry_complete"] != true
        || original["inventory"]["root_identity"] != *identity
        || digest(original_text.as_bytes()) != stored_digest { return; }
    let Some(instance) = classification["root_volume_instance"].as_str() else { return };
    let Some(rows) = classification["groups"].as_array() else { return };
    let Ok(groups) = observed_groups(original, identity) else { return };
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let Some(path) = row["relative_root"].as_str() else { return };
        if !seen.insert(path) { return; }
    }
    for row in rows {
        let path = row["relative_root"].as_str().expect("checked above");
        let proof = &row["proof"];
        if row["category"] != "installed" || row["reason"] != INSTALLED_VERIFIED
            || !verified_installation_proof(proof, identity)
            || proof["directory_identity"]["volume_instance"] != instance
            || !groups.iter().any(|g| g.family == "software_names" && g.relative_root == path)
        { continue; }
        let role=if let Some(rule)=matched_rule(proof) {
            json!({"policy":"registered_component_role_v1", "rule_id":rule.id,
                "role":rule.role, "reason":rule.reason, "source_url":rule.source,
                "basis_report_digest":stored_digest, "owner_verified":false,
                "execution_verified":false})
        } else if let Some(entry)=proof.get("independent_entry").filter(|v|crate::automatic_independent_entry::valid(v,proof,identity)) {
            // The additional edition-name path is eligible only when the
            // saved report proves the same unique direct entry in this folder.
            let name=entry["entry"]["basename"].as_str().unwrap_or_default();
            if !proof["display_name"].as_str().is_some_and(|product|crate::automatic_independent_entry::corresponding(product,name))
                &&crate::automatic_independent_entry::candidate_for_proof(&original["software_candidates"],path,proof)
                    !=entry["entry"]["size_bytes"].as_u64().map(|size|(name,size)){continue}
            json!({"policy":crate::automatic_independent_entry::POLICY,"basis_report_digest":stored_digest,
                "entry_basename":entry["entry"]["basename"],"entry_identity":entry["entry"]["file_identity"],
                "owner_verified":false,"execution_verified":false})
        } else {continue};
        let mut bound = row.clone();
        bound["policy"] = json!(INSTALLED_POLICY);
        bound["basis_report_digest"] = json!(stored_digest);
        out.insert((stored_digest.to_owned(), path.to_owned()),(identity.clone(),bound,role));
    }
}

pub(super) fn project(items: &mut [Value], roles: &BTreeMap<(String,String),(Value,Value,Value)>) {
    for item in items {
        if item["source_family"] != "software_names" || item["category"] != "unclassified" { continue; }
        let evidence = &item["group_evidence"]["automatic_installed_classification"];
        let Some(basis) = evidence["basis_report_digest"].as_str() else { continue };
        let Some(path) = item["relative_group_path"].as_str() else { continue };
        let Some((identity,bound,role)) = roles.get(&(basis.to_owned(), path.to_owned())) else { continue };
        if item["root_identity"] != *identity || evidence != bound
            || item["group_evidence"]["group"]["relative_root"] != path { continue; }
        let expected = digest(json!([identity["volume_id"],identity["file_id"],"software_names",path]).to_string().as_bytes());
        if item["provisional_id"] != expected { continue; }
        if role["policy"]==crate::automatic_independent_entry::POLICY {
            item["automatic_independent_role"]=role.clone();
        }else{item["automatic_component_role"] = role.clone();}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_public_product_and_publisher_rules() {
        let cases = [
            ("Bonjour","Apple Inc.","3.0","apple_bonjour"),
            ("Microsoft Silverlight","Microsoft Corporation","4.0","microsoft_silverlight"),
            ("PawnIO","namazso","2.2","pawnio_driver"),
            ("NVIDIA FrameView SDK 1.9.12728.38614306","NVIDIA Corporation","1.9.12728.38614306","nvidia_frameview_sdk"),
            ("NVIDIA FrameView SDK","NVIDIA Corporation","1.2","nvidia_frameview_sdk"),
            ("bonjour","APPLE INC.","3.0","apple_bonjour"),
        ];
        for (product,publisher,version,id) in cases {
            let proof=json!({"display_name":product,"publisher":publisher,"version":version});
            assert_eq!(matched_rule(&proof).unwrap().id,id);
        }
        for (product,publisher,version) in [
            ("Bonjour","Other","3.0"),("Bonjour Helper","Apple Inc.","3.0"),
            ("iTunes","Apple Inc.","3.0"),("Docker","Docker Inc.","2.0"),
            ("NVIDIA FrameView","NVIDIA Corporation","1.2"),
            ("NVIDIA FrameView SDK 1.9","NVIDIA Corporation","1.2"),
            ("NVIDIA FrameView SDK beta","NVIDIA Corporation","beta"),
            ("NVIDIA FrameView SDK 1..2","NVIDIA Corporation","1..2"),
            ("Other SDK","NVIDIA Corporation","1.2"),("PawnIO","Other","2.2")
        ] {
            assert!(matched_rule(&json!({"display_name":product,"publisher":publisher,"version":version})).is_none());
        }
    }
    #[test]
    fn no_or_tampered_bound_proof_never_projects() {
        let root=json!({"volume_id":"v","file_id":"r"});
        let path="a";
        let id=digest(json!(["v","r","software_names",path]).to_string().as_bytes());
        let proof=json!({"basis_report_digest":"d","proof":{"display_name":"Bonjour"}});
        let base=json!({"provisional_id":id,"source_family":"software_names","category":"unclassified",
            "root_identity":root,"relative_group_path":path,"group_evidence":{"group":{"relative_root":path},
                "automatic_installed_classification":proof}});
        let mut roles=BTreeMap::new();
        roles.insert(("d".into(),path.into()),(root,proof,json!({"role":"network_discovery_service"})));
        let mut items=vec![base.clone(),base.clone(),base.clone(),base.clone(),base.clone()];
        items[1]["group_evidence"]["automatic_installed_classification"]["proof"]["display_name"]=json!("other");
        items[2]["root_identity"]["file_id"]=json!("different");
        items[3]["provisional_id"]=json!("different");
        items[4]["source_family"]=json!("project_names");
        project(&mut items,&roles);
        assert_eq!(items[0]["automatic_component_role"]["role"],"network_discovery_service");
        assert!(items[1..].iter().all(|i|i.get("automatic_component_role").is_none()));
    }

    #[test]
    fn projection_roundtrips_real_isolated_catalog_without_writes() {
        use super::super::{connection, QualificationCatalog};
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("catalog");
        let root = temp.path().join("synthetic");
        std::fs::create_dir(&data).unwrap();
        let names = ["BonjourExample","SilverlightExample","SdkExample","DriverExample","OtherExample","NameOnly"];
        for name in names {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("application.exe"), b"inert").unwrap();
        }
        crate::initialize(&data).unwrap();
        {
            let c=connection(&data,true).unwrap();
            c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at)
                VALUES('fixture','fixture','Manual name','app','Keep me','now','now')",[]).unwrap();
        }
        let mut report=crate::shallow_project_preview::observe_shallow_report(&root).unwrap();
        let identity=report.as_json()["inventory"]["root_identity"].clone();
        let instance="11111111-2222-3333-4444-555555555555";
        let entries=[
            ("BonjourExample","Bonjour","Apple Inc.","3.0.0.10"),
            ("SilverlightExample","Microsoft Silverlight","Microsoft Corporation","4.0"),
            ("SdkExample","NVIDIA FrameView SDK 1.9.12728.38614306","NVIDIA Corporation","1.9.12728.38614306"),
            ("DriverExample","PawnIO","namazso","2.2"),
            ("OtherExample","Bonjour","Other publisher","3.0"),
        ];
        let mut rows=Vec::new();
        for (path,product,publisher,version) in entries {
            let directory=pandian_scanner::observe_item_identity(&root.join(path)).unwrap();
            rows.push(json!({"relative_root":path,"category":"installed","reason":INSTALLED_VERIFIED,
                "proof":{"directory_identity":{"volume_id":directory["volume_id"],"file_id":directory["file_id"],"volume_instance":instance},
                    "display_name":product,"publisher":publisher,"version":version,"registration_digests":["a".repeat(64)]}}));
        }
        rows.push(json!({"relative_root":"NameOnly","category":"unclassified","reason":"no_verified_registration","proof":null}));
        report.attach_installed_classification(json!({"root_volume_instance":instance,"policy":INSTALLED_POLICY,"registry_complete":true,
            "registry_fields_complete":false,"registry_counts":{},"scope_counts":{},"groups":rows}));
        let handle=QualificationCatalog::open(&data).unwrap();
        handle.save(&report).unwrap();
        drop(handle);
        let bytes=std::fs::read(data.join(crate::DB)).unwrap();
        let handle=QualificationCatalog::open(&data).unwrap();
        let original=handle.list().unwrap();
        let mut normal=handle.list_normal_roles().unwrap();
        assert_eq!(normal["items"].as_array().unwrap().iter().filter(|x|x.get("automatic_component_role").is_some()).count(),4);
        for item in normal["items"].as_array_mut().unwrap(){item.as_object_mut().unwrap().remove("automatic_component_role");}
        assert_eq!(normal,original);
        assert_eq!(std::fs::read(data.join(crate::DB)).unwrap(),bytes);
        let c=connection(&data,false).unwrap();
        assert_eq!(c.query_row("SELECT quick_note FROM assets WHERE id='fixture'",[],|r|r.get::<_,String>(0)).unwrap(),"Keep me");
        drop(c);
        // A corrupted candidate proof cannot authorize the role even when its
        // public product names match a rule; the old query stays untouched.
        let c=connection(&data,true).unwrap();
        let text:String=c.query_row("SELECT group_evidence_json FROM provisional_shallow_candidates WHERE relative_group_path='BonjourExample'",[],|r|r.get(0)).unwrap();
        let mut evidence:Value=serde_json::from_str(&text).unwrap();
        evidence["automatic_installed_classification"]["proof"]["version"]=json!("4.0");
        c.execute("UPDATE provisional_shallow_candidates SET group_evidence_json=?1 WHERE relative_group_path='BonjourExample'",[evidence.to_string()]).unwrap();
        drop(c);
        assert_eq!(handle.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().filter(|x|x.get("automatic_component_role").is_some()).count(),3);
    }
}

//! Only an already witnessed same physical object may collapse observations
//! from overlapping ordinary scan scopes. Durable observations and manual
//! decision IDs are unchanged; only the ordinary read projection is folded.
use super::{manual_category,report_snapshot,R};
use rusqlite::Transaction;
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

fn file(row:&Value)->bool{matches!(row["source_family"].as_str(),Some("archive_files"|"model_files"))}
fn path(root:&str,rel:&str)->String{
    if rel=="."{root.to_owned()}else{format!("{}/{}",root.trim_end_matches(['\\','/']),rel)}
}
fn observation(row:&Value,report:&Value)->Value{
    let root=report["root_path"].as_str().unwrap_or("");
    let relative=if file(row){row["relative_file_path"].as_str()}else{row["relative_group_path"].as_str()}.unwrap_or(".");
    let aliases=if file(row){
        row["file_evidence"]["aliases"].as_array().into_iter().flatten()
            .filter_map(|v|v["relative_path"].as_str().map(|rel|path(root,rel))).collect::<Vec<_>>()
    }else{Vec::new()};
    json!({"candidate_id":row["provisional_id"],"path":path(root,relative),"root_path":root,"report_digest":row["last_report_digest"],
        "aliases":aliases,"category":row["category"],"manual_category":row["manual_category"],
        "manual_ignored":row["manual_ignored"],"observation":row["normal_observation"]})
}
fn edited(v:&Value)->bool{
    v.get("manual_category").is_some()||v.get("manual_ignored").is_some()||v.get("manual_decision_history").is_some()
        ||v.get("manual_launch_entry").is_some()||v["launch_choices"].as_array()
            .is_some_and(|a|a.iter().any(|e|e["source"]=="manual"))
}
fn compatible(a:&Value,b:&Value)->bool{
    if file(a)!=file(b){return false;}
    if file(a){
        let (a,b)=(&a["file_evidence"]["proof"],&b["file_evidence"]["proof"]);
        a["metadata_stamp"].is_object()&&a["metadata_stamp"]==b["metadata_stamp"]&&a["status"]==b["status"]&&a["format"]==b["format"]
            &&(a.get("gguf_identity").is_none()||b.get("gguf_identity").is_none()||a["gguf_identity"]==b["gguf_identity"])
    }else{
        // Different directory roles may carry distinct semantics. Do not
        // silently pick a role if independent observations disagree.
        let same_declared=(["automatic_rust_role","automatic_node_role"]).iter().all(|key|{
            let (x,y)=(&a[*key]["package_name"],&b[*key]["package_name"]);
            x.is_null()||y.is_null()||x==y
        });
        let x=&a["group_evidence"]["automatic_classification"]["proof"]["manifest"]["package_name"];
        let y=&b["group_evidence"]["automatic_classification"]["proof"]["manifest"]["package_name"];
        a["source_family"]==b["source_family"]&&a["category"]==b["category"]
            &&a["normal_effective_collection_category"]==b["normal_effective_collection_category"]&&same_declared
            &&(x.is_null()||y.is_null()||x==y)
    }
}
fn evidence_rank(row:&Value)->u8{
    u8::from(row["file_evidence"]["proof"].get("gguf_identity").is_some())
        +u8::from(row["automatic_rust_role"].is_object())
        +u8::from(row["automatic_node_role"].is_object())
        +u8::from(row["group_evidence"]["automatic_classification"]["category"]=="project")
}
/// Return the mapping of omitted observation ID to visible representative ID,
/// for logical model group projection. No catalogue mutation takes place.
pub(super) fn project(tx:&Transaction<'_>,items:&mut Vec<Value>,reports:&[Value])->R<BTreeMap<String,String>>{
    let mut root_counts=BTreeMap::<String,BTreeSet<String>>::new();
    for report in reports{
        if let (Some(volume),Some(id))=(report["root_identity"]["volume_id"].as_str(),report["root_identity"]["file_id"].as_str()){
            root_counts.entry(volume.into()).or_default().insert(id.into());
        }
    }
    let volumes:BTreeSet<_>=root_counts.into_iter().filter(|(_,r)|r.len()>1).map(|(v,_)|v).collect();
    if volumes.is_empty(){return Ok(BTreeMap::new());}
    let mut originals=BTreeMap::<String,Value>::new();
    let mut matches=BTreeMap::<String,Vec<usize>>::new();
    for (index,row) in items.iter().enumerate(){
        let Some(volume)=row["root_identity"]["volume_id"].as_str()else{continue};
        if !volumes.contains(volume)||row["source_family"]=="manual_items"{continue;}
        let Some(report)=row["last_report_digest"].as_str()else{continue};
        if !originals.contains_key(report){originals.insert(report.into(),report_snapshot(tx,report)?);}
        let Some(key)=manual_category::physical_key(row,&originals[report])else{continue;};
        let key=json!([key[0],key[2],key[3],file(row)]).to_string();
        matches.entry(key).or_default().push(index);
    }
    let mut removed=BTreeMap::new();
    for indices in matches.values().filter(|v|v.len()>1){
        let scopes:BTreeSet<_>=indices.iter().map(|&i|items[i]["root_identity"]["file_id"].as_str()).collect();
        if scopes.len()<2{continue;}
        let edited_indices:Vec<_>=indices.iter().copied().filter(|&i|edited(&items[i])).collect();
        let conflict=scopes.len()!=indices.len()||edited_indices.len()>1||
            indices.iter().any(|&i|!compatible(&items[indices[0]],&items[i]));
        let details:Vec<_>=indices.iter().map(|&i|{
            let report=items[i]["last_report_digest"].as_str().expect("mapped report");
            observation(&items[i],&originals[report])
        }).collect();
        if conflict{
            for (n,&i) in indices.iter().enumerate(){
                items[i]["cross_scope_conflict"]=json!(true);
                items[i]["other_scope_observations"]=json!(details.iter().enumerate().filter(|(j,_)|*j!=n).map(|(_,v)|v).collect::<Vec<_>>());
            }
            continue;
        }
        let primary=edited_indices.first().copied().unwrap_or_else(||*indices.iter().min_by(|&&a,&&b|{
            evidence_rank(&items[b]).cmp(&evidence_rank(&items[a]))
                .then_with(||items[a]["first_seen"].as_str().cmp(&items[b]["first_seen"].as_str()))
                .then_with(||items[a]["provisional_id"].as_str().cmp(&items[b]["provisional_id"].as_str()))
        }).expect("nonempty"));
        let primary_id=items[primary]["provisional_id"].as_str().expect("validated row").to_owned();
        let alternatives:Vec<_>=indices.iter().zip(&details).filter(|(&i,_)|i!=primary).map(|(&i,detail)|{
            removed.insert(items[i]["provisional_id"].as_str().expect("validated row").to_owned(),primary_id.clone());
            detail
        }).collect();
        items[primary]["other_scope_observations"]=json!(alternatives);
        // Only pin-related rename history is combined here. Ordinary scope
        // semantics and incompatible observations remain unchanged.
        let mut pin_history=Vec::new();
        for &i in indices{
            if let Some(history)=items[i]["independent_pin_prior_names"].as_array(){
                for entry in history{if !pin_history.contains(entry){pin_history.push(entry.clone())}}
            }
        }
        if !pin_history.is_empty(){items[primary]["independent_pin_prior_names"]=json!(pin_history)}

    }
    items.retain(|row|!row["provisional_id"].as_str().is_some_and(|id|removed.contains_key(id)));
    Ok(removed)
}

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
/// Ordinary portable evidence belongs to the actual observation that tested
/// the local statement. A newer checked absence is evidence too; unknown
/// or unavailable observations cannot replace a last known statement.
fn portable_decision(tx:&Transaction<'_>,indices:&[usize],items:&[Value],revisions:&BTreeMap<&str,i64>,originals:&mut BTreeMap<String,Value>)->R<Option<(usize,bool)>>{
    if !indices.iter().all(|&i|items[i]["source_family"]=="software_names")||
       !indices.iter().any(|&i|items[i]["automatic_portable_role"].is_object()){return Ok(None)}
    let revision=|i:usize|items[i]["last_seen_revision"].as_i64().unwrap_or(0);
    let mut evidence=Vec::new();
    for &i in indices{
        let row=&items[i];
        let previous=&row["group_evidence"]["portable_last_not_confirmed"];
        let key=row["automatic_portable_role"]["basis_report_digest"].as_str()
            .or_else(||previous["basis_report_digest"].as_str());
        let Some(key)=key else{continue};
        if !row["automatic_portable_role"].is_object(){
            let Some(path)=row["relative_group_path"].as_str()else{continue};
            let Some(current_key)=row["last_report_digest"].as_str()else{continue};
            for k in [key,current_key]{if !originals.contains_key(k){originals.insert(k.into(),report_snapshot(tx,k)?);}}
            let original=&originals[key];let current=&originals[current_key];
            if original["inventory"]["root_identity"]!=row["root_identity"]||
              original["automatic_portable_classification"]["checks"][path]!="not_confirmed"||
              original["manual_category_directory_identities"]["directories"][path]!=previous["directory_identity"]||
              current["manual_category_directory_identities"]["directories"][path]!=previous["directory_identity"]{continue}
        }
        if let Some(&rev)=revisions.get(key){
            evidence.push((i,rev));
        }
    }
    let Some(source)=evidence.into_iter().max_by_key(|(_,rev)|*rev)else{return Ok(None)};
    let historical=items[source.0]["automatic_portable_role"]["historical"]==true||
        items[source.0]["normal_observation"]["state"]!="observed"||
        indices.iter().any(|&i|revision(i)>source.1);
    Ok(Some((source.0,historical)))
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
    let revisions=reports.iter().filter_map(|r|Some((r["report_digest"].as_str()?,r["last_seen_revision"].as_i64()?))).collect::<BTreeMap<_,_>>();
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
        let ordinary_primary=*indices.iter().min_by(|&&a,&&b|{
            evidence_rank(&items[b]).cmp(&evidence_rank(&items[a]))
                .then_with(||items[a]["first_seen"].as_str().cmp(&items[b]["first_seen"].as_str()))
                .then_with(||items[a]["provisional_id"].as_str().cmp(&items[b]["provisional_id"].as_str()))
        }).expect("nonempty");
        let portable=portable_decision(tx,indices,items,&revisions,&mut originals)?;
        let installed=portable.and_then(|_|indices.iter().copied().filter(|&i|
            items[i]["group_evidence"]["automatic_installed_classification"]["category"]=="installed")
            .max_by_key(|&i|items[i]["last_seen_revision"].as_i64().unwrap_or(0)));
        // Keep the existing representative (including edit/launch/undo
        // identity). Reconcile display evidence separately. No durable IDs
        // change; established install evidence
        // outranks an unverified portable statement across scopes.
        let primary=edited_indices.first().copied().or(installed).unwrap_or(ordinary_primary);
        if let Some((source,historical))=portable{
            let positive=installed.is_none()&&items[source]["automatic_portable_role"].is_object();
            if source!=primary||!positive{
                if let Some(row)=items[primary].as_object_mut(){row.remove("automatic_portable_role");}
            }
            if positive{
                if source!=primary{
                    // Keep a stable representative ID even when a newer
                    // scope provided the applicable source. Carry the separately bound alias proof for
                    // display only, never for a launch/manual-write target.
                    let alias=&items[source];
                    let witnessed=json!({"source_family":alias["source_family"],"provisional_id":alias["provisional_id"],
                        "root_identity":alias["root_identity"],"relative_group_path":alias["relative_group_path"],
                        "last_report_digest":alias["last_report_digest"],
                        "group_evidence":{"automatic_portable_classification":alias["group_evidence"]["automatic_portable_classification"]},
                        "automatic_portable_role":alias["automatic_portable_role"]});
                    items[primary]["portable_scope_source"]=witnessed;
                }
                if historical{items[primary]["portable_scope_historical"]=json!(true);}
            }else if installed.is_none()&&source!=primary{
                items[primary]["portable_scope_not_confirmed"]=json!(true);
                if historical{items[primary]["portable_scope_historical"]=json!(true);}
            }
        }
        let primary_id=items[primary]["provisional_id"].as_str().expect("validated row").to_owned();
        let alternatives:Vec<_>=indices.iter().zip(&details).filter(|(&i,_)|i!=primary).map(|(&i,detail)|{
            removed.insert(items[i]["provisional_id"].as_str().expect("validated row").to_owned(),primary_id.clone());
            detail
        }).collect();
        items[primary]["other_scope_observations"]=json!(alternatives);
        // Preserve the existing pin-related rename history merge unchanged.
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

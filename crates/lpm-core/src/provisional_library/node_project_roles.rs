//! A Node witness is an extra proof of an existing project name row, not a
//! second candidate, formal asset, workspace ownership or launch assertion.
use super::{digest,observed_groups,invalid_report,required_text,R,Group};
use serde_json::{json,Value};
use std::collections::BTreeMap;
pub(super) type Basis=BTreeMap<(String,String),(Value,Value,Value)>;

fn valid_row(row:&Value,root:&Value)->bool{
    match row["category"].as_str(){
        Some("project")=>crate::automatic_node_classification::valid(row,root)&&
            (row["relative_root"]==".")==(row["proof"]["directory_identity"]==*root),
        Some("unclassified")=>row.get("proof").is_none()&&matches!(row["reason"].as_str(),
            Some("node_ambiguous_context"|"node_missing_observation"|"node_missing_manifest"|"node_incomplete_or_embedded"|"node_nested_package_unconfirmed"|
                "node_probe_budget"|"node_manifest_budget"|"node_directory_unconfirmed"|"node_manifest_unconfirmed"|"node_manifest_invalid"|
                "node_workspace_unconfirmed"|"node_metadata_unconfirmed"|"node_exports_unconfirmed"|"node_target_unconfirmed")),
        _=>false
    }
}
fn validated<'a>(report:&'a Value,root:&Value)->R<Option<BTreeMap<&'a str,&'a Value>>>{
    let Some(c)=report.get("automatic_node_classification")else{return Ok(None)};
    if c["policy"]!=crate::automatic_node_classification::POLICY||c["limit"]!=128||
        !c["attempted"].as_u64().is_some_and(|n|n<=128){return Err(invalid_report())}
    let mut by_path=BTreeMap::new();
    for row in c["groups"].as_array().ok_or_else(invalid_report)?{
        let path=required_text(row,"relative_root")?;
        if !valid_row(row,root)||by_path.insert(path,row).is_some(){return Err(invalid_report())}
    }
    Ok(Some(by_path))
}
fn bound(row:&Value,key:&str)->Value{
    let mut row=row.clone();row["policy"]=json!(crate::automatic_node_classification::POLICY);row["basis_report_digest"]=json!(key);row
}
pub(super) fn bind(groups:&mut [Group],report:&Value,root:&Value,key:&str)->R<()>{
    let Some(mut rows)=validated(report,root)?else{return Ok(())};
    for g in groups.iter_mut().filter(|g|g.family=="project_names"){
        let row=rows.remove(g.relative_root.as_str()).ok_or_else(invalid_report)?;
        g.evidence["automatic_node_classification"]=bound(row,key);
    }
    if !rows.is_empty(){return Err(invalid_report())}Ok(())
}
pub(super) fn collect(out:&mut Basis,key:&str,text:&str,report:&Value,root:&Value)->R<()>{
    let Some(rows)=validated(report,root)?else{return Ok(())};
    if digest(text.as_bytes())!=key{return Err(invalid_report())}
    let groups=observed_groups(report,root)?;
    if rows.len()!=groups.iter().filter(|g|g.family=="project_names").count(){return Err(invalid_report())}
    for (path,row) in rows{
        if !groups.iter().any(|g|g.family=="project_names"&&g.relative_root==path){return Err(invalid_report())}
        if row["category"]!="project"{continue}
        let proof=&row["proof"];
        let role=json!({"policy":crate::automatic_node_classification::POLICY,"basis_report_digest":key,
            "package_name":proof["package_name"],"source_target":proof["source_target"],"source_contents_read":false,"execution_verified":false});
        out.insert((key.to_owned(),path.to_owned()),(root.clone(),bound(row,key),role));
    }
    Ok(())
}
pub(super) fn project(items:&mut [Value],basis:&Basis){
    for item in items{
        if item["source_family"]!="project_names"||item["category"]!="unclassified"{continue}
        let stored=&item["group_evidence"]["automatic_node_classification"];
        let Some(key)=stored["basis_report_digest"].as_str()else{continue};
        let Some(path)=item["relative_group_path"].as_str()else{continue};
        let Some((identity,bound,role))=basis.get(&(key.to_owned(),path.to_owned()))else{continue};
        if item["root_identity"]!=*identity||stored!=bound||item["group_evidence"]["group"]["relative_root"]!=path{continue}
        let expected=digest(json!([identity["volume_id"],identity["file_id"],"project_names",path]).to_string().as_bytes());
        if item["provisional_id"]==expected{item["automatic_node_role"]=role.clone();}
    }
}

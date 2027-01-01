//! Read-only advice from the *two most recent* ordinary exclusive corrections.
//! Deriving advice itself creates no draft, recognition change or relation. The first supported
//! shape is a verified Node/Rust root with a separately verified Obsidian vault
//! strictly inside it. All other shapes remain available for manual correction.
use super::*;
use crate::provisional_library::{manual_category,report_snapshot,resource_collections};
pub(crate) mod draft;

fn response(revision:i64,reason:&str,suggestion:Value)->Value {
    json!({"revision":revision,"state":if suggestion.is_null(){"insufficient"}else{"available"},
        "reason":reason,"suggestion":suggestion,"pure_read":true,"writes_rules":false,
        "automatic_relation_write":false,"changes_category":false,"execution_verified":false})
}
fn relative_child<'a>(parent:&str,child:&'a str)->Option<&'a str>{
    if parent=="."||!resource_collections::relative(parent)||!resource_collections::relative(child){return None}
    child.strip_prefix(parent)?.strip_prefix('/').filter(|p|!p.is_empty()&&resource_collections::relative(p))
}
fn within_or_equal(parent:&str,path:&str)->bool{parent=="."||parent==path||relative_child(parent,path).is_some()}
fn physical_id(w:&Witness)->Value{json!({"volume_id":w.identity[0],"file_id":w.identity[2]})}
fn extras(row:&Value)->bool{
    ["automatic_component_role","model_consumers","referenced_models","project_deliveries","software_merges","independent_pins"]
        .iter().any(|k|!row[*k].is_null())
    ||row["cross_scope_conflict"]==true||row["manual_ignored"]==true
}
fn observed(row:&Value,summary:&Value,event:&Value,hit:&Witness)->bool{
    row["normal_observation"]["state"]=="observed"&&row["normal_observation"]["root_partial"]==false
        &&row["last_seen_revision"]==summary["last_seen_revision"]&&row["last_report_digest"]==summary["report_digest"]
        &&row["root_identity"]==summary["root_identity"]&&snapshot(row,&hit.identity,&hit.path)==*event
}
fn add_id(set:&mut BTreeSet<String>,id:&Value,root:&Value)->Option<()>{
    if id["volume_id"]!=root["volume_id"]||id["file_id"].as_str().is_none_or(str::is_empty){return None}
    set.insert(json!([id["volume_id"],id["file_id"]]).to_string()).then_some(())
}
struct Shape<'a>{pattern:Value,proof:&'a Value,ids:BTreeSet<String>}
fn project_shape<'a>(row:&'a Value,root:&Value,w:&Witness)->Option<Shape<'a>>{
    if row["source_family"]!="project_names"||!(row["manual_category"].is_null()||row["manual_category"]=="project"){return None}
    let nodes=&row["group_evidence"]["automatic_node_classification"];
    let rust=&row["group_evidence"]["automatic_rust_classification"];
    let node=nodes["category"]=="project"&&row["automatic_node_role"].is_object()
        &&crate::automatic_node_classification::valid(nodes,root);
    let cargo=rust["category"]=="project"&&row["automatic_rust_role"].is_object()
        &&crate::automatic_rust_classification::valid(rust,root);
    if node==cargo||row["group_evidence"]["automatic_classification"]["category"]=="project"{return None}
    let (saved,kind)=if node{(nodes,"node")}else{(rust,"rust")};
    if saved["basis_report_digest"]!=row["last_report_digest"]{return None}
    let p=&saved["proof"];let m=&p["manifest"];let target=&p["source_target"];
    if p["directory_identity"]!=physical_id(w)||p["directory_stamp"]["identity"]!=p["directory_identity"]{return None}
    let mut ids=BTreeSet::new();
    for id in [&p["directory_identity"],&m["identity"],&target["identity"]]{add_id(&mut ids,id,root)?;}
    let mut shape=json!({"kind":kind,"manifest":m["path"],"entry":target["relative_path"],"entry_basis":target["basis"]});
    if node{
        shape["metadata_basis"]=p["metadata_basis"].clone();shape["private"]=p["private"].clone();
        if p["vite_layout"].is_object(){
            let v=&p["vite_layout"];
            for id in [&v["config"]["identity"],&v["html"]["identity"]]{add_id(&mut ids,id,root)?;}
            shape["vite_layout"]=json!([v["config"]["relative_path"],v["html"]["relative_path"]]);
        }
    }else{
        shape["entry_kind"]=target["kind"].clone();shape["workspace_declared"]=p["workspace_declared"].clone();
    }
    Some(Shape{pattern:shape,proof:p,ids})
}
fn vault_shape<'a>(row:&'a Value,root:&Value,w:&Witness)->Option<Shape<'a>>{
    if row["source_family"]!="resource_collections"||row["category"]!="resource"
        ||!(row["manual_category"].is_null()||row["manual_category"]=="resource"){return None}
    let p=&row["resource_evidence"]["proof"];
    // The normal collection projection validated exact original report and
    // candidate identity; require all distinct local structure witnesses too.
    if p["status"]!="verified"||p["reason"]!="obsidian_vault_structure_v1"||p["contents_read"]!=false
        ||p["directory_identity"]!=physical_id(w)||p["directory_stamp"]["identity"]!=p["directory_identity"]
        ||!p["marker_name"].as_str().is_some_and(|v|v.eq_ignore_ascii_case(".obsidian"))
        ||!matches!(p["config_name"].as_str(),Some("app.json"|"appearance.json"|"core-plugins.json"|"workspace.json")){return None}
    let mut ids=BTreeSet::new();
    for id in [&p["directory_identity"],&p["marker_identity"],&p["config_identity"],&p["note_identity"]]{add_id(&mut ids,id,root)?;}
    Some(Shape{pattern:json!({"kind":"obsidian_vault","marker":p["marker_name"],"config":p["config_name"],
        "saved_note_identity":true}),proof:p,ids})
}
// Windows rechecks the saved endpoints and the exact known structure files.
// The old vault receipt did not store its note pathname. Do not enumerate a
// vault, read note contents, or pretend that its saved note was re-opened.
#[cfg(windows)]
fn live_evidence(parent:&Witness,child:&Witness,p:&Value,v:&Value)->bool{
    use std::path::Path;
    let Ok(pl)=pin(parent)else{return false};let Ok(cl)=pin(child)else{return false};
    let base=Path::new(&parent.path);let vault=Path::new(&child.path);
    let dir_ok=||pandian_scanner::observe_directory_receipt(base).as_ref()==Some(&p["directory_stamp"])
        &&pandian_scanner::observe_directory_receipt(vault).as_ref()==Some(&v["directory_stamp"]);
    let same_file=|w:&Value,path:&Path|pandian_scanner::observe_regular_metadata_stamp(path)
        .is_some_and(|stamp|stamp["identity"]==w["identity"]&&stamp["size"]==w["size_bytes"]);
    if !dir_ok(){return false}
    let Some(manifest)=p["manifest"]["path"].as_str()else{return false};
    let Some(source)=p["source_target"]["relative_path"].as_str().filter(|s|resource_collections::relative(s)&&*s!=".")else{return false};
    if !matches!(manifest,"package.json"|"Cargo.toml"){return false}
    let Some(m)=pandian_scanner::observe_file_receipt(&base.join(manifest),64*1024)else{return false};
    if m["identity"]!=p["manifest"]["identity"]||m["size"]!=p["manifest"]["size_bytes"]||m["sha256"]!=p["manifest"]["sha256"]
        ||!same_file(&p["source_target"],&base.join(source)){return false}
    if p["vite_layout"].is_object(){
        for field in ["config","html"]{
            let w=&p["vite_layout"][field];let Some(path)=w["relative_path"].as_str().filter(|s|resource_collections::relative(s)&&*s!=".")else{return false};
            if !same_file(w,&base.join(path)){return false}
        }
    }
    let Some(marker)=v["marker_name"].as_str()else{return false};let Some(config)=v["config_name"].as_str()else{return false};
    if pandian_scanner::observe_item_identity(&vault.join(marker)).as_ref()!=Some(&v["marker_identity"])
        ||pandian_scanner::observe_regular_metadata_stamp(&vault.join(marker).join(config))
            .is_none_or(|s|s["identity"]!=v["config_identity"]||s["size"].as_u64().is_none_or(|n|n==0)){return false}
    dir_ok()&&pl.recheck_volume().is_ok()&&cl.recheck_volume().is_ok()
}
// Cloud QA verifies original saved report facts, not native Windows paths.
#[cfg(not(windows))]
fn live_evidence(_parent:&Witness,_child:&Witness,_p:&Value,_v:&Value)->bool{true}
#[cfg(windows)]
fn live_root(root:&Value,instance:&str,path:&str)->bool{
    let scope=Witness{identity:json!([root["volume_id"],instance,root["file_id"],false]),path:path.into()};
    pin(&scope).is_ok()
}
#[cfg(not(windows))]
fn live_root(_root:&Value,_instance:&str,_path:&str)->bool{true}

struct Sample{scope:Value,pattern:Value,ids:BTreeSet<String>,example:Value}
fn sample(tx:&Transaction<'_>,e:&Event,items:&[Value],reports:&[Value],w:&[Option<Witness>],map:&BTreeMap<String,Vec<usize>>)->R<Option<Sample>>{
    let Some(ci)=unique_index(map,&e.child)else{return Ok(None)};
    let Some(pi)=unique_index(map,&e.parent)else{return Ok(None)};
    let (c,p)=(&items[ci],&items[pi]);
    let (Some(cw),Some(pw))=(&w[ci],&w[pi])else{return Ok(None)};
    if extras(c)||extras(p)||cw.identity[3]!=false||pw.identity[3]!=false||
        !c["exclusive_components"].is_null()||!p["exclusive_component"].is_null()||
        c["exclusive_component"]["state"]!="active"||c["exclusive_component"]["revision"]!=e.revision||
        p["exclusive_components"].as_array().is_none_or(|a|a.len()!=1||a[0]!=c["exclusive_component"])
    {return Ok(None)}
    let Some(d)=p["last_report_digest"].as_str()else{return Ok(None)};
    if c["last_report_digest"]!=d||c["root_identity"]!=p["root_identity"]{return Ok(None)}
    let root=&p["root_identity"];
    // Any newer report for the same saved scope invalidates these particular
    // corrections, rather than assuming the old structure is still current.
    let same:Vec<_>=reports.iter().filter(|r|r["root_identity"]==*root).collect();
    let Some(summary)=same.first()else{return Ok(None)};
    if summary["report_digest"]!=d||same.iter().filter(|x|x["last_seen_revision"]==summary["last_seen_revision"]).count()!=1||
        summary["last_seen_revision"].as_i64().is_none_or(|r|r>=e.revision)||
        !observed(c,summary,&e.evidence["child"],cw)||!observed(p,summary,&e.evidence["parent"],pw){return Ok(None)}
    let original=report_snapshot(tx,d)?;
    if original["root_path"]!=summary["root_path"]||original["inventory"]["root_identity"]!=*root||
        original["inventory"]["scope_complete"]!=true||original["inventory"]["gaps"]!=0{return Ok(None)}
    let Some(instance)=original["manual_category_directory_identities"]["volume_instance"].as_str().and_then(manual_category::canonical_instance)else{return Ok(None)};
    if cw.identity[0]!=root["volume_id"]||pw.identity[0]!=root["volume_id"]||cw.identity[1]!=instance||pw.identity[1]!=instance{return Ok(None)}
    let (Some(pr),Some(cr))=(p["relative_group_path"].as_str(),c["relative_group_path"].as_str())else{return Ok(None)};
    let Some(rel)=relative_child(pr,cr)else{return Ok(None)};
    // A depth boundary elsewhere (including a separately verified marker
    // below the vault) does not invalidate a directory actually covered.
    if original["coverage"].as_array().is_none_or(|a|a.iter().any(|b|
        b["status"]!="planned_boundary"||b["relative_path"].as_str().is_none_or(|path|
        !resource_collections::relative(path)||within_or_equal(path,pr)||within_or_equal(path,cr)))){return Ok(None)}
    let Some(ps)=project_shape(p,root,pw)else{return Ok(None)};
    let Some(cs)=vault_shape(c,root,cw)else{return Ok(None)};
    if !ps.ids.is_disjoint(&cs.ids)||!live_evidence(pw,cw,ps.proof,cs.proof){return Ok(None)}
    let Some(root_path)=summary["root_path"].as_str()else{return Ok(None)};
    if !live_root(root,&instance,root_path){return Ok(None)}
    Ok(Some(Sample{
        scope:json!({"report_digest":d,"root_identity":root,"volume_instance":instance,"root_path":root_path}),
        pattern:json!({"parent":ps.pattern,"child":cs.pattern,"relative_component_path":rel}),
        ids:ps.ids.union(&cs.ids).cloned().collect(),
        example:json!({"relation_revision":e.revision,"parent_id":e.parent_id,"child_id":e.child_id,"parent_path":pw.path,"child_path":cw.path})
    }))
}
fn derive(tx:&Transaction<'_>,rev:i64)->R<Value>{
    let none=|reason|response(rev,reason,Value::Null);
    let mut q=tx.prepare("SELECT revision,action FROM provisional_exclusive_component_events ORDER BY revision DESC LIMIT 2")?;
    let recent=q.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if recent.len()!=2{return Ok(none("need_two_corrections"))}
    if recent.iter().any(|(r,a)|*r>rev||*r<=0||a!="assign"){return Ok(none("reversal_or_incomplete"))}
    let events=active(tx)?;
    let (Some(first),Some(second))=(events.iter().find(|e|e.revision==recent[0].0),events.iter().find(|e|e.revision==recent[1].0))else{return Ok(none("repeated_or_replaced"))};
    if first.child==second.child||first.parent==second.parent{return Ok(none("repeated_physical_object"))}
    let listing=list_snapshot(tx,true)?;
    let items=listing["items"].as_array().ok_or_else(corrupt)?;let reports=listing["reports"].as_array().ok_or_else(corrupt)?;
    let (w,map)=witnesses(tx,items,reports)?;
    let (Some(a),Some(b))=(sample(tx,first,items,reports,&w,&map)?,sample(tx,second,items,reports,&w,&map)?)else{return Ok(none("current_evidence_unavailable"))};
    if !a.ids.is_disjoint(&b.ids){return Ok(none("repeated_physical_object"))}
    if a.scope!=b.scope||a.pattern!=b.pattern{return Ok(none("different_scope_or_structure"))}
    Ok(response(rev,"two_distinct_confirmed_corrections",json!({
        "scope":a.scope,"pattern":a.pattern,"examples":[b.example,a.example],"sample_count":2,
        "scope_limit":"same_latest_complete_saved_root_only","status":"review_only_not_a_rule",
        "verification":if cfg!(windows){"saved_structure_and_bounded_live_endpoint_checks"}else{"saved_structure_only"},
        "saved_vault_note_path_unavailable":true
    })))
}
impl QualificationCatalog{
    /// An explicit ordinary, read-only query. Do not retain or activate advice.
    pub fn component_rule_advice(&self,expected:i64)->R<Value>{
        if expected<1{return Err(invalid())}
        self.ensure_current()?;let mut db=current_catalog(&self.data,false)?;
        let t=db.transaction()?;
        let actual:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
        if actual!=expected{return Err(stale())}
        let advice=derive(&t,actual)?;
        t.commit()?;
        migration::verify_path(&self.data,&self.guard)?;
        if db.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get::<_,i64>(0))?!=expected{return Err(stale())}
        Ok(advice)
    }
}

#[cfg(all(test,any(target_os="linux",windows)))]
mod tests;

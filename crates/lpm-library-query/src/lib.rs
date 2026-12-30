//! Read-only SQLite library search. No discovery or launch side effects.
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
pub type Result<T> = std::result::Result<T, String>;
fn storage(_: rusqlite::Error) -> String { "ERR_LIBRARY_STORAGE".into() }
fn invalid() -> String { "ERR_VALIDATION".into() }
const FILTERS: &[&str] = &[
    "query", "kinds", "volumes", "tags", "page", "page_size", "favorites_only",
    "verified_purpose", "purpose", "delivery_forms", "health_statuses", "archive_status",
    "idle_days", "usage_status", "saved_view_id", "min_size_bytes", "max_size_bytes",
];
const KINDS: &[&str] = &["app","portable","package","project","cli_tool","learning_collection","resource_pack"];
const FORMS: &[&str] = &["installed","portable","repack","self_deployed","source_archive","dev_repo","single_file","unknown"];
const HEALTH: &[&str] = &["likely_usable","user_verified","not_deployed","partial_missing","entry_broken","offline","suspected_remnant","unknown"];

fn simple(v: &Value, limit: usize) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= limit && !s.chars().any(char::is_control))
}
/// The exact shared personal-label grammar used for storage, grouping, query and saved views.
pub fn normalize_tag(v:&Value)->Result<String>{
 let raw=v.as_str().ok_or_else(invalid)?;
 if raw.len()>144||raw.chars().any(char::is_control){return Err(invalid())}
 let tag=raw.trim();
 if tag.is_empty()||tag.chars().count()>48{return Err(invalid())}
 Ok(tag.into())
}
pub fn normalize_asset_tags(v:&Value)->Result<Vec<String>>{
 let list=v.as_array().filter(|a|a.len()<=32).ok_or_else(invalid)?;
 let mut out=Vec::new();let mut seen=std::collections::BTreeSet::new();
 for val in list{let label=normalize_tag(val)?;if seen.insert(label.to_ascii_lowercase()){out.push(label)}}
 Ok(out)
}
fn parse(p: &Value) -> Result<Value> {
    let q=p.as_object().ok_or_else(invalid)?;
    if q.keys().any(|k| !FILTERS.contains(&k.as_str())) { return Err(invalid()); }
    for (k,v) in q {
        match k.as_str() {
            "query" | "purpose" if v == "" || simple(v, 512) => (),
            "tags" => {let a=v.as_array().filter(|a|a.len()<=100).ok_or_else(invalid)?;for tag in a{normalize_tag(tag)?;}},
            "kinds" | "volumes" | "delivery_forms" | "health_statuses" => {
                let a=v.as_array().filter(|a| a.len() <=100).ok_or_else(invalid)?;
                for val in a {
                    if !simple(val, 256) { return Err(invalid()); }
                    let t=val.as_str().ok_or_else(invalid)?;
                    let set=match k.as_str() {"kinds"=>KINDS, "delivery_forms"=>FORMS,"health_statuses"=>HEALTH,_=>&[]};
                    if !set.is_empty() && !set.contains(&t) { return Err(invalid()); }
                }
            }
            "page" if v.as_i64().is_some_and(|n| (1..=1_000_000_000).contains(&n)) => (),
            "page_size" if v.as_i64().is_some_and(|n| (1..=100).contains(&n)) => (),
            "favorites_only" | "verified_purpose" if v.is_boolean() => (),
            "archive_status" if matches!(v.as_str(),Some("active"|"archived"|"all")) => (),
            "usage_status" if matches!(v.as_str(),Some("verified"|"unknown"|"any")) => (),
            "idle_days" if v.as_i64().is_some_and(|n|(1..=36_500).contains(&n)) => (),
            "saved_view_id" if simple(v,128) => (),
            "min_size_bytes" | "max_size_bytes" if v.as_i64().is_some_and(|n|(0..=9_007_199_254_740_991).contains(&n)) => (),
            _=>return Err(invalid()),
        }
    }
    if q.contains_key("idle_days") && p["usage_status"]=="unknown" { return Err(invalid()); }
    if p["min_size_bytes"].as_i64().zip(p["max_size_bytes"].as_i64()).is_some_and(|(a,b)|a>b){return Err(invalid());}
    let mut normalized=p.clone();
    if let Some(tags)=p["tags"].as_array(){
      let mut seen=std::collections::BTreeSet::new();let mut out=Vec::new();
      for v in tags{let tag=normalize_tag(v)?;if seen.insert(tag.to_ascii_lowercase()){out.push(tag)}}
      normalized["tags"]=json!(out);
    }
    Ok(normalized)
}

/// Saved views store only stable predicates, not page offsets or a nested view.
pub fn validate_saved_filter(p:&Value)->Result<Value>{
 let f=parse(p)?;
 if f.as_object().is_none_or(|m|m.keys().any(|k|matches!(k.as_str(),"saved_view_id"|"page"|"page_size"))){return Err(invalid())}
 Ok(f)
}
/// Legacy items keep id/display_name/kind. The public read does not start a task,
/// touch the filesystem, or change a SQLite row; caller must use its own local catalog ACL.
pub fn search(c: &Connection, p: &Value) -> Result<Value> {
    let version=c.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).map_err(storage)?;
    // Core validates the full migration history and DDL before dispatch.
    // 011–023 only add provisional tables. Each migration names its own
    // table; a bumped user_version alone cannot enable the v5 query.
    match version {
        2..=10 => {}
        11..=25 => {
            let complete: bool = c.query_row(
                "SELECT count(*) = ?1 - 10 FROM schema_migrations m
                 JOIN sqlite_schema s ON s.type='table' AND s.name=m.name
                 WHERE m.version BETWEEN 11 AND ?1 AND ((m.version<=23 AND m.name GLOB 'provisional_*')
                   OR (m.version=24 AND m.name='assign_parent_tokens')
                   OR (m.version=25 AND m.name='remove_catalog_tokens'))
                   AND trim(m.applied_at) <> ''",
                [version], |row| row.get(0),
            ).map_err(storage)?;
            if !complete { return Err("ERR_DB_INCOMPATIBLE".into()); }
        }
        _ => return Err("ERR_DB_INCOMPATIBLE".into()),
    }
    let mut resolved=parse(p)?;
    if let Some(id)=resolved["saved_view_id"].as_str() {
        let raw:Option<String>=c.query_row("SELECT filter_json FROM saved_views WHERE id=?1 AND length(filter_json)<=65536",[id],|r|r.get(0)).optional().map_err(storage)?;
        let raw=raw.ok_or_else(||"ERR_LIBRARY_VIEW_UNAVAILABLE".to_string())?;
        // Caller may navigate but not silently modify a saved dynamic collection's predicates.
        let input=resolved.as_object().ok_or_else(invalid)?;
        if input.keys().any(|k| !matches!(k.as_str(),"saved_view_id"|"page"|"page_size")) {return Err(invalid());}
        let mut saved:Value=serde_json::from_str(&raw).map_err(|_| invalid())?;
        let f=saved.as_object_mut().ok_or_else(invalid)?;
        if f.keys().any(|k| matches!(k.as_str(),"saved_view_id"|"page"|"page_size")) {return Err(invalid());}
        for k in ["page","page_size"] {if let Some(v)=input.get(k) {f.insert(k.into(),v.clone());}}
        resolved=parse(&saved)?;
    }
    if version<5&&(resolved.get("min_size_bytes").is_some()||resolved.get("max_size_bytes").is_some()){return Err("ERR_LIBRARY_SIZE_SOURCE_UNAVAILABLE".into());}
    let sql=if version>=5{include_str!("search_v5.sql")}else{include_str!("search.sql")};
    let result:String=c.query_row(sql,[resolved.to_string()], |r|r.get(0)).map_err(storage)?;
    let mut result:Value=serde_json::from_str(&result).map_err(|_| "ERR_LIBRARY_STORAGE".to_string())?;
    if result["ownership_budget_exceeded"].as_i64()!=Some(0) {return Err("ERR_LIBRARY_RELATION_BUDGET".into());}
    fn kinds(item: &mut Value) {
        let mask=item["match_mask"].as_u64().unwrap_or_default();
        let labels=["name","purpose","tag","deployment_path","deployment_label"];
        item["match_types"]=json!(labels.into_iter().enumerate().filter_map(|(n,label)| (mask &(1<<n)!=0).then_some(label)).collect::<Vec<_>>());
        if let Some(o)=item.as_object_mut() {o.remove("match_mask");}
    }
    if let Some(items)=result["items"].as_array_mut() { for i in items {
        kinds(i);
        if let Some(children)=i["child_matches"].as_array_mut(){for c in children{kinds(c);}}
    }}
    if let Some(o)=result.as_object_mut(){o.remove("ownership_budget_exceeded");}
    Ok(result)
}

#[cfg(test)]
mod catalog_versions;

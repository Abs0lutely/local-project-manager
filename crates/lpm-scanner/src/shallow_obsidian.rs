//! Read-only metadata proof of an Obsidian vault, never note/config contents.
use crate::{clean_absolute, relative, pinned::Dir};
use serde_json::{json, Value};
use std::path::Path;

const CONFIG_NAMES: &[&str] = &["app.json", "appearance.json", "core-plugins.json", "workspace.json"];
fn same_volume(dir:&Dir,root_id:&Value,instance:&str)->bool {
    dir.identity().is_some_and(|id|id["volume_id"]==root_id["volume_id"])
        && dir.volume_instance().is_some_and(|v|v.eq_ignore_ascii_case(instance))
}
fn anchored(chain:&[Dir],root:&[Dir])->bool {
    chain.len()>=root.len()&&root.iter().zip(chain).all(|(a,b)|a.identity()==b.identity())
}

/// Only called for ordinary .obsidian directories seen in the real R4 stream.
/// A bounded fixed set of configuration filenames are checked as metadata,
/// including at a depth boundary; no additional directory enumeration.
pub fn observe(
    root:&Path, identity:&Value, instance:&str, vault_rel:&str, marker:&str,
    note:Option<(&str,u64)>,
)->Option<Value> {
    if !clean_absolute(root) || !(vault_rel=="."||relative(vault_rel)) || !marker.eq_ignore_ascii_case(".obsidian"){return None;}
    let roots=Dir::chain(root).ok()?;
    let anchor=roots.last()?;
    if anchor.identity().as_ref()!=Some(identity)||!same_volume(anchor,identity,instance){return None;}
    let vault_path=if vault_rel=="." {root.to_owned()} else {root.join(vault_rel)};
    let chain=Dir::chain(&vault_path).ok()?;
    let vault=chain.last()?;
    if !anchored(&chain,&roots)||!same_volume(vault,identity,instance){return None;}
    let vault_id=vault.identity()?;
    let vault_stamp=vault.stable_stamp().ok()?;
    let mut proof=json!({
        "directory_identity":vault_id,"directory_stamp":vault_stamp,
        "marker_name":marker,"marker_identity":Value::Null,
        "config_name":Value::Null,"config_identity":Value::Null,
        "note_identity":Value::Null,"status":"pending","reason":"obsidian_marker_unconfirmed",
        "contents_read":false
    });
    if let Ok(config)=vault.child(marker) {
        if same_volume(&config,identity,instance) {
            let mstamp=config.stable_stamp().ok()?;
            proof["marker_identity"]=config.identity()?;
            proof["reason"]=json!("obsidian_config_unconfirmed");
            for name in CONFIG_NAMES {
                let Ok(stamp)=config.regular_stamp(name) else {continue};
                if stamp["identity"]["volume_id"]==identity["volume_id"]
                    && stamp["size"].as_u64().is_some_and(|n|n>0)
                    && config.regular_stamp(name).ok().as_ref()==Some(&stamp) {
                    proof["config_name"]=json!(name);
                    proof["config_identity"]=stamp["identity"].clone();
                    break;
                }
            }
            if config.stable_stamp().ok().as_ref()!=Some(&mstamp) {return None;}
            if let Some((note_rel,size))=note {
                // Relative path is a note discovered inside this physical root.
                // The content is never opened; compare a metadata-only stamp.
                let within=vault_rel=="."||note_rel.strip_prefix(vault_rel).is_some_and(|s|s.starts_with('/'));
                if within&&relative(note_rel)&&note_rel.to_ascii_lowercase().ends_with(".md") {
                    let file_path=root.join(note_rel);
                    if let Some(name)=file_path.file_name().and_then(|s|s.to_str()) {
                        if !name.eq_ignore_ascii_case("README.md") {
                            if let Some(parent)=file_path.parent() {
                                if let Ok(note_chain)=Dir::chain(parent) {
                                    if anchored(&note_chain,&chain) {
                                        if let Some(parent)=note_chain.last() {
                                            if same_volume(parent,identity,instance) {
                                                if let Ok(stamp)=parent.regular_stamp(name) {
                                                    if stamp["size"].as_u64()==Some(size)&&stamp["identity"]["volume_id"]==identity["volume_id"]
                                                        && parent.regular_stamp(name).ok().as_ref()==Some(&stamp) {
                                                        proof["note_identity"]=stamp["identity"].clone();
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if proof["config_name"].is_string() {
                proof["reason"]=json!("obsidian_note_unconfirmed");
                if proof["note_identity"].is_object() {
                    proof["status"]=json!("verified");
                    proof["reason"]=json!("obsidian_vault_structure_v1");
                }
            }
        }
    }
    if vault.stable_stamp().ok().as_ref()!=Some(&vault_stamp)||Dir::chain(root).ok()?.last()?.identity().as_ref()!=Some(identity)
        ||Dir::chain(&vault_path).ok()?.last()?.identity().as_ref()!=Some(&vault_id)
        ||!anchor.volume_instance()?.eq_ignore_ascii_case(instance) {return None;}
    Some(proof)
}

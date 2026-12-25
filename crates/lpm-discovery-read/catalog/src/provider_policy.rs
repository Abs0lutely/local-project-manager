//! One scanner reports path coverage and provider coverage separately.
//! Partial optional/menu evidence never pretends the root was unreadable and never advances a baseline.
use serde_json::{Value as V,json};
use std::collections::BTreeMap;
const KEYS:[&str;5]=["registry","pe_version","app_paths","start_menu","path"];
pub(crate) fn assess(rec:&V)->Result<(bool,V),String>{
 let Some(p)=rec.get("provider_policy_v1")else{
  // Explicit older formal provider DTO, before per-source receipts. Honor its known incomplete state.
  let v=&rec["source_coverage"];
  let allow=!(v["provider_coverage_complete"]==false || v["windows_sources"]["provider_coverage_complete"]==false);
  return Ok((allow,json!({"version":0,"all_requested_confirmed":if v.is_object(){Some(allow)}else{None},"legacy_projection":true})))
 };
 let o=p.as_object().filter(|o|o.len()==1).ok_or("invalid provider policy header")?;
 let s=o.get("sources").and_then(V::as_object).filter(|v|v.len()==KEYS.len()).ok_or("invalid provider coverage source set")?;
 let mut reasons=BTreeMap::new();let mut allow=true;
 for k in KEYS {let v=s.get(k).and_then(V::as_object).filter(|v|v.len()==2).ok_or("missing provider receipt")?;
 let status=v.get("status").and_then(V::as_str).filter(|s|matches!(*s,"complete"|"partial"|"unavailable"|"canceled"|"not_requested")).ok_or("invalid provider status")?;
 let reason=v.get("reason").and_then(V::as_str).filter(|s|!s.is_empty()&&s.len()<=96&&s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')).ok_or("invalid provider reason")?;
 if !matches!(status,"complete"|"not_requested"){allow=false;}
 reasons.insert(k,json!({"status":status,"reason":reason}));
 }
 Ok((allow,json!({"version":1,"all_requested_confirmed":allow,"sources":reasons})))
}

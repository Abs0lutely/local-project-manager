//! First archival type: ordinary ZIP containers observed by the one R4 stream.
//! Other archive and installer formats remain outside this slice.
use pandian_scanner::shallow_inventory::{EntryKind,InventoryEvent};
use serde_json::{json,Value};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
pub(crate) const POLICY:&str="shallow_zip_container_v1";
pub(crate) fn extension_hint(path:&str)->Option<&'static str>{
    let name=path.rsplit('/').next()?.to_ascii_lowercase();
    [(".zip","zip"),(".msix","msix_name"),(".appx","appx_name"),
     (".msixbundle","msix_bundle_name"),(".appxbundle","appx_bundle_name")]
        .iter().find_map(|(suffix,kind)|name.ends_with(suffix).then_some(*kind))
}
#[derive(Default)]
pub(crate) struct Collector {
    files:Vec<(String,u64)>,
    seen:usize,
    withheld:usize,
}
impl Collector{
    pub(crate) fn observe(&mut self,e:&InventoryEvent){
        let InventoryEvent::Entry(row)=e else{return};
        if row.kind!=EntryKind::File||extension_hint(&row.relative_path).is_none(){return}
        self.seen+=1;
        if let Some(size)=row.size_bytes{
            self.files.push((row.relative_path.clone(),size));
        }else{self.withheld+=1}
    }
    pub(crate) fn finish(mut self,root:&Path,identity:&Value,instance:&str)->Value{
        self.files.sort_unstable();
        let mut groups=BTreeMap::<String,Value>::new();
        let mut conflicted=BTreeSet::new();
        let mut unverified=0;
        let mut rejected=0;
        for (rel,size) in self.files{
            let Some(proof)=pandian_scanner::shallow_zip_format::observe(root,identity,instance,&rel,size) else {unverified+=1;continue};
            if proof["status"]=="rejected"{rejected+=1;continue}
            let Some(id)=proof["file_identity"]["file_id"].as_str()else{unverified+=1;continue};
            let id=id.to_owned();
            if conflicted.contains(&id){unverified+=1;continue}
            let alias=json!({"relative_path":rel,"name_hint":extension_hint(&rel)});
            if let Some(row)=groups.get_mut(&id){
                if row["proof"]!=proof{
                    unverified+=1+row["aliases"].as_array().map_or(0,Vec::len);
                    groups.remove(&id);conflicted.insert(id);
                }else{row["aliases"].as_array_mut().expect("collector array").push(alias);}
            }else{
                groups.insert(id,json!({"relative_path":rel,"proof":proof,"aliases":[alias]}));
            }
        }
        json!({"policy":POLICY,"root_identity":identity,"volume_instance":instance.to_ascii_lowercase(),
            "name_candidates":self.seen,"withheld":self.withheld,"unverified":unverified,"rejected":rejected,
            "items":groups.into_values().collect::<Vec<_>>()})
    }
}

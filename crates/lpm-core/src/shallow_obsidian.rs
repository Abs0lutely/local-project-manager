//! One vault candidate per ordinary .obsidian marker from the existing R4 stream.
use pandian_scanner::shallow_inventory::{EntryKind,InventoryEvent};
use serde_json::{json, Value};
use std::{collections::{BTreeMap,BTreeSet},path::Path};

pub(crate) const POLICY:&str="shallow_obsidian_vault_v1";

fn parent(path:&str)->&str{path.rsplit_once('/').map_or(".",|(p,_)|p)}
fn inside(path:&str,root:&str)->bool{root=="."||path.strip_prefix(root).is_some_and(|r|r.starts_with('/'))}
fn excluded(path:&str)->bool{
    path.split('/').any(|p|[".obsidian",".git","node_modules",".venv","venv","__pycache__","cache","caches"].iter().any(|name|p.eq_ignore_ascii_case(name)))
}
#[derive(Default)]
pub(crate) struct Collector{
    roots:BTreeMap<String,String>,
    notes:BTreeMap<String,(String,u64)>,
}
impl Collector {
    pub(crate) fn observe(&mut self,event:&InventoryEvent){
        let InventoryEvent::Entry(row)=event else{return};
        let name=row.relative_path.rsplit('/').next().unwrap_or("");
        let dir=parent(&row.relative_path);
        if row.kind==EntryKind::Directory&&name.eq_ignore_ascii_case(".obsidian")&&!excluded(dir) {
            self.roots.insert(dir.to_owned(),name.to_owned());
        } else if row.kind==EntryKind::File&&name.to_ascii_lowercase().ends_with(".md")
            &&!name.eq_ignore_ascii_case("README.md")&&!excluded(dir){
            if let Some(size)=row.size_bytes {
                let candidate=(row.relative_path.clone(),size);
                // One deterministic representative name per observed folder.
                self.notes.entry(dir.to_owned()).and_modify(|old|if candidate.0<old.0{*old=candidate.clone()}).or_insert(candidate);
            }
        }
    }
    pub(crate) fn finish(self,root:&Path,identity:&Value,instance:&str)->Option<Value>{self.finish_stoppable(root,identity,instance,None)}
 pub(crate) fn finish_stoppable(self,root:&Path,identity:&Value,instance:&str,stop:Option<&crate::volume_project_preview::ScanCancellation>)->Option<Value>{
        if self.roots.is_empty(){return None;}
        let mut notes=BTreeMap::<String,(String,u64)>::new();
        // Choose a representative note from the nearest visible vault; do not
        // use an inner distinct vault to prove an outer collection.
        for (_,note) in self.notes{
            if let Some(owner)=self.roots.keys().filter(|vault|inside(&note.0,vault)).max_by_key(|vault|if *vault=="." {0}else{vault.len()+1}){
                notes.entry(owner.clone()).and_modify(|prior|if note.0<prior.0{*prior=note.clone()}).or_insert(note);
            }
        }
        let name_candidates=self.roots.len();
        let mut items=Vec::new();let mut withheld=0;let mut seen=BTreeSet::new();
        for (path,marker) in self.roots{
   if crate::volume_project_preview::scan_requested(stop){return None;}
            let note=notes.get(&path).map(|(p,n)|(p.as_str(),*n));
            let Some(proof)=pandian_scanner::shallow_obsidian::observe(root,identity,instance,&path,&marker,note)else{
                withheld+=1;continue;
            };
            let Some(id)=proof["directory_identity"]["file_id"].as_str()else{withheld+=1;continue};
            if !seen.insert(id.to_owned()){withheld+=1;continue;}
            items.push(json!({"relative_root":path,"proof":proof}));
        }
        Some(json!({"policy":POLICY,"root_identity":identity,"volume_instance":instance.to_ascii_lowercase(),
            "name_candidates":name_candidates,"withheld":withheld,"items":items}))
    }
}

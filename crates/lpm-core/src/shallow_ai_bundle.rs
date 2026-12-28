//! R4 same-scan candidate projection for a narrow portable AI bundle layout.
use pandian_scanner::shallow_inventory::{EntryKind,InventoryEvent};
use serde_json::{json,Value};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
pub(crate) const POLICY:&str="shallow_ai_python_bundle_v1";
fn parent(path:&str)->&str{path.rsplit_once('/').map_or(".",|(p,_)|p)}
fn relative_to<'a>(path:&'a str,root:&str)->Option<&'a str>{if root=="."{Some(path)}else{path.strip_prefix(root)?.strip_prefix('/')}}
fn excluded(path:&str)->bool{path.split('/').any(|p|[".obsidian",".git","node_modules",".venv","venv","__pycache__","cache","caches","site-packages"].iter().any(|name|p.eq_ignore_ascii_case(name)))}
#[derive(Default)]pub(crate) struct Collector{
 launchers:BTreeMap<String,Vec<(String,u64)>>,
 members:BTreeMap<String,u64>,
 resource_dirs:BTreeSet<String>,
}
impl Collector{
 pub(crate)fn observe(&mut self,event:&InventoryEvent){
  let InventoryEvent::Entry(row)=event else{return};
  if excluded(&row.relative_path){return}
  if row.kind==EntryKind::Directory&&row.depth==4&&self.resource_dirs.len()<2048&&pandian_scanner::shallow_ai_bundle::resource_dir(&row.relative_path){
   self.resource_dirs.insert(row.relative_path.clone());return
  }
  if row.kind!=EntryKind::File{return}
  let Some(size)=row.size_bytes else{return};let path=&row.relative_path;
  let leaf=path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
  if leaf.ends_with(".bat")||leaf.ends_with(".cmd"){self.launchers.entry(parent(path).into()).or_default().push((leaf_path(path).to_owned(),size));}
  else if leaf.ends_with(".py")||leaf=="python.exe"||leaf=="ffmpeg.exe"||pandian_scanner::shallow_ai_bundle::model_resource_path(path){
   self.members.insert(path.clone(),size);
  }
 }
 pub(crate)fn finish(self,root:&Path,identity:&Value,instance:&str)->Option<Value>{self.finish_stoppable(root,identity,instance,None)}
 pub(crate)fn finish_stoppable(self,root:&Path,identity:&Value,instance:&str,stop:Option<&crate::volume_project_preview::ScanCancellation>)->Option<Value>{
  // Restrict even the bounded launcher read to roots with a seen bundled
  // interpreter in a descendant directory. Never probe all batch scripts.
  let roots:BTreeSet<_>=self.members.keys().filter(|p|p.rsplit('/').next().unwrap_or("").eq_ignore_ascii_case("python.exe"))
   .filter_map(|p| { let mut dir=parent(p); if dir=="."{return None}
    loop{dir=parent(dir);if self.launchers.contains_key(dir){return Some(dir.to_owned())}if dir=="."{break}}
    None }).collect();
  if roots.is_empty(){return None}
  let mut items=Vec::new();let mut withheld=0usize;let mut seen=BTreeSet::new();
  for base in &roots{
   if crate::volume_project_preview::scan_requested(stop){return None;}
   let mut launchers=self.launchers.get(base).cloned().unwrap_or_default();launchers.sort();
   let mut members=BTreeMap::new();let mut collision=BTreeSet::new();
   for (p,n) in &self.members{
    if let Some(rel)=relative_to(p,base){
     if roots.iter().any(|inner|inner!=base&&relative_to(inner,base).is_some()&&relative_to(p,inner).is_some()){continue;}
     let key=rel.to_ascii_lowercase();if members.insert(key.clone(),(rel.to_owned(),*n)).is_some(){collision.insert(key);}
    }
   }
   for key in collision{members.remove(&key);}
   let extra:Vec<String>=self.resource_dirs.iter().filter(|p|!roots.iter().any(|inner|inner!=base&&relative_to(inner,base).is_some()&&relative_to(p,inner).is_some())).filter_map(|p|relative_to(p,base)).filter(|p|!p.is_empty()).take(4).map(str::to_owned).collect();
   let Some(proof)=pandian_scanner::shallow_ai_bundle::observe(root,identity,instance,base,&launchers,&members,&extra)else{withheld+=1;continue};
   let Some(id)=proof["directory_identity"]["file_id"].as_str()else{withheld+=1;continue};
   if !seen.insert(id.to_owned()){withheld+=1;continue}
   items.push(json!({"relative_root":base,"proof":proof}));
  }
  Some(json!({"policy":POLICY,"root_identity":identity,"volume_instance":instance.to_ascii_lowercase(),"name_candidates":roots.len(),"withheld":withheld,"items":items}))
 }
}
fn leaf_path(path:&str)->&str{path.rsplit('/').next().unwrap_or("")}

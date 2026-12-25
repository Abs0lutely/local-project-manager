//! Registration candidate blocking; normalized path is not physical identity.
//! Ancestor/unique normal entry adjudication stays in nested_proof.
use super::*;
pub(crate) const MAX_CAPTURE:usize=32768;
pub(crate) const MAX_ROOT_ROWS:usize=512;
#[derive(Default)]
pub(crate) struct Index<'a>{pub buckets:BTreeMap<String,Vec<&'a RegistryFact>>,pub scoped:Vec<RegistryFact>,pub examined:usize,pub invalid:usize,pub unobserved:usize,pub overflow:bool,pub oversized:usize}
impl<'a> Index<'a>{
 pub fn build(root:&str,dirs:&BTreeSet<String>,facts:&'a [RegistryFact])->Self{
  let mut out=Self::default();if facts.len()>MAX_CAPTURE{out.overflow=true;return out}
  for fact in facts{out.examined+=1;let Some(k)=key(&fact.install_root)else{out.invalid+=1;continue};if !within(&k,root)||!dirs.contains(&k){out.unobserved+=1;continue}if !allowed_view(fact.view){out.invalid+=1;continue}out.buckets.entry(k).or_default().push(fact);out.scoped.push(fact.clone());}
  out.oversized=out.buckets.values().filter(|v|v.len()>MAX_ROOT_ROWS).count();out
 }
 pub fn exact(&self,p:&str)->Option<&[&'a RegistryFact]>{self.buckets.get(p).map(Vec::as_slice)}
}
fn distinct_dirs(dirs:&[ObservedDir])->BTreeMap<String,Option<&ObservedDir>>{let mut m=BTreeMap::new();for d in dirs{if let Some(k)=key(&d.path){if m.insert(k.clone(),Some(d)).is_some(){m.insert(k,None);}}}m}
pub(crate) fn verified_parents(request:&[ObservedDir],checked:&[ObservedDir])->BTreeMap<String,(String,String)>{
 let req=distinct_dirs(request);let cap=distinct_dirs(checked);let mut out=BTreeMap::new();
 for (key,d) in req {let Some(d)=d else{continue};let Some(Some(c))=cap.get(&key)else{continue};if token(&d.volume_id)&&token(&d.file_id)&&d.volume_id==c.volume_id&&d.file_id==c.file_id{out.insert(key,(d.volume_id.clone(),d.file_id.clone()));}}
 let mut identities=BTreeMap::new();for identity in out.values(){*identities.entry(identity.clone()).or_insert(0usize)+=1;}
 out.retain(|_,id|identities.get(id)==Some(&1));out
}

//! Read-only lexical navigation of the formal deployment ledger.
//! No filesystem lookup, scan, alias resolution, launch, or new asset/owner.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const LIMIT:usize=20_000;
const BYTE_BUDGET:usize=16*1024*1024;
fn bad()->CoreError{err("ERR_VALIDATION","只接受登记位置目录、历史选项、分页和台账修订号")}
fn budget()->CoreError{err("ERR_READ_BUDGET","登记位置超出本次完整查询预算；没有返回可能误导的部分计数")}
fn under(child:&str,parent:&str)->bool{
 child==parent||child.strip_prefix(parent).is_some_and(|tail|if parent.ends_with('/') {!tail.is_empty()}else{tail.starts_with('/')})
}
fn root(path:&str)->&str{if path.as_bytes().get(1)==Some(&b':'){&path[..3]}else{"/"}}
fn parent(path:&str)->Option<String>{
 let r=root(path);if path==r{return None}
 let idx=path.rfind('/')?;Some(if idx+1==r.len(){r.into()}else{path[..idx].into()})
}
fn child_dir(folder:&str,base:Option<&str>)->Option<String>{
 let Some(base)=base else{return Some(root(folder).into())};
 if folder==base||!under(folder,base){return None}
 let tail=folder.strip_prefix(base)?.trim_start_matches('/');
 let part=tail.split('/').next().filter(|v|!v.is_empty())?;
 Some(format!("{}{part}",if base.ends_with('/') {base.to_owned()}else{format!("{base}/")}))
}
fn prefix_at(folder:&str,target:&str)->Option<String>{
 let r=root(folder);let tr=root(target);
 if r!=tr{return None}
 let target_depth=target[tr.len()..].split('/').filter(|x|!x.is_empty()).count();
 let parts=folder[r.len()..].split('/').filter(|x|!x.is_empty()).collect::<Vec<_>>();
 if parts.len()<target_depth{return None}
 Some(format!("{r}{}",parts[..target_depth].join("/")))
}
#[derive(Default)]
struct Group{assets:BTreeSet<String>,deployments:usize}
struct Row{asset:String,name:String,kind:String,archive:String,child:bool,loc:Option<Value>,key:Option<String>,folder:Option<String>,volume:Option<String>,fid:Option<String>,why:Option<&'static str>}
fn row(c:&Connection,archived:bool)->R<Vec<Row>>{
 let mut q=c.prepare("SELECT a.id,a.display_name,a.kind,a.archive_status,
 EXISTS(SELECT 1 FROM asset_relations r WHERE r.target_asset_id=a.id AND r.relation_type IN ('parent_child','bundled_component')),
 d.id,d.label,d.root_path,d.canonical_path,d.delivery_form,d.health_status,d.version,d.is_archived,d.is_preferred,d.volume_id,d.root_dir_file_id,
 (SELECT count(*) FROM entrypoints e WHERE e.deployment_id=d.id),
 (SELECT count(*) FROM entrypoints e WHERE e.deployment_id=d.id AND e.requires_review=1)
 FROM assets a LEFT JOIN deployments d ON d.asset_id=a.id AND (?1 OR d.is_archived=0)
 WHERE ?1 OR a.archive_status='active' ORDER BY a.id,d.id LIMIT 20001")?;
 let mut rows=q.query([archived])?;let mut result=Vec::new();let mut bytes=0usize;
 while let Some(r)=rows.next()?{
  let asset:String=r.get(0)?;let name:String=r.get(1)?;let kind:String=r.get(2)?;let archive:String=r.get(3)?;let child:bool=r.get(4)?;
  let did:Option<String>=r.get(5)?;let mut v=Row{asset,name,kind,archive,child,loc:None,key:None,folder:None,volume:None,fid:None,why:Some("no_registered_deployment")};
  bytes=bytes.saturating_add(v.asset.len()+v.name.len()+v.kind.len()+v.archive.len());
  if let Some(id)=did{
   let label:String=r.get(6)?;let root_path:Option<String>=r.get(7)?;let canonical:Option<String>=r.get(8)?;let form:String=r.get(9)?;let health:String=r.get(10)?;let version:Option<String>=r.get(11)?;let archived:bool=r.get(12)?;let preferred:bool=r.get(13)?;
   v.volume=r.get(14)?;v.fid=r.get(15)?;
   for s in [root_path.as_deref(),canonical.as_deref(),Some(&label),Some(&form),version.as_deref(),v.volume.as_deref(),v.fid.as_deref()].into_iter().flatten(){bytes=bytes.saturating_add(s.len());}
   let rk=root_path.as_deref().and_then(crate::locate::key);let ck=canonical.as_deref().and_then(crate::locate::key);
   // Both local path descriptions, if supplied, must agree exactly after
   // syntax-only separator normalization. No guessed volume/Unicode aliases.
   let (path,basis)=match (&root_path,&canonical,&rk,&ck){
    (Some(_),Some(_),Some(a),Some(b)) if a==b=>(Some(a.clone()),"both_agree"),
    (Some(_),None,Some(a),None)=>(Some(a.clone()),"root_only"),
    (None,Some(_),None,Some(b))=>(Some(b.clone()),"canonical_only"),
    _=>(None,"unverified_path"),
   };
   v.why=if path.is_none(){Some("unverified_path")}else{None};
   v.folder=path.as_deref().and_then(|p|if form=="single_file"{parent(p)}else{Some(p.into())});
   if v.folder.is_none(){v.why=Some("unverified_path")}
   v.key=path;
   v.loc=Some(json!({"deployment_id":id,"label":label,"root_path":root_path.filter(|_|rk.is_some()),"canonical_path":canonical.filter(|_|ck.is_some()),
     "path_basis":basis,"version":version,"health_status":health,"delivery_form":form,"archived":archived,"preferred":preferred,
     "entry_count":r.get::<_,i64>(16)?,"review_required_count":r.get::<_,i64>(17)?,"identity_recorded":v.volume.as_deref().is_some_and(|x|!x.is_empty())&&v.fid.as_deref().is_some_and(|x|!x.is_empty()),
     "current_availability_verified":false,"historical":true}));
  }
  result.push(v);if result.len()>LIMIT||bytes>BYTE_BUDGET{return Err(budget())}
 }
 // The same lexical location can refer to different media/objects over time.
 // Contradictory known physical identities get an unlocated/ambiguous bucket.
 let mut known:BTreeMap<String,BTreeSet<(String,String)>>=BTreeMap::new();
 let mut volumes:BTreeMap<String,BTreeSet<String>>=BTreeMap::new();
 for r in &result{if let (Some(p),Some(vol))=(&r.key,&r.volume){if !vol.is_empty(){
   volumes.entry(p.clone()).or_default().insert(vol.clone());
   if let Some(fid)=r.fid.as_ref().filter(|f|!f.is_empty()){known.entry(p.clone()).or_default().insert((vol.clone(),fid.clone()));}
 }}}
 for r in &mut result{if r.key.as_ref().is_some_and(|k|known.get(k).is_some_and(|x|x.len()>1)||volumes.get(k).is_some_and(|x|x.len()>1)){r.folder=None;r.why=Some("conflicting_registered_identity");}}
 // Separate deployment rows with same physical identity but different recorded
 // path spellings remain separate, never merge asset IDs or assert availability.
 let mut aliases:BTreeMap<(String,String),BTreeSet<String>>=BTreeMap::new();
 for r in &result{if let (Some(k),Some(v),Some(f))=(&r.key,&r.volume,&r.fid){if !v.is_empty()&&!f.is_empty(){aliases.entry((v.clone(),f.clone())).or_default().insert(k.clone());}}}
 for r in &mut result{if let Some(l)=&mut r.loc{l["path_issue"]=json!(r.why);l["potential_recorded_alias"]=json!(r.volume.as_ref().zip(r.fid.as_ref()).is_some_and(|(v,f)|aliases.get(&(v.clone(),f.clone())).is_some_and(|a|a.len()>1)));}}
 Ok(result)
}
fn paging(p:&Value,k:&str,default:u64,max:u64)->R<usize>{
 match p.get(k){None=>Ok(default as usize),Some(v)=>v.as_u64().filter(|x|(1..=max).contains(x)).map(|x|x as usize).ok_or_else(bad)}
}
pub fn browse(c:&Connection,p:&Value)->R<Value>{
 let m=p.as_object().ok_or_else(bad)?;if m.keys().any(|k|!["directory","unlocated","include_archived","page","page_size","directory_page","expected_revision"].contains(&k.as_str())){return Err(bad())}
 let field_bool=|k:&str|->R<bool>{match p.get(k){None=>Ok(false),Some(v)=>v.as_bool().ok_or_else(bad)}};
 let unlocated=field_bool("unlocated")?;let include_archived=field_bool("include_archived")?;
 let directory=match p.get("directory"){None|Some(Value::Null)=>None,Some(v)=>Some(v.as_str().and_then(crate::locate::key).ok_or_else(bad)?)};
 if unlocated&&directory.is_some(){return Err(bad())}
 let page=paging(p,"page",1,1000000)?;let size=paging(p,"page_size",20,100)?;let dirpage=paging(p,"directory_page",1,1000000)?;
 let t=c.unchecked_transaction()?;let rev:i64=t.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 if let Some(v)=p.get("expected_revision"){if v.as_i64()!=Some(rev){return Err(err("ERR_STALE_REVISION","登记位置已改变，请刷新后继续浏览"))}}
 let data=row(&t,include_archived)?;
 let mut found:BTreeMap<(String,String),Vec<&Row>>=BTreeMap::new();let mut dirs:BTreeMap<String,Group>=BTreeMap::new();let mut unknown=BTreeSet::new();let mut unknown_deps=0usize;let mut hint=false;
 let mut allcounts:BTreeMap<&str,usize>=BTreeMap::new();
 for r in &data{
  if r.loc.is_some(){*allcounts.entry(&r.asset).or_default()+=1;}
  if r.folder.is_none(){unknown.insert(&r.asset);unknown_deps+=usize::from(r.loc.is_some());}
  if let Some(dir)=&directory{if let Some(pre)=r.folder.as_deref().and_then(|f|prefix_at(f,dir)){
    if crate::locate::spelling_hint(&pre,dir){hint=true;}
  }}
  let matched=if unlocated{r.folder.is_none()}else if let Some(dir)=&directory{r.folder.as_deref().is_some_and(|f|under(f,dir))}else{true};
  if !matched{continue}
  found.entry((r.name.clone(),r.asset.clone())).or_default().push(r);
  if !unlocated{if let Some(child)=r.folder.as_deref().and_then(|f|child_dir(f,directory.as_deref())){
    let g=dirs.entry(child).or_default();g.assets.insert(r.asset.clone());g.deployments+=usize::from(r.loc.is_some());
  }}
 }
 let count=found.len();let main=found.values().filter(|v|!v[0].child&&v[0].archive=="active").count();
 let children=found.values().filter(|v|v[0].child&&v[0].archive=="active").count();
 let archived_assets=found.values().filter(|v|v[0].archive!="active").count();
 let dep_count=found.values().flatten().filter(|v|v.loc.is_some()).count();let dir_count=dirs.len();
 let items:Vec<_>=found.into_iter().skip((page-1).saturating_mul(size)).take(size).map(|((name,id),rs)|{
   let r=rs[0];let locs:Vec<_>=rs.iter().filter_map(|x|x.loc.clone()).collect();
   json!({"asset_id":id,"display_name":name,"kind":r.kind,"archive_status":r.archive,"is_formal_child":r.child,
    "matching_deployment_count":locs.len(),"all_deployment_count":allcounts.get(id.as_str()).copied().unwrap_or(0),
    "deployments":locs.iter().take(20).collect::<Vec<_>>(),"deployments_truncated":locs.len()>20,
    "no_registered_deployment":locs.is_empty()})
 }).collect();
 let directories:Vec<_>=dirs.into_iter().skip((dirpage-1).saturating_mul(size)).take(size).map(|(path,g)|json!({"directory":path,"unique_assets":g.assets.len(),"deployment_count":g.deployments})).collect();
 t.commit()?;
 Ok(json!({"revision":rev,"directory":directory,"parent_directory":directory.as_deref().and_then(parent),"unlocated":unlocated,"include_archived":include_archived,
 "status":if count==0&&hint{"spelling_unverified"}else if count==0{"empty"}else{"recorded"},"case_variant_not_merged":hint,
 "total_assets_in_view":count,"total_main_assets":main,"total_child_assets":children,"total_archived_assets":archived_assets,"total_matching_deployments":dep_count,
 "unlocated_assets":unknown.len(),"unlocated_deployments":unknown_deps,"page":page,"page_size":size,"directory_page":dirpage,"total_directories":dir_count,
 "items":items,"directories":directories,"basis":"registered_lexical_locations_only","current_availability_verified":false,"filesystem_access":false,"scanned":false,"main_count_not_modified":true}))
}

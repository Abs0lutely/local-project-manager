//! Bounded read-only navigation through file identities already in the selected
//! scan. A directory here is just a path prefix, never an inferred software owner.
use super::*;
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub(super) struct Query{
 session_id:String, root_id:String, expected_revision:i64,
 #[serde(default)] relative_folder:Option<String>,#[serde(default)] include_local_labels:bool,
 #[serde(default="default_page")] page:usize, #[serde(default="default_size")] page_size:usize,
}
fn hex(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn parent(path:&str)->&str{path.rsplit_once('/').map_or(".",|x|x.0)}
fn version(s:&str)->Option<[u16;4]>{
 let mut out=[0;4];let mut n=0;for (k,v) in s.split('.').enumerate(){
 if k>=4||v.is_empty()||!v.bytes().all(|x|x.is_ascii_digit()){return None}out[k]=v.parse().ok()?;n+=1;}
 (n>0).then_some(out)
}
fn nearby_versions(a:&str,av:&Value,b:&str,bv:&Value)->bool{
 let (p,q)=(parent(a),parent(b));
 let named=|d:&str,v:&Value|d!="."&&version(d.rsplit('/').next().unwrap()).is_some_and(|n|Some(n)==version(text(v,"version")));
 p!=q&&((parent(p)==q&&named(p,av))||(parent(q)==p&&named(q,bv))||
 (parent(p)==parent(q)&&named(p,av)&&named(q,bv)))
 &&a.rsplit('/').next().unwrap().eq_ignore_ascii_case(b.rsplit('/').next().unwrap())
}
pub(super) fn read(c:&Connection,p:Query,revision:i64)->Result<Value>{
 let offset=pages(p.page,p.page_size)?;require_rev(Some(p.expected_revision),revision)?;
 let(s,r,_)=context(c,&p.session_id,Some(&p.root_id))?;let r=r.ok_or_else(||err("ERR_SCOPE_UNAVAILABLE"))?;
 let labels=p.include_local_labels&&!r.anonymous;
 let latest:Option<String>=c.query_row("SELECT s.id FROM scan_sessions s WHERE EXISTS(SELECT 1 FROM scan_coverage g WHERE g.root_id=? AND g.scan_id=s.id) ORDER BY s.rowid DESC LIMIT 1",[&r.id],|q|q.get(0)).optional().map_err(db)?;
 let reviewable=labels&&r.enabled&&r.last.as_deref()==Some(s.id.as_str())&&latest.as_deref()==Some(s.id.as_str())&&s.advanced==Some(true)&&s.status=="completed";let folder=p.relative_folder.as_deref().unwrap_or(".");
 if !rel(folder)||folder.len()>2048||folder!="."&&!labels{return Err(err("ERR_VALIDATION"))}
 let mut out=json!({"root_id":r.id,"session_id":s.id,"revision":revision,"state":"unavailable","scope_complete":s.filesystem_coverage_complete,"baseline_advanced":s.advanced,"total_rows":null,"page":p.page,"items":[],"can_register":false,"can_execute":false,"selected_primary":null,"ownership_verified":false,"basis":"historical_physical_observation_not_verified_entry"});
 let vol:Option<String>=c.query_row("SELECT volume_id FROM scan_roots WHERE id=?1",[&r.id],|q|q.get(0)).map_err(db)?;
 let Some(vol)=vol.filter(|x|token(x)) else{return Ok(out)};
 let (n,raw):(Option<i64>,Option<String>)=c.query_row("SELECT n,CASE WHEN n<=1100000 THEN v END FROM (SELECT v,length(CAST(v AS BLOB)) n FROM (SELECT json_extract(summary_json,'$.manual_observations_v52') v FROM scan_sessions WHERE id=?1))",[&s.id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
 if n.is_none(){return Ok(out)}
 let receipt=object(&raw.ok_or_else(||err("ERR_READ_BUDGET"))?,1100000)?;
 if receipt["state"]=="unavailable"{return Ok(out)}
 let items=receipt["items"].as_array().filter(|v|v.len()<=4096).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
 if !matches!(receipt["state"].as_str(),Some("complete"|"partial")){return Err(err("ERR_READ_INCOMPATIBLE"))}
 // This is not the native registry proof: only optional local metadata
 // observed through a bounded pinned handle in this original scan.
 let pe_raw:Option<String>=c.query_row("SELECT CASE WHEN length(CAST(v AS BLOB))<=1048576 THEN v END FROM (SELECT json_extract(summary_json,'$.scoped_pe_v117') v FROM scan_sessions WHERE id=?1)",[&s.id],|r|r.get(0)).map_err(db)?;
 let pe=pe_raw.map(|s|object(&s,1048576)).transpose()?.unwrap_or(Value::Null);
 let mut meta=BTreeMap::<&str,&Value>::new();
 let observed:BTreeMap<_,_>=items.iter().filter_map(|v|Some((v["path"].as_str()?,&v["identity"]))).collect();
 if !pe.is_null(){
  let list=pe["items"].as_array().filter(|v|v.len()<=128).ok_or_else(||err("ERR_READ_INCOMPATIBLE"))?;
  for row in list{
   let p=text(row,"path");if !rel(p)||!p.to_ascii_lowercase().ends_with(".exe")||!observed.get(p).is_some_and(|i|**i==row["identity"])||["product","publisher","version"].iter().any(|k|!row[*k].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)))||version(text(row,"version")).is_none()||meta.insert(p,row).is_some(){return Err(err("ERR_READ_INCOMPATIBLE"))}
  }
  out["local_pe_coverage"]=json!({"state":pe["state"],"eligible":pe["eligible"],"attempted":pe["attempted"],"usable":meta.len(),"bytes_read":pe["bytes_read"],"authenticated_publisher":false});
 }
 let prefix=if folder=="."{String::new()}else{format!("{folder}/")};
 let mut dirs=BTreeMap::<&str,usize>::new();let mut files=BTreeMap::new();let mut paths=BTreeSet::new();
 for v in items{
  let path=text(v,"path");let fid=text(&v["identity"],"file_id");
  if !rel(path)||path=="."||path.len()>2048||!paths.insert(path)||v["identity"]["volume_id"]!=vol||!token(fid)||!hex(text(v,"decision_evidence_digest")){return Err(err("ERR_READ_INCOMPATIBLE"))}
  let leaf=path.rsplit('/').next().unwrap();let Some((_,ext))=leaf.rsplit_once('.') else{continue};
  let typ=match ext.to_ascii_lowercase().as_str(){"exe"=>"executable","bat"|"cmd"|"ps1"|"sh"=>"script",_=>continue};
  let Some(tail)=path.strip_prefix(&prefix)else{continue};
  if let Some((first,_))=tail.split_once('/'){*dirs.entry(first).or_default()+=1;continue}
  // Identity is bound to this file, path and scan; the opaque key is not an action token.
  let key=hash(&json!(["entry_lead_v116",r.id,s.id,path,vol,fid]).to_string());
  let id=format!("manual-{}",hash(&format!("manual-target:{}|{}",s.id,path)));
  if v["id"]!=id{return Err(err("ERR_READ_INCOMPATIBLE"))}
  let mut row=json!({"row_type":"observed_file","key":key,"format":typ,"label":labels.then_some(leaf),"entry_role":"unknown","manual_target":reviewable.then_some(id)});
  if labels{if let Some(m)=meta.get(path){
   let others=meta.iter().filter(|(other,b)|nearby_versions(path,m,other,b)&&m["identity"]!=b["identity"]&&m["product"]==b["product"]&&m["publisher"]==b["publisher"]&&version(text(m,"version"))!=version(text(b,"version"))).map(|(other,b)|json!({"relative_file":other,"version":b["version"]})).collect::<Vec<_>>();
   let count=others.len();
   row["local_pe"]=json!({"product":m["product"],"publisher":m["publisher"],"version":m["version"],"basis":"local_embedded_version_resource","authenticated_publisher":false,"possible_version_paths":others.into_iter().take(8).collect::<Vec<_>>(),"possible_version_path_count":count,"version_relation_verified":false});
  }}
  files.insert(leaf,row);
 }
 if folder!="."&&files.is_empty()&&dirs.is_empty(){return Err(err("ERR_NOT_FOUND"))}
 // Show direct file leads before navigation folders. Neither order implies a preferred entry.
 let rows=files.values().cloned().chain(dirs.iter().map(|(name,count)|{
  let q=format!("{prefix}{name}");json!({"row_type":"folder","key":hash(&json!(["entry_lead_folder_v116",r.id,s.id,q]).to_string()),"label":labels.then_some(*name),"relative_folder":labels.then_some(&q),"observed_descendant_file_paths":count})})).skip(offset).take(p.page_size).collect::<Vec<_>>();
 out["state"]=json!(if receipt["state"]=="partial"||s.filesystem_coverage_complete!=Some(true){"partial"}else{"recorded"});
 out["items"]=json!(rows);out["direct_file_paths"]=json!(files.len());out["folder_count"]=json!(dirs.len());out["total_rows"]=json!(files.len()+dirs.len()); Ok(out)
}

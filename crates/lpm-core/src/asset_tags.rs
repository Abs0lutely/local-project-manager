//! Personal tags are additive metadata, not ownership, scan scope or file mutations.
//! Explicit stable IDs, row/global revision fencing, exact preview and atomic batch undo.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
const MAX_SELECTED:usize=100;
const MAX_ROWS:usize=20_000;
const MAX_BYTES:usize=16*1024*1024;
const PREVIEW_BUDGET:usize=400*1024;
const FORMAT:&str="bulk_asset_tags_v94b";
fn bad()->CoreError{err("ERR_VALIDATION","请选择明确的已登记项目、有效标签及修订号；每次最多100项")}
fn stale()->CoreError{err("ERR_STALE_REVISION","台账或本次所选项目已改变；未覆盖新备注或标签，请刷新重新选择")}
fn budget()->CoreError{err("ERR_READ_BUDGET","标签记录超过完整查询预算，未返回部分统计；请缩小批量选择")}
fn keys(p:&Value,allowed:&[&str])->R<()>{if p.as_object().is_none_or(|m|m.keys().any(|x|!allowed.contains(&x.as_str()))){return Err(bad())}Ok(())}
fn rev(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
fn uid()->R<String>{scan_jobs::fresh_id()}
fn token(x:&str)->bool{!x.is_empty()&&x.len()<=128&&x.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'))}
fn normalize(v:&Value)->R<String>{pandian_m1_library_query::normalize_tag(v).map_err(|_|bad())}
/// Preserve every untouched byte of legacy metadata. Noncanonical tags are
/// withheld rather than silently normalizing or erasing an old personal label.
fn existing(raw:&str)->R<Vec<String>>{
 if raw.len()>8*1024{return Err(bad())}
 let v:Value=serde_json::from_str(raw).map_err(|_|err("ERR_DB_INCOMPATIBLE","旧标签格式无法读取"))?;
 let out=pandian_m1_library_query::normalize_asset_tags(&v).map_err(|_|err("ERR_VALIDATION","旧标签需先逐项核对；不会自动改写"))?;
 if json!(out)!=v{return Err(err("ERR_VALIDATION","旧标签含不一致内容；不会批量覆盖"))}Ok(out)
}
fn tag_key(t:&str)->String{t.to_ascii_lowercase()}
fn digest(v:&Value)->String{format!("{:x}",Sha256::digest(v.to_string().as_bytes()))}
fn bump(c:&Connection,r:i64)->R<i64>{let next=r.checked_add(1).ok_or_else(stale)?;if c.execute("UPDATE catalog_meta SET global_revision=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?",params![next,r])?!=1{return Err(stale())}Ok(next)}
fn summary_sql(where_clause:&str)->String{
 format!("SELECT a.id,a.display_name,a.kind,a.archive_status,a.revision,a.tags_json,
 (SELECT count(*) FROM deployments d WHERE d.asset_id=a.id AND d.is_archived=0),
 (SELECT count(*) FROM deployments d WHERE d.asset_id=a.id),
 (SELECT count(DISTINCT r.source_asset_id) FROM asset_relations r WHERE r.target_asset_id=a.id AND r.relation_type IN ('parent_child','bundled_component')),
 (SELECT p.display_name FROM asset_relations r JOIN assets p ON p.id=r.source_asset_id WHERE r.target_asset_id=a.id AND r.relation_type IN ('parent_child','bundled_component') ORDER BY p.id LIMIT 1)
 FROM assets a WHERE {where_clause}")
}
struct Item{id:String,name:String,kind:String,archive:String,revision:i64,raw:String,deps:i64,all_deps:i64,parents:i64,parent:Option<String>}
fn item(r:&rusqlite::Row<'_>)->rusqlite::Result<Item>{Ok(Item{id:r.get(0)?,name:r.get(1)?,kind:r.get(2)?,archive:r.get(3)?,revision:r.get(4)?,raw:r.get(5)?,deps:r.get(6)?,all_deps:r.get(7)?,parents:r.get(8)?,parent:r.get(9)?})}
fn public(i:&Item,tags:Option<&[String]>)->Value{
 json!({"asset_id":i.id,"display_name":i.name,"kind":i.kind,"archive_status":i.archive,"asset_revision":i.revision,"tags":tags,"tags_readable":tags.is_some(),"active_deployment_count":i.deps,
 "all_deployment_count":i.all_deps,"is_formal_child":i.parents>0,"parent_count":i.parents,"parent_name":i.parent})
}
fn pagination(p:&Value,k:&str,default:usize,max:u64)->R<usize>{
 match p.get(k){None=>Ok(default),Some(v)=>v.as_u64().filter(|n|(1..=max).contains(n)).map(|n|n as usize).ok_or_else(bad)}
}
#[derive(Default)]
struct Counts{spellings:BTreeSet<String>,assets:usize,main:usize,children:usize,archived:usize}
pub fn view(data:&Path,p:&Value)->R<Value>{
 keys(p,&["tag","query","include_archived","page","page_size","group_page","expected_revision"])?;
 let query=match p.get("query"){None=>String::new(),Some(v)=>v.as_str().filter(|s|s.len()<=256&&!s.chars().any(char::is_control)).ok_or_else(bad)?.trim().to_lowercase()};
 let include_archived=match p.get("include_archived"){None=>false,Some(v)=>v.as_bool().ok_or_else(bad)?};
 let tag=match p.get("tag"){None|Some(Value::Null)=>None,Some(v)=>Some(normalize(v)?)};
 let filter=tag.as_deref().map(tag_key);
 let page=pagination(p,"page",1,1000000)?;let size=pagination(p,"page_size",20,100)?;let gp=pagination(p,"group_page",1,1000000)?;
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let r=rev(&t)?;
 if let Some(expected)=p.get("expected_revision"){if expected.as_i64()!=Some(r){return Err(stale())}}
 let mut q=t.prepare(&summary_sql("?1 OR a.archive_status='active' ORDER BY a.display_name COLLATE NOCASE,a.id LIMIT 20001"))?;
 let mut rows=q.query([include_archived])?;
 let mut groups=BTreeMap::<String,Counts>::new();let mut selected=Vec::new();let mut main=0usize;let mut child=0usize;let mut archived=0usize;let mut total=0usize;let mut count=0usize;let mut bytes=0usize;let mut unknown=0usize;
 while let Some(row)=rows.next()?{
  let i=item(row)?;count+=1;bytes=bytes.saturating_add(i.id.len()+i.name.len()+i.raw.len()+i.parent.as_deref().map_or(0,str::len));
  if count>MAX_ROWS||bytes>MAX_BYTES{return Err(budget())}
  let tags=existing(&i.raw).ok();
  if tags.is_none(){unknown+=1}
  for label in tags.as_ref().into_iter().flatten(){
   let key=tag_key(label);let g=groups.entry(key).or_default();g.spellings.insert(label.clone());g.assets+=1;
   if i.archive!="active"{g.archived+=1}else if i.parents>0{g.children+=1}else{g.main+=1}
  }
  if filter.as_ref().is_some_and(|key|!tags.as_ref().is_some_and(|v|v.iter().any(|x|tag_key(x)==*key)))||(!query.is_empty()&&!i.name.to_lowercase().contains(&query)){continue}
  if i.archive!="active"{archived+=1}else if i.parents>0{child+=1}else{main+=1}
  if total>=(page-1)*size&&selected.len()<size{selected.push(public(&i,tags.as_deref()))}total+=1;
 }
 let gn=groups.len();let group_items:Vec<_>=groups.into_iter().skip((gp-1)*size).take(size).map(|(key,g)|json!({"tag_key":key,"display_tag":g.spellings.iter().next(),"spelling_count":g.spellings.len(),
 "unique_assets":g.assets,"main_assets":g.main,"child_assets":g.children,"archived_assets":g.archived})).collect();
 drop(rows);drop(q);t.commit()?;
 Ok(json!({"revision":r,"tag":tag,"query":query,"include_archived":include_archived,"page":page,"page_size":size,"group_page":gp,"total_groups":gn,"groups":group_items,
 "items":selected,"total_assets_in_view":total,"total_main_assets":main,"total_child_assets":child,"total_archived_assets":archived,"unreadable_tag_assets":unknown,
 "label_only":true,"filesystem_access":false,"owner_inferred":false,"scanned":false}))
}
struct Change{item:Item,before:Vec<String>,after:Vec<String>}
struct Plan{revision:i64,operation:String,tag:String,changes:Vec<Change>,digest:String}
fn plan(c:&Connection,p:&Value)->R<Plan>{
 let r=p["expected_revision"].as_i64().filter(|x|*x>0&&*x<i64::MAX).ok_or_else(bad)?;
 if rev(c)?!=r{return Err(stale())}
 let op=p["operation"].as_str().filter(|x|matches!(*x,"add"|"remove")).ok_or_else(bad)?;
 let label=normalize(&p["tag"])?;let key=tag_key(&label);
 let selected=p["assets"].as_array().filter(|x|!x.is_empty()&&x.len()<=MAX_SELECTED).ok_or_else(bad)?;
 let mut ids=BTreeMap::new();
 for v in selected{
  if v.as_object().is_none_or(|x|x.len()!=2||x.keys().any(|k|!["asset_id","asset_revision"].contains(&k.as_str()))){return Err(bad())}
  let id=v["asset_id"].as_str().filter(|x|token(x)).ok_or_else(bad)?;
  let ver=v["asset_revision"].as_i64().filter(|x|*x>0&&*x<i64::MAX).ok_or_else(bad)?;
  if ids.insert(id.to_owned(),ver).is_some(){return Err(bad())}
 }
 let mut q=c.prepare(&summary_sql("a.id=?1"))?;let mut changes=Vec::new();let mut claims=Vec::new();let mut bytes=0usize;
 for (id,expected) in ids{
   let v=q.query_row([&id],item).optional()?.ok_or_else(stale)?;
   if v.revision!=expected{return Err(stale())}
   let before=existing(&v.raw)?;let mut after=before.clone();
   if op=="add"{
     if !before.iter().any(|s|tag_key(s)==key){if before.len()>=32{return Err(err("ERR_VALIDATION","有已选项目达到32标签上限；整批未修改"))}after.push(label.clone());}
   }else{after.retain(|x|tag_key(x)!=key)}
   let evidence=json!({"asset":public(&v,Some(&before)),"raw_before":v.raw,"after":after});
   bytes=bytes.saturating_add(evidence.to_string().len());if bytes>PREVIEW_BUDGET{return Err(budget())}
   claims.push(evidence);changes.push(Change{item:v,before,after});
 }
 let hash=digest(&json!([FORMAT,r,op,label,claims]));
 Ok(Plan{revision:r,operation:op.into(),tag:label,changes,digest:hash})
}
fn result(plan:&Plan)->Value{
 let changed=plan.changes.iter().filter(|c|c.before!=c.after).count();
 json!({"expected_revision":plan.revision,"operation":plan.operation,"tag":plan.tag,"selected_count":plan.changes.len(),"changed_count":changed,
 "unchanged_count":plan.changes.len()-changed,"affected_registered_deployments":plan.changes.iter().map(|c|c.item.all_deps).sum::<i64>(),
 "changed_registered_deployments":plan.changes.iter().filter(|c|c.before!=c.after).map(|c|c.item.all_deps).sum::<i64>(),
 "items":plan.changes.iter().map(|c|json!({"asset":public(&c.item,Some(&c.before)),"before":c.before,"after":c.after,"changed":c.before!=c.after})).collect::<Vec<_>>(),
 "digest":plan.digest,"only_personal_tags":true,"files_modified":false,"owners_modified":false})
}
pub fn preview(data:&Path,p:&Value)->R<Value>{
 keys(p,&["assets","tag","operation","expected_revision"])?;let c=connection(data,false)?;let t=c.unchecked_transaction()?;Ok(result(&plan(&t,p)?))
}
pub fn apply(data:&Path,p:&Value)->R<Value>{
 keys(p,&["assets","tag","operation","expected_revision","digest","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","必须先预览并明确确认只修改所选项目的标签"))}
 let c=connection(data,false)?;let t=c.unchecked_transaction()?;let pre=plan(&t,p)?;
 if p["digest"]!=pre.digest{return Err(stale())}
 let count=pre.changes.iter().filter(|x|x.before!=x.after).count();
 if count==0{return Ok(json!({"changed_count":0,"selected_count":pre.changes.len(),"global_revision":pre.revision,"batch_id":null,"disk_mutation":false}))}
 drop(t);drop(c);
 let restore=catalog_snapshot(data,true)?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let fresh=plan(&t,p)?;
 if fresh.digest!=pre.digest||p["digest"]!=fresh.digest{return Err(stale())}
 let exact:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM restore_points p JOIN backup_records b ON p.id=b.id AND p.snapshot_path=b.target_path WHERE p.id=? AND b.backup_scope='catalog' AND b.size_bytes>0 AND json_extract(b.manifest_json,'$.managed_snapshot')=1 AND json_extract(b.manifest_json,'$.catalog_revision')=?)",params![restore,fresh.revision],|r|r.get(0))?;
 if !exact{return Err(stale())}
 let mut changed=Vec::new();
 for c in fresh.changes.iter().filter(|x|x.before!=x.after){
  let after=json!(c.after).to_string();let expected=c.item.revision;
  if t.execute("UPDATE assets SET tags_json=?,revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND revision=? AND tags_json=? AND revision<9223372036854775807",
    params![after,c.item.id,expected,c.item.raw])?!=1{return Err(stale())}
  changed.push(json!({"asset_id":c.item.id,"previous_raw":c.item.raw,"after":after,"after_revision":expected+1}));
 }
 let next=bump(&t,fresh.revision)?;let batch=uid()?;
 t.execute("INSERT INTO review_batches(id,before_global_revision,after_global_revision,undo_payload_json,created_at) VALUES(?,?,?,?,datetime('now'))",params![batch,fresh.revision,next,json!({"operation":FORMAT,"restore_point_id":restore,"changes":changed}).to_string()])?;
 t.execute("INSERT INTO operation_journal(id,operation_type,restore_point_id,step_index,status,detail_json,created_at,updated_at) VALUES(?,'assets.tags_apply',?,1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,restore,json!({"batch_id":batch,"changed_count":changed.len(),"disk_mutation":false}).to_string()])?;
 t.commit()?;
 Ok(json!({"batch_id":batch,"selected_count":fresh.changes.len(),"changed_count":changed.len(),"global_revision":next,"restore_point_id":restore,"disk_mutation":false}))
}
pub fn undo(data:&Path,p:&Value)->R<Value>{
 keys(p,&["batch_id","expected_revision","confirm"])?;
 if p["confirm"]!=true{return Err(err("ERR_CONFIRM_REQUIRED","明确确认仅撤销本次标签批处理"))}
 let batch=p["batch_id"].as_str().filter(|x|token(x)).ok_or_else(bad)?;
 let current=p["expected_revision"].as_i64().filter(|v|*v>0&&*v<i64::MAX).ok_or_else(bad)?;
 let mut c=connection(data,true)?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if rev(&t)?!=current{return Err(stale())}
 let raw:String=t.query_row("SELECT undo_payload_json FROM review_batches WHERE id=? AND after_global_revision=? AND is_undone=0 AND length(CAST(undo_payload_json AS BLOB))<=1048576",params![batch,current],|r|r.get(0)).optional()?.ok_or_else(stale)?;
 let v:Value=serde_json::from_str(&raw).map_err(|_|stale())?;
 if v["operation"]!=FORMAT{return Err(stale())}
 let changes=v["changes"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_SELECTED).ok_or_else(stale)?;
 let mut seen=BTreeSet::new();
 // Transaction rollback means no partial undo if even the final row changed.
 for ch in changes{
   let id=ch["asset_id"].as_str().filter(|s|token(s)&&seen.insert(*s)).ok_or_else(stale)?;
   let after=ch["after"].as_str().ok_or_else(stale)?;
   let before=ch["previous_raw"].as_str().ok_or_else(stale)?;
   existing(before)?;existing(after)?;
   let revision=ch["after_revision"].as_i64().filter(|v|*v>0&&*v<i64::MAX).ok_or_else(stale)?;
   if t.execute("UPDATE assets SET tags_json=?,revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND revision=? AND tags_json=? AND revision<9223372036854775807",params![before,id,revision,after])?!=1{return Err(stale())}
 }
 let next=bump(&t,current)?;
 if t.execute("UPDATE review_batches SET is_undone=1 WHERE id=? AND is_undone=0",[batch])?!=1{return Err(stale())}
 t.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'review.undo_batch',1,'completed',?,datetime('now'),datetime('now'))",params![uid()?,json!({"batch_id":batch,"restored_asset_tags":changes.len(),"disk_mutation":false}).to_string()])?;
 t.commit()?;
 Ok(json!({"undone_batch":batch,"restored_asset_tags":changes.len(),"global_revision":next,"disk_mutation":false}))
}

use super::*;
use std::{collections::BTreeSet,path::PathBuf,time::Instant};
use pandian_recognize_m1_dev::{Input,Rules,Decision,Identity,simulation};
pub fn run(data:&Path,c:&Connection,p:&Value)->R<Value>{
 let ob=p.as_object().ok_or_else(||err("ERR_VALIDATION","请求必须为对象"))?;
 if ob.keys().any(|k|!["pack_yaml","target_root_ids"].contains(&k.as_str())){return Err(err("ERR_VALIDATION","只允许规则包与已登记根编号；历史摘要不足以重建观测"))}
 let yaml=p["pack_yaml"].as_str().filter(|s|!s.is_empty()&&s.len()<=512*1024).ok_or_else(||err("ERR_VALIDATION","规则包为空或超限"))?;
 let after=Rules::compile(Some(yaml.as_bytes())).map_err(|e|err("ERR_VALIDATION",e))?;
 let before=Rules::compile(None).map_err(|e|err("ERR_VALIDATION",e))?;
 let ids=p["target_root_ids"].as_array().filter(|v|!v.is_empty()&&v.len()<=4).ok_or_else(||err("ERR_VALIDATION","必须明确选择1至4个已登记根；不使用匿名历史摘要"))?;
 let mut seen=BTreeSet::new();
 let mut roots=Vec::new();
 // A single database read transaction captures revision, roots and override facts.
 let tx=c.unchecked_transaction()?;
 let revision:i64=tx.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 if tx.query_row("SELECT count(*) FROM recognition_rule_packs WHERE is_enabled=1",[],|r|r.get::<_,i64>(0))?>0{
 return Err(err("ERR_VALIDATION","已启用附加规则的基线尚不能安全重建；拒绝比较"))}
 for id in ids {
   let id=id.as_str().filter(|s|!s.is_empty()&&s.len()<=128).ok_or_else(||err("ERR_VALIDATION","根编号无效"))?;
   if !seen.insert(id){return Err(err("ERR_VALIDATION","根编号重复"))}
   let (path,vol,depth,excluded,enabled):(String,Option<String>,u8,String,bool)=tx.query_row("SELECT path,volume_id,max_depth,exclude_patterns_json,is_enabled FROM scan_roots WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(||err("ERR_NOT_FOUND","根未登记"))?;
   if !enabled{return Err(err("ERR_VALIDATION","选择根已禁用"))}
   let vol=vol.filter(|s|!s.is_empty()).ok_or_else(||err("ERR_VALIDATION","登记根缺少卷身份，须先复核"))?;
   let root=PathBuf::from(&path);
   let excludes:BTreeSet<String>=serde_json::from_str(&excluded).map_err(|_|err("ERR_VALIDATION","登记排除项无效"))?;
   if excludes.iter().any(|v|v.contains(['*','?','\\',':'])||v.split('/').any(|s|s.is_empty()||s=="."||s=="..")){return Err(err("ERR_VALIDATION","仅支持已登记的明确相对排除路径；拒绝未知规则"))}
   let chain=pandian_scanner::simulation_scope(&root,data,&vol).map_err(|_|err("ERR_IO_PERMISSION","根离线、不可读、非本地、卷不同或与台账重叠"))?;
   if roots.iter().any(|r:&(String,PathBuf,String,u8,BTreeSet<String>,Vec<Value>)|r.5.contains(chain.last().unwrap())||chain.contains(r.5.last().unwrap())){return Err(err("ERR_VALIDATION","多个选择根物理重叠"))}
   roots.push((id.to_owned(),root,vol,depth,excludes,chain));
 }
 let mut overrides=Vec::new();
 let mut st=tx.prepare("SELECT id,scope_type,scope_value,override_kind,payload_json FROM user_overrides ORDER BY id")?;
 let rows=st.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?)))?;
 for row in rows {overrides.push(row?)}
 drop(st);tx.commit()?;
 // Scope and kind can only be translated without guessing when canonical path and exact historical physical identity are specified.
 let mut results=vec![];let mut total_before=0i64;let mut total_after=0i64;let mut complete=true;
 let start=Instant::now();let mut visited=0usize;
 for (id,root,vol,depth,exclude,chain) in roots {
   let mut decisions=vec![];let mut protected_ids=vec![];
   for (oid,scope,key,kind,payload) in &overrides {
     if scope!="canonical_path" {return Err(err("ERR_VALIDATION","存在暂不能精确映射的人工覆盖；不忽略保护项"))}
     let path=Path::new(key);
     let Ok(relative)=path.strip_prefix(&root) else {
       // Windows canonical spelling differs: do not silently lose a lock on an uncertain alias.
       #[cfg(windows)] {return Err(err("ERR_VALIDATION","人工覆盖路径不能精确关联所选根"))}
       #[cfg(not(windows))] {continue;}
     };
     if kind!="force_kind" {return Err(err("ERR_VALIDATION","存在尚未支持的人工关系/排除覆盖；拒绝模拟"))}
     let payload:Value=serde_json::from_str(payload).map_err(|_|err("ERR_VALIDATION","人工覆盖数据无效"))?;
     let identity:Identity=serde_json::from_value(payload["identity"].clone()).map_err(|_|err("ERR_VALIDATION","人工覆盖缺少精确历史身份"))?;
     let k=payload["kind"].as_str().ok_or_else(||err("ERR_VALIDATION","人工覆盖缺少类型"))?;
     let rel=if relative.as_os_str().is_empty(){".".into()}else{relative.to_string_lossy().replace('\\',"/")};
     protected_ids.push(oid.clone());decisions.push(Decision{path:rel,identity,kind:k.into()});
   }
   let observation=pandian_scanner::simulation_snapshot(&root,data,&vol,depth,exclude,&chain,|n|visited+n>=20_000||start.elapsed()>Duration::from_secs(15)).map_err(|_|err("ERR_IO_PERMISSION","实扫根在观测期间不可安全访问"))?;
   visited+=observation["run"]["entries_enumerated"].as_u64().unwrap_or(0) as usize;
   let status=observation["run"]["status"].as_str().unwrap_or("failed");
   if status=="failed" {return Err(err("ERR_IO_PERMISSION","选择根不可读或观测失败；拒绝模拟"))}
   let mut result=json!({"root_id":id,"snapshot":"live_filesystem","run":observation["run"],"coverage":observation["coverage"],"protected_override_ids":protected_ids});
   let partial=observation["run"]["incomplete"]==true;
   complete&=!partial;
   if status=="completed"{
      let mut input:Input=serde_json::from_value(observation).map_err(|_|err("ERR_VALIDATION","观测结构不兼容"))?;
      let observed_paths:BTreeSet<&str>=input.observations.iter().map(|o|o.path.as_str()).collect();
      result["unobserved_manual_paths"]=json!(decisions.iter().filter(|d|!observed_paths.contains(d.path.as_str())).map(|d|&d.path).collect::<Vec<_>>());
      input.manual_decisions=decisions;
      let comparison=simulation::simulate(&input,&before,&after).map_err(|e|err("ERR_VALIDATION",e))?;
      complete &= comparison["budget_incomplete"]!=true;
      total_before+=comparison["recommended_top_level_before"].as_i64().unwrap_or(0);
      total_after+=comparison["recommended_top_level_after"].as_i64().unwrap_or(0);
      result["comparison"]=comparison;
   }else{result["comparison"]=Value::Null;complete=false;}
   results.push(result);
 }
 let last:i64=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
 if last!=revision{return Err(err("ERR_STALE_REVISION","观测期间台账已改变，请重新模拟"))}
 Ok(json!({"read_only":true,"applied":false,"source":"live_filesystem_snapshot","baseline":"builtin_only","coverage_complete":complete,"comparison_scope":if complete{"selected_roots"}else{"observed_subset_only"},"catalog_revision":revision,"recommended_top_level_before":if complete{json!(total_before)}else{Value::Null},"recommended_top_level_after":if complete{json!(total_after)}else{Value::Null},"recommended_top_level_delta":if complete{json!(total_after-total_before)}else{Value::Null},"roots":results}))
}

#[cfg(all(test,target_os="linux"))]
mod tests {
 use super::*;
 use std::os::unix::fs::MetadataExt;
 const PACK:&str=r#"schema_version: "1.0"
min_app_version: "0.1.0"
pack_id: "synthetic.marker"
version: "1.0.0"
name: "Synthetic test"
rules:
  - id: "marker-package"
    priority_tier: personal
    target_kind: package
    target_delivery: repack
    confidence: 0.92
    when:
      all:
        - file_exists_any: [Marker.fixture]
    extract:
      entrypoints:
        - glob: ["*.exe"]
          default_role: primary
"#;
 fn fixture()->(tempfile::TempDir,PathBuf,PathBuf){
   let t=tempfile::tempdir().unwrap();let data=t.path().join("catalog");let root=t.path().join("scan");
   fs::create_dir(&data).unwrap();fs::create_dir(&root).unwrap();
   initialize(&data).unwrap(); register(&data,"test-root",&root,true);
   for n in ["Workshop","Manual"]{let folder=root.join(n);fs::create_dir(&folder).unwrap();fs::write(folder.join("Marker.fixture"),"synthetic").unwrap();fs::write(folder.join("Launch.exe"),"inert not executable").unwrap();}
   let manual=root.join("Manual");let m=fs::metadata(&manual).unwrap();
   let c=connection(&data,true).unwrap();
   c.execute("INSERT INTO user_overrides VALUES ('manual1','canonical_path',?,'force_kind',?,datetime('now'))",params![manual.to_str().unwrap(),json!({"kind":"cli_tool","identity":{"volume_id":format!("dev-{:x}",m.dev()),"file_id":format!("{:x}",m.ino())}}).to_string()]).unwrap();
   drop(c);(t,data,root)
 }
 fn register(data:&Path,id:&str,root:&Path,enabled:bool){
   let c=connection(data,true).unwrap();
   c.execute("INSERT INTO scan_roots(id,path,volume_id,max_depth,is_enabled,created_at) VALUES(?,?,?,8,?,datetime('now'))",params![id,root.to_str().unwrap(),format!("dev-{:x}",fs::metadata(root).unwrap().dev()),enabled]).unwrap();
 }
 fn request(ids:Value)->Value{json!({"pack_yaml":PACK,"target_root_ids":ids})}
 #[test]fn actual_directory_diff_identity_locks_and_no_writes(){
   let (_t,data,root)=fixture();
   let before=fs::read(data.join(DB)).unwrap();
   let out=invoke(&data,"rules.simulate",request(json!(["test-root"]))).unwrap();
   assert_eq!(out["coverage_complete"],true,"{out}");
   assert_eq!(out["recommended_top_level_delta"],1,"{out}");
   let cmp=&out["roots"][0]["comparison"];
   assert_eq!(cmp["protected_manual"],json!(["Manual"]),"{cmp}");
   assert!(cmp["changed"].as_array().unwrap().iter().any(|r|r["path"]=="Workshop"&&r["after"]["kind"]=="package"&&r["after"]["roles"][0][0]=="Workshop/Launch.exe"),"{cmp}");
   assert_eq!(out["applied"],false);
   assert_eq!(fs::read(data.join(DB)).unwrap(),before);
   assert_eq!(fs::read_dir(&root).unwrap().count(),2);
   assert_eq!(connection(&data,false).unwrap().query_row("SELECT count(*) FROM recognition_rule_packs",[],|r|r.get::<_,i64>(0)).unwrap(),0);
 }
 #[test]fn missing_disabled_overlap_illegal_and_historical_rejected(){
   let(t,data,root)=fixture();
   assert!(invoke(&data,"rules.simulate",request(json!([]))).is_err());
   assert!(invoke(&data,"rules.simulate",request(json!(["not-registered"]))).is_err());
   let sibling=t.path().join("disabled");fs::create_dir(&sibling).unwrap();register(&data,"disabled",&sibling,false);
   assert!(invoke(&data,"rules.simulate",request(json!(["disabled"]))).is_err());
   register(&data,"contains-data",t.path(),true);
   assert!(invoke(&data,"rules.simulate",request(json!(["contains-data"]))).is_err());
   assert!(invoke(&data,"rules.simulate",json!({"pack_yaml":"bad: [","target_root_ids":["test-root"]})).is_err());
   assert!(invoke(&data,"rules.simulate",json!({"pack_yaml":PACK,"snapshot":{"aggregate_count":14}})).is_err());
   fs::rename(&root,t.path().join("gone")).unwrap();
   assert!(invoke(&data,"rules.simulate",request(json!(["test-root"]))).is_err());
 }
 #[test]fn partial_does_not_report_complete_total_and_rejects_override_ambiguity(){
   let(_t,data,root)=fixture();
   let c=connection(&data,true).unwrap();
   c.execute("UPDATE scan_roots SET max_depth=0",[]).unwrap();drop(c);
   let out=invoke(&data,"rules.simulate",request(json!(["test-root"]))).unwrap();
   assert_eq!(out["coverage_complete"],false);
   assert!(out["recommended_top_level_delta"].is_null());
   let c=connection(&data,true).unwrap();c.execute("UPDATE user_overrides SET override_kind='assign_parent'",[]).unwrap();drop(c);
   assert!(invoke(&data,"rules.simulate",request(json!(["test-root"]))).is_err());
   assert!(root.exists());
 }
}

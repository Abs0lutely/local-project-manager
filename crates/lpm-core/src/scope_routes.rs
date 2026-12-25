//! Windows scan scopes with explicit save/plan. A renderer can refer to only a
//! live local drive, a previously saved scope or an exact already registered root.
use super::*;
use pandian_m1_scopes as scope;
fn mapped(e:scope::Error)->CoreError{let code=match e{scope::Error::StaleRevision|scope::Error::VolumeChanged=>"ERR_STALE_REVISION",scope::Error::AccessDenied|scope::Error::Protected|scope::Error::NotReady|scope::Error::NoMedia|scope::Error::Unavailable=>"ERR_IO_PERMISSION",_=>"ERR_VALIDATION"};err(code,&format!("范围未保存或无法验证：{e}"))}
fn args(p:&Value,keys:&[&str])->R<()>{if p.as_object().is_none_or(|m|m.keys().any(|k|!keys.contains(&k.as_str()))){return Err(err("ERR_VALIDATION","范围参数无效"))}Ok(())}
#[cfg(windows)]
fn protection(data:&Path)->R<scope::Protected>{
 let d=data.to_str().ok_or_else(||err("ERR_VALIDATION","台账目录不可表示"))?;
 let exe=std::env::current_exe().map_err(|_|err("ERR_IO_PERMISSION","程序位置不可验证"))?;
 let dir=exe.parent().and_then(Path::to_str).ok_or_else(||err("ERR_IO_PERMISSION","程序目录不可验证"))?;
 scope::Protected::new(d,d,d,dir).map_err(mapped)
}
#[cfg(any(windows,test))]
fn catalog_revision(c:&Connection)->R<i64>{Ok(c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?)}
#[cfg(any(windows,test))]
fn registrations(c:&Connection)->R<Vec<scope::RegisteredRoot>>{
 // A scanned root must have a verifiable prior physical anchor; a never-scanned
 // explicit CLI root has only its registered logical path and volume to compare.
 let mut q=c.prepare("SELECT r.id,r.path,r.max_depth,r.volume_id,r.last_baseline_scan_id,
    CASE WHEN json_valid(s.summary_json) THEN json_extract(s.summary_json,'$.environment_evidence_v65.root_identity.volume_id') END,
    CASE WHEN json_valid(s.summary_json) THEN json_extract(s.summary_json,'$.environment_evidence_v65.root_identity.file_id') END
    FROM scan_roots r LEFT JOIN scan_sessions s ON r.last_baseline_scan_id=s.id AND s.status='completed'
    WHERE r.is_enabled=1 ORDER BY r.id LIMIT 129")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,u8>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,Option<String>>(6)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if rows.len()>128{return Err(err("ERR_VALIDATION","已登记范围超过当前安全上限"))}
 let mut out=Vec::new();
 for (id,path,depth,volume,baseline,bvol,bfid) in rows{
   let (Ok(path),Some(volume_id))=(scope::normalize(&path),volume)else{continue};
   if depth>32{continue}
   let baseline_file_id=if baseline.is_some(){
      if bvol.as_deref()!=Some(volume_id.as_str())||bfid.as_ref().is_none_or(|s|s.is_empty()){continue}
      bfid
   }else{None};
   out.push(scope::RegisteredRoot{id,path,depth,volume_id,baseline_file_id});
 }
 Ok(out)
}
#[cfg(any(windows,test))]
fn register_requests(rows:&[scope::RegisteredRoot])->Vec<scope::Request>{
 rows.iter().map(|r|scope::Request{id:Some(r.id.clone()),path:r.path.clone(),depth:r.depth}).collect()
}
#[cfg(any(windows,test))]
fn view_with(c:&Connection,p:&impl scope::Platform)->R<Value>{
 // Bound catalog metadata and picker state to a single catalog revision.
 let rev=catalog_revision(c)?;
 let mut v=scope::view(c,p).map_err(mapped)?;
 let known=registrations(c)?;
 if catalog_revision(c)?!=rev{return Err(err("ERR_STALE_REVISION","范围在读取期间已改变，请刷新"))}
 // First-run drive suggestions remain suggestions. If a drive was already
 // explicitly registered, its original ID/depth are shown rather than a new ID.
 for selected in &mut v.selected{
   if selected.id.is_none(){
     if let Some(r)=known.iter().find(|r|r.path.eq_ignore_ascii_case(&selected.path)){
       selected.id=Some(r.id.clone());selected.path=r.path.clone();selected.depth=r.depth;
     }
   }
 }
 let mut out=serde_json::to_value(v).map_err(|_|err("ERR_VALIDATION","范围返回格式无效"))?;
 out["registered"]=json!(register_requests(&known));
 out["catalog_revision"]=json!(rev);out["supported"]=json!(true);Ok(out)
}
pub fn view(data:&Path,p:&Value)->R<Value>{
 args(p,&[])?;
 #[cfg(windows)]{let c=connection(data,false)?;view_with(&c,&scope::Windows)}
 #[cfg(not(windows))]{let _=data;Ok(json!({"supported":false,"reason":"windows_volume_picker_only","volumes":[],"selected":[],"saved":[],"registered":[],"configured":false,"revision":0}))}
}
#[cfg(any(windows,test))]
fn save_with_platform(c:&mut Connection,revision:i64,expected_catalog:i64,requests:&[scope::Request],platform:&impl scope::Platform,protect:&scope::Protected)->R<Value>{
 let known=registrations(c)?;
 if catalog_revision(c)?!=expected_catalog{return Err(err("ERR_STALE_REVISION","台账范围已变化，请重新确认"))}
 let mut exact=Vec::new();
 let new=scope::save_with_registered(c,revision,requests,platform,protect,&known,|tx,roots|{
    let actual:i64=tx.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
    if actual!=expected_catalog{return Err(scope::Error::StaleRevision)}
    for row in roots{
       let canonical=row.path.replace('\\',"/");let old:Option<(String,Option<String>,bool)>=tx.query_row("SELECT path,volume_id,is_enabled FROM scan_roots WHERE id=?",[&row.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
       match old{
          Some((path,vol,true)) if path.eq_ignore_ascii_case(&canonical)&&vol.as_deref()==Some(&row.identity.volume_id)=>{
            // Preserve path spelling, ID, baseline and exclusions of existing registrations.
            tx.execute("UPDATE scan_roots SET max_depth=? WHERE id=?",params![row.depth,row.id])?;
          },
          Some(_)=>return Err(scope::Error::InvalidId),
          None=>{
            let conflict:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM scan_roots WHERE path=? COLLATE NOCASE)",[&canonical],|r|r.get(0))?;
            if conflict{return Err(scope::Error::InvalidId)}
            tx.execute("INSERT INTO scan_roots(id,path,volume_id,max_depth,created_at) VALUES(?,?,?,?,datetime('now'))",params![row.id,canonical,row.identity.volume_id,row.depth])?;
          }
       }
       exact.push(json!({"id":row.id,"path":row.path,"depth":row.depth}));
    }
    if tx.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=datetime('now') WHERE id=1 AND global_revision<9223372036854775807",[])?!=1{return Err(scope::Error::Persistence)}
    Ok(())
 }).map_err(mapped)?;
 Ok(json!({"scope_revision":new,"global_revision":expected_catalog+1,"saved_root_ids":exact.iter().map(|r|r["id"].clone()).collect::<Vec<_>>(),"saved_roots":exact,"scanned":false}))
}
#[cfg(any(windows,test))]
fn validate_desktop_selection(view:&Value,requests:&[scope::Request])->R<()>{
 // Renderer may retain an exact saved/registered ID or choose a listed drive.
 // It may NOT submit a raw unregistered folder; that requires the native chooser.
 for r in requests{
   let known=["saved","registered"].iter().any(|key|view[*key].as_array().into_iter().flatten().any(|s|r.id.as_deref()==s["id"].as_str()&&r.id.is_some()&&s["path"].as_str()==Some(r.path.as_str())));
   let drive=r.id.is_none()&&view["volumes"].as_array().into_iter().flatten().any(|s|s["available"]==true&&s["path"].as_str()==Some(r.path.as_str()));
   if !known&&!drive{return Err(err("ERR_VALIDATION","只能选择确切已登记目录ID或已列出可用盘符；新目录请使用原生选择窗口"))}
 }
 Ok(())
}
pub fn save(data:&Path,p:&Value)->R<Value>{
 args(p,&["expected_revision","expected_catalog_revision","selected"])?;
 #[cfg(windows)]{
   let revision=p["expected_revision"].as_i64().ok_or_else(||err("ERR_VALIDATION","缺少范围修订"))?;
   let requests:Vec<scope::Request>=serde_json::from_value(p["selected"].clone()).map_err(|_|err("ERR_VALIDATION","范围列表无效"))?;
   let mut c=connection(data,true)?;let v=view_with(&c,&scope::Windows)?;
   if v["revision"]!=revision{return Err(err("ERR_STALE_REVISION","范围配置已变化"))}
   let now=v["catalog_revision"].as_i64().ok_or_else(||err("ERR_DB_INCOMPATIBLE","范围元数据不完整"))?;
   let expected=p.get("expected_catalog_revision").map_or(Some(now),Value::as_i64).ok_or_else(||err("ERR_VALIDATION","范围台账修订号无效"))?;
   if now!=expected{return Err(err("ERR_STALE_REVISION","所显示根已变化，请刷新"))}
   validate_desktop_selection(&v,&requests)?;
   save_with_platform(&mut c,revision,expected,&requests,&scope::Windows,&protection(data)?)
 }
 #[cfg(not(windows))]{let _=data;Err(err("ERR_VALIDATION","当前平台不支持Windows盘符选择；使用显式本机CLI目录"))}
}
#[cfg(any(windows,test))]
fn choose_folder_with(c:&mut Connection,raw:&str,depth:u8,platform:&impl scope::Platform,protect:&scope::Protected)->R<Value>{
 let path=scope::normalize(raw).map_err(mapped)?;
 let rev=catalog_revision(c)?;let v=scope::view(c,platform).map_err(mapped)?;
 if let Some(existing)=v.saved.iter().find(|r|r.path.eq_ignore_ascii_case(&path)){
    return Ok(json!({"root_id":existing.id,"path":existing.path,"depth":existing.depth,"scanned":false,"already_saved":true}))
 }
 let known=registrations(c)?;
 let mut requests=v.saved.iter().map(|s|scope::Request{id:Some(s.id.clone()),path:s.path.clone(),depth:s.depth}).collect::<Vec<_>>();
 let adopted=known.iter().find(|r|r.path.eq_ignore_ascii_case(&path));
 requests.push(match adopted{Some(r)=>scope::Request{id:Some(r.id.clone()),path:r.path.clone(),depth:r.depth},None=>scope::Request{id:None,path:path.clone(),depth}});
 let receipt=save_with_platform(c,v.revision,rev,&requests,platform,protect)?;
 let saved=receipt["saved_roots"].as_array().and_then(|v|v.iter().find(|r|r["path"].as_str().is_some_and(|p|p.eq_ignore_ascii_case(&path)))).ok_or_else(||err("ERR_DB_INCOMPATIBLE","已保存目录缺少根身份"))?;
 Ok(json!({"root_id":saved["id"],"path":saved["path"],"depth":saved["depth"],"scope_revision":receipt["scope_revision"],"global_revision":receipt["global_revision"],"scanned":false,"already_saved":false,"adopted_registered_root":adopted.is_some()}))
}
pub fn add_folder(data:&Path,p:&Value)->R<Value>{
 args(p,&["path","depth"])?;
 #[cfg(windows)]{
   let raw=p["path"].as_str().ok_or_else(||err("ERR_VALIDATION","目录缺少"))?;
   let depth=p["depth"].as_u64().filter(|n|*n<=32).ok_or_else(||err("ERR_VALIDATION","深度无效"))? as u8;
   choose_folder_with(&mut connection(data,true)?,raw,depth,&scope::Windows,&protection(data)?)
 }
 #[cfg(not(windows))]{crate::discovery::add_root(data,p)}
}
pub fn plan(data:&Path,p:&Value)->R<Value>{
 args(p,&[])?;
 #[cfg(windows)]{let c=connection(data,false)?;Ok(serde_json::to_value(scope::plan(&c,&scope::Windows,&protection(data)?).map_err(mapped)?).map_err(|_|err("ERR_VALIDATION","范围计划格式无效"))?)}
 #[cfg(not(windows))]{let _=data;Ok(json!({"supported":false,"configured":false,"revision":0,"ready":[],"blocked":[]}))}
}
pub(crate) fn plan_for_job(data:&Path)->R<Option<Value>>{
 let p=plan(data,&json!({}))?;
 if p["configured"]==true{Ok(Some(p))}else{Ok(None)}
}

#[cfg(test)]
mod tests{
 use super::*;
 use std::cell::RefCell;
 struct TestPlatform{replaced:RefCell<bool>}
 impl scope::Platform for TestPlatform{
   fn drive_letters(&self)->scope::R<Vec<char>>{Ok(vec!['C','D'])}
   fn drive_kind(&self,_:char)->scope::DriveKind{scope::DriveKind::Fixed}
   fn chain(&self,p:&str)->scope::R<Vec<scope::Directory>>{
     let volume_id=format!("win-{}",p.chars().next().unwrap());
     let make=|path:&str,id:String|scope::Directory{path:path.to_owned(),identity:scope::Identity{volume_id:volume_id.clone(),file_id:id,volume_instance:Some(format!("guid-{volume_id}"))}};
     if p.ends_with("Link"){return Err(scope::Error::ReparsePoint)}
     let mut out=vec![make(&p[..3],"root".into())];
     if p.len()>3{out.push(make(p,if p.ends_with("KnownA")&&*self.replaced.borrow(){"replacement".into()}else{p[3..].replace('\\',"-")}))}
     Ok(out)
   }
   fn capacity(&self,_:&str)->scope::Capacity{scope::Capacity{label:None,free:None,total:None}}
 }
 fn db()->Connection{let c=Connection::open_in_memory().unwrap();c.execute_batch(DDL).unwrap();c}
 fn protect()->scope::Protected{scope::Protected::new(r"C:\Data",r"C:\Logs",r"C:\Cache",r"C:\Program").unwrap()}
 fn root(c:&Connection,id:&str,path:&str,baseline:Option<&str>){
   c.execute("INSERT INTO scan_roots(id,path,volume_id,max_depth,exclude_patterns_json,last_baseline_scan_id,created_at) VALUES(?,?,'win-C',32,'[\"keep\"]',?,'t')",params![id,path,baseline]).unwrap();
 }
 #[test]
 fn registered_and_native_picker_exact_mirror_and_stale(){
   let mut c=db();let p=TestPlatform{replaced:RefCell::new(false)};
   root(&c,"known-a","C:/KnownA",None);root(&c,"known-b","C:/KnownB",None);
   let v=view_with(&c,&p).unwrap();assert_eq!(v["selected"].as_array().unwrap().len(),2);assert_eq!(v["registered"].as_array().unwrap().len(),2);
   let req=register_requests(&registrations(&c).unwrap());
   validate_desktop_selection(&v,&req).unwrap();
   let receipt=save_with_platform(&mut c,0,1,&req,&p,&protect()).unwrap();
   assert_eq!(receipt["saved_root_ids"],json!(["known-a","known-b"]));assert_eq!(receipt["global_revision"],2);assert_eq!(receipt["scanned"],false);
   assert_eq!(scope::plan(&c,&p,&protect()).unwrap().ready.len(),2);
   let n:i64=c.query_row("SELECT count(*) FROM scan_roots WHERE exclude_patterns_json='[\"keep\"]'",[],|r|r.get(0)).unwrap();assert_eq!(n,2);
   assert_eq!(save_with_platform(&mut c,1,1,&req,&p,&protect()).unwrap_err().code,"ERR_STALE_REVISION");
   let forged=scope::Request{id:Some("known-a".into()),path:r"D:\Other".into(),depth:32};
   assert!(validate_desktop_selection(&v,&[forged]).is_err());
   let raw=scope::Request{id:None,path:r"C:\NewFolder".into(),depth:8};
   assert!(validate_desktop_selection(&v,&[raw]).is_err());
   let a=choose_folder_with(&mut c,r"C:\NewFolder",8,&p,&protect()).unwrap();assert_eq!(a["scanned"],false);
   let b=choose_folder_with(&mut c,r"C:\SecondFolder",9,&p,&protect()).unwrap();assert_eq!(b["scanned"],false);assert_ne!(a["root_id"],b["root_id"]);
   let v=view_with(&c,&p).unwrap();assert_eq!(v["selected"].as_array().unwrap().len(),4);
   assert_eq!(c.query_row("SELECT count(*) FROM scan_roots",[],|r|r.get::<_,i64>(0)).unwrap(),4);
   assert_eq!(c.query_row("SELECT count(*) FROM tasks",[],|r|r.get::<_,i64>(0)).unwrap(),0);
   assert_eq!(c.query_row("SELECT count(*) FROM assets",[],|r|r.get::<_,i64>(0)).unwrap(),0);
   let rev=catalog_revision(&c).unwrap();assert!(choose_folder_with(&mut c,r"C:\Link",8,&p,&protect()).is_err());assert_eq!(catalog_revision(&c).unwrap(),rev);
 }
 #[test]
 fn operation_local_registered_b_not_in_saved_bulk_a(){
   let mut c=db();let p=TestPlatform{replaced:RefCell::new(false)};
   root(&c,"known-a","C:/KnownA",None);root(&c,"known-b","C:/KnownB",None);
   let known=registrations(&c).unwrap();let req=register_requests(&known[..1]);
   let receipt=save_with_platform(&mut c,0,1,&req,&p,&protect()).unwrap();assert_eq!(receipt["saved_root_ids"],json!(["known-a"]));
   let rows_before=serde_json::to_string(&scope::view(&c,&p).unwrap().saved).unwrap();let catalog=catalog_revision(&c).unwrap();
   let b=known.iter().find(|r|r.id=="known-b").unwrap();
   let (rev,plan)=scope::plan_one_registered(&c,&p,&protect(),b).unwrap();
   assert_eq!(rev,1);assert_eq!(plan.root.id,"known-b");assert_eq!(plan.root.identity.file_id,"KnownB");
   assert_eq!(scope::plan(&c,&p,&protect()).unwrap().ready.iter().map(|r|r.root.id.as_str()).collect::<Vec<_>>(),["known-a"]);
   assert_eq!(serde_json::to_string(&scope::view(&c,&p).unwrap().saved).unwrap(),rows_before);assert_eq!(catalog_revision(&c).unwrap(),catalog);
   let a=known.iter().find(|r|r.id=="known-a").unwrap();*p.replaced.borrow_mut()=true;
   assert!(matches!(scope::plan_one_registered(&c,&p,&protect(),a),Err(scope::Error::VolumeChanged)));
   assert_eq!(serde_json::to_string(&scope::view(&c,&p).unwrap().saved).unwrap(),rows_before);
   assert_eq!(c.query_row("SELECT count(*) FROM tasks",[],|r|r.get::<_,i64>(0)).unwrap(),0);
 }
 #[test]
 fn registered_baseline_physical_change_refused(){
   let mut c=db();let p=TestPlatform{replaced:RefCell::new(false)};
   // Only exact persisted root anchor from a completed scan is trusted.
   // This fixture deliberately seeds historical observations, not production scans.
   c.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
   c.execute("INSERT INTO scan_sessions(id,task_id,status,mode,rule_engine_hash,started_at,summary_json) VALUES('prior','fixture','completed','full','hash','t',?)",[json!({"environment_evidence_v65":{"root_identity":{"volume_id":"win-C","file_id":"KnownA"}}}).to_string()]).unwrap();
   root(&c,"known-a","C:/KnownA",Some("prior"));
   let req=register_requests(&registrations(&c).unwrap());
   assert_eq!(req.len(),1);
   *p.replaced.borrow_mut()=true;
   assert_eq!(save_with_platform(&mut c,0,1,&req,&p,&protect()).unwrap_err().code,"ERR_STALE_REVISION");
   assert_eq!(catalog_revision(&c).unwrap(),1);
   *p.replaced.borrow_mut()=false;
   let v=save_with_platform(&mut c,0,1,&req,&p,&protect()).unwrap();assert_eq!(v["saved_root_ids"],json!(["known-a"]));
   let base:String=c.query_row("SELECT last_baseline_scan_id FROM scan_roots WHERE id='known-a'",[],|r|r.get(0)).unwrap();assert_eq!(base,"prior");
   assert_eq!(c.query_row("SELECT count(*) FROM scan_roots",[],|r|r.get::<_,i64>(0)).unwrap(),1);
 }
}

/// Operation-local exact single root, no picker/registration writes or drive walk.
pub(crate) fn single_for_job(data:&Path,c:&Connection,row:&Value)->R<Value>{
 let rid=row["id"].as_str().ok_or_else(||err("ERR_VALIDATION","单根缺少登记编号"))?;
 let path=row["path"].as_str().ok_or_else(||err("ERR_VALIDATION","单根缺少登记路径"))?;
 let volume=row["volume"].as_str().ok_or_else(||err("ERR_VALIDATION","单根缺少卷身份"))?;
 let depth=row["depth"].as_u64().filter(|d|*d<=32).ok_or_else(||err("ERR_VALIDATION","单根深度无效"))? as u8;
 let baseline:(Option<String>,Option<String>,Option<String>)=c.query_row("SELECT r.last_baseline_scan_id,
   CASE WHEN json_valid(s.summary_json) THEN json_extract(s.summary_json,'$.environment_evidence_v65.root_identity.volume_id') END,
   CASE WHEN json_valid(s.summary_json) THEN json_extract(s.summary_json,'$.environment_evidence_v65.root_identity.file_id') END
   FROM scan_roots r LEFT JOIN scan_sessions s ON r.last_baseline_scan_id=s.id AND s.status='completed'
   WHERE r.id=? AND r.is_enabled=1",[rid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
 let baseline_id=if baseline.0.is_some(){
   if baseline.1.as_deref()!=Some(volume)||baseline.2.as_ref().is_none_or(|s|s.is_empty()){return Err(err("ERR_STALE_REVISION","历史根身份不可核验；不会用当前目录覆盖旧证据"))}
   baseline.2
 }else{None};
 #[cfg(windows)]{
   let known=scope::RegisteredRoot{id:rid.into(),path:scope::normalize(path).map_err(mapped)?,depth,volume_id:volume.into(),baseline_file_id:baseline_id.clone()};
   let (revision,plan)=scope::plan_one_registered(c,&scope::Windows,&protection(data)?,&known).map_err(mapped)?;
   let v=serde_json::to_value(plan).map_err(|_|err("ERR_VALIDATION","单根回执无法表示"))?;
   Ok(json!({"scope_plan":v,"identity":v["root"]["identity"],"chain":null,"bulk_revision":revision,"baseline_anchor":baseline_id.is_some()}))
 }
 #[cfg(not(windows))]{
   let _=depth;
   let chain=pandian_scanner::simulation_scope(Path::new(path),data,volume).map_err(|_|err("ERR_IO_PERMISSION","单根本机物理身份或保护边界无法验证"))?;
   let identity=chain.last().cloned().ok_or_else(||err("ERR_IO_PERMISSION","单根物理身份缺失"))?;
   if baseline_id.as_ref().is_some_and(|x|identity["file_id"]!=x.as_str()){return Err(err("ERR_STALE_REVISION","单根已被其他物理对象替代，旧身份保持原样"))}
   Ok(json!({"scope_plan":null,"identity":identity,"chain":chain,"bulk_revision":null,"baseline_anchor":baseline_id.is_some()}))
 }
}

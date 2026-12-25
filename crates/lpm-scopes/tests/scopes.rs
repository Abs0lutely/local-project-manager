use pandian_m1_scopes::*;
use rusqlite::Connection;
use std::{cell::RefCell,collections::BTreeMap};

#[derive(Default)]
struct Six{
 kinds:BTreeMap<char,DriveKind>, dirs:BTreeMap<String,Result<Vec<Directory>,Error>>,
 probes:RefCell<Vec<String>>
}
fn d(path:&str,volume:&str,id:&str)->Directory{
 Directory{path:path.into(),identity:Identity{volume_id:format!("win-{volume}"),file_id:id.into(),volume_instance:Some(format!("guid-{volume}"))}}
}
impl Platform for Six{
 fn drive_letters(&self)->Result<Vec<char>,Error>{Ok(self.kinds.keys().copied().collect())}
 fn drive_kind(&self,l:char)->DriveKind{*self.kinds.get(&l).unwrap_or(&DriveKind::Unknown)}
 fn chain(&self,p:&str)->Result<Vec<Directory>,Error>{self.probes.borrow_mut().push(p.into());self.dirs.get(&p.to_lowercase()).cloned().unwrap_or(Err(Error::NotReady))}
 fn capacity(&self,p:&str)->Capacity{self.probes.borrow_mut().push(format!("cap:{p}"));Capacity{label:Some("synthetic".into()),free:Some(40),total:Some(100)}}
}
fn six()->(Six,Protected){
 let mut s=Six::default();
 for (l,k) in [('C',DriveKind::Fixed),('D',DriveKind::Fixed),('E',DriveKind::Removable),('F',DriveKind::Network),('G',DriveKind::Removable),('H',DriveKind::Optical)]{s.kinds.insert(l,k);}
 let c=d(r"C:\","c","root1");
 s.dirs.insert(r"c:\".into(),Ok(vec![c.clone()]));
 for (top,id) in [("PandianData","d1"),("Diagnostics","d2"),("AppCache","d3"),("Product","d4"),("Work","w1")] {
  let a=d(&format!("C:\\{top}"),"c",id);
  s.dirs.insert(a.path.to_lowercase(),Ok(vec![c.clone(),a.clone()]));
  if top=="Work"||top=="PandianData"{let b=d(&format!("{}\\Nested",a.path),"c",if top=="Work"{"w2"}else{"pd2"});
   s.dirs.insert(b.path.to_lowercase(),Ok(vec![c.clone(),a,b]));}
 }
 let alias=s.dirs[r"c:\pandiandata"].clone();
 s.dirs.insert(r"c:\pandia~1".into(),alias);
 for (l,n) in [('D',"d"),('E',"e"),('H',"h")]{
  let p=format!("{l}:\\");s.dirs.insert(p.to_lowercase(),Ok(vec![d(&p,n,"root")]));
 }
 s.dirs.insert(r"g:\".into(),Err(Error::NoMedia));
 s.dirs.insert(r"c:\link".into(),Err(Error::ReparsePoint));
 let p=Protected::new(r"C:\PandianData",r"C:\Diagnostics",r"C:\AppCache",r"C:\Product").unwrap();
 (s,p)
}
fn req(p:&str,depth:u8)->Request{Request{id:None,path:p.into(),depth}}
fn kept(r:&SavedRoot,depth:u8)->Request{Request{id:Some(r.id.clone()),path:r.path.clone(),depth}}
fn count(c:&Connection)->u8{c.query_row("SELECT count(*) FROM sqlite_master WHERE type='table'",[],|r|r.get(0)).unwrap()}

#[test] fn six_drive_view_not_scan_and_lazy_schema(){
 let(s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 let v=view(&db,&s).unwrap();assert_eq!(count(&db),0);assert_eq!(v.volumes.len(),6);assert_eq!(v.revision,0);assert!(!v.configured);
 assert_eq!(v.selected.iter().map(|r|r.path.as_str()).collect::<Vec<_>>(),[r"C:\",r"D:\",r"E:\"]);
 assert_eq!(v.volumes[3].unavailable_reason.as_deref(),Some("network"));
 assert_eq!(v.volumes[4].unavailable_reason.as_deref(),Some("no_media"));
 assert!(v.volumes[5].available&&!v.volumes[5].default_selected);
 assert_eq!(v.volumes[2].free_bytes,Some(40));
 assert!(s.probes.borrow().iter().all(|p|p.len()==3&&!p.starts_with('F')||p.starts_with("cap:")));
 assert_eq!(plan(&db,&s,&p).unwrap().ready.len(),0);
 assert_eq!(save(&mut db,0,&[],&s,&p),Ok(1));
 let done=view(&db,&s).unwrap();assert!(done.configured);assert!(done.selected.is_empty());
}
#[test] fn persistence_across_connection_and_explicit_no_choices(){
 let(s,p)=six();let b=std::env::temp_dir().join(format!("pandian-scope-test-{}-state",std::process::id()));
 std::fs::create_dir(&b).unwrap();let f=b.join("case.db");
 let old;
 {let mut db=Connection::open(&f).unwrap();
  save(&mut db,0,&[req(r"C:\Work",8),req(r"H:\",0),req(r"C:\Work\Nested",32)],&s,&p).unwrap();
  old=view(&db,&s).unwrap().saved;}
 {let mut db=Connection::open(&f).unwrap();assert_eq!(view(&db,&s).unwrap().saved,old);
  assert_eq!(save(&mut db,1,&[],&s,&p),Ok(2));}
 {let db=Connection::open(&f).unwrap();assert!(view(&db,&s).unwrap().selected.is_empty());}
 for p in [f]{std::fs::remove_file(p).unwrap();}std::fs::remove_dir(b).unwrap();
}
#[test] fn path_protection_and_coverage_retains_overlap_with_deeper_child(){
 let (s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 save(&mut db,0,&[req(r"C:\",0),req(r"C:\Work",4),req(r"C:\Work\Nested",32)],&s,&p).unwrap();
 let plan=plan(&db,&s,&p).unwrap();assert_eq!(plan.ready.len(),3);assert!(plan.blocked.is_empty());
 let covered=plan.coverage(r"C:\PandianData\secret").unwrap();
 assert_eq!(covered[0],("scope-1",Visit::Excluded));assert_eq!(covered[1].1,Visit::Outside);
 for n in ["PandianData","Diagnostics","AppCache","Product"]{
  assert!(plan.ready[0].exclusion_anchors.iter().any(|x|x.relative==n&&x.identity.volume_instance.as_deref()==Some("guid-c")));
 }
 assert_eq!(plan.coverage(r"C:\Work").unwrap()[0].1,Visit::Outside);
 assert_eq!(plan.coverage(r"C:\").unwrap()[0].1,Visit::ObserveOnly);
 let path=r"C:\Work\Nested\a\b\c\d\e";
 let visits=plan.coverage(path).unwrap();assert_eq!(visits[1].1,Visit::Outside);assert_eq!(visits[2].1,Visit::Walk);
 let edge=format!(r"C:\Work\Nested\{}","x\\".repeat(31)+"x");
 assert_eq!(plan.coverage(&edge).unwrap()[2].1,Visit::ObserveOnly);
 assert_eq!(plan.coverage(&format!("{edge}\\b")).unwrap()[2].1,Visit::Outside);
}
#[test] fn rejects_protected_alias_reparse_path_depth_and_no_remote_probes(){
 let(s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 for path in [r"C:\PandianData",r"C:\PandianData\Nested",r"C:\pandia~1",r"C:\Product"]{
  assert_eq!(save(&mut db,0,&[req(path,8)],&s,&p),Err(Error::Protected));
 }
 assert_eq!(save(&mut db,0,&[req(r"F:\",8)],&s,&p),Err(Error::Unavailable));assert!(!s.probes.borrow().iter().any(|s|s.starts_with('F')));
 assert_eq!(save(&mut db,0,&[req(r"C:\Link",8)],&s,&p),Err(Error::ReparsePoint));
 assert_eq!(save(&mut db,0,&[req(r"C:\Work",33)],&s,&p),Err(Error::InvalidDepth));
 assert_eq!(save(&mut db,0,&[req(r"C:\Work",8),req(r"c:\work\",8)],&s,&p),Err(Error::DuplicatePath));
 for bad in [r"\\host\share",r"C:foo",r"\\?\C:\foo",r"C:\x:token",r"C:\foo.\bar",r"C:\..\bar",r"C:\CON.exe",r"C:\COM¹.foo"]{
  assert_eq!(normalize(bad),Err(Error::InvalidPath),"{bad}");}
 assert_eq!(count(&db),0);assert!(!view(&db,&s).unwrap().configured);
}
#[test] fn offline_reconnect_media_swap_and_missing_protection_fail_instead_of_widening(){
 let(mut s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 save(&mut db,0,&[req(r"E:\",8),req(r"C:\",8)],&s,&p).unwrap();
 let before=view(&db,&s).unwrap().saved;
 s.dirs.insert(r"e:\".into(),Err(Error::NoMedia));
 let offline=plan(&db,&s,&p).unwrap();assert_eq!(offline.ready.len(),1);assert_eq!(offline.blocked[0].id,before[0].id);
 assert_eq!(save(&mut db,1,&[kept(&before[0],8),kept(&before[1],8)],&s,&p),Ok(2));
 assert_eq!(save(&mut db,2,&[kept(&before[0],2)],&s,&p),Err(Error::NoMedia));
 s.dirs.insert(r"e:\".into(),Ok(vec![d(r"E:\","e","root")]));
 assert_eq!(plan(&db,&s,&p).unwrap().ready.len(),2);
 let mut replacement=d(r"E:\","e","root");replacement.identity.volume_instance=Some("other-guid".into());
 s.dirs.insert(r"e:\".into(),Ok(vec![replacement]));
 let swap=plan(&db,&s,&p).unwrap();assert_eq!(swap.blocked[0].reason,"VolumeChanged");
 assert_eq!(save(&mut db,2,&[req(r"E:\",8)],&s,&p),Err(Error::VolumeChanged));
 s.dirs.remove(r"c:\diagnostics");assert_eq!(plan(&db,&s,&p).unwrap().ready.len(),0);
 assert_eq!(view(&db,&s).unwrap().saved,before);
}
#[test] fn legacy_ids_and_existing_sql_baseline_never_modified_by_scopes(){
 let(s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 db.execute_batch("CREATE TABLE scan_roots(id TEXT PRIMARY KEY,baseline TEXT);INSERT INTO scan_roots VALUES('existing-root','original-baseline');").unwrap();
 let legacy=SavedRoot{id:"existing-root".into(),path:r"C:\Work".into(),depth:4,identity:d(r"C:\Work","c","w1").identity};
 assert_eq!(import_legacy(&mut db,&[legacy.clone()]),Ok(1));assert_eq!(plan(&db,&s,&p).unwrap().ready[0].root,legacy);
 assert_eq!(save(&mut db,0,&[],&s,&p),Err(Error::StaleRevision));
 let prior=|db:&Connection|db.query_row("SELECT baseline FROM scan_roots WHERE id='existing-root'",[],|r|r.get::<_,String>(0)).unwrap();
 assert_eq!(prior(&db),"original-baseline");
 let x=&legacy.identity;
 for status in [Finish::Partial,Finish::Canceled,Finish::Offline,Finish::Failed]{assert!(!eligible_for_publish(1,1,x,Some(x),status));}
 assert!(!eligible_for_publish(1,2,x,Some(x),Finish::Complete));
 assert!(!eligible_for_publish(1,1,x,None,Finish::Complete));
 assert!(!eligible_for_publish(1,1,x,Some(&d(r"C:\Work","c","other").identity),Finish::Complete));
 assert!(eligible_for_publish(1,1,x,Some(x),Finish::Complete));
 assert_eq!(save(&mut db,1,&[],&s,&p),Ok(2));assert_eq!(prior(&db),"original-baseline");
}
#[test] fn same_volume_alias_cannot_widen_scope(){
 let(mut s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 s.kinds.insert('I',DriveKind::Fixed);
 s.dirs.insert(r"i:\".into(),Ok(vec![d(r"I:\","c","root1")]));
 s.dirs.insert(r"i:\outside".into(),Ok(vec![d(r"I:\","c","root1"),d(r"I:\Outside","c","w2")]));
 // Same volume mounted twice: no translation of an already known protected ancestor.
 assert_eq!(save(&mut db,0,&[req(r"I:\",8)],&s,&p),Err(Error::AliasedScope));
 // A distinct directory on the same aliased volume retains independent selection, but multi-letter dispatch is withheld.
 save(&mut db,0,&[req(r"I:\Outside",8),req(r"C:\Work",8)],&s,&p).unwrap();
 let v=plan(&db,&s,&p).unwrap();assert!(v.ready.is_empty());assert_eq!(v.blocked.len(),2);
}
#[test] fn partial_schema_does_not_silently_reset(){
 let(s,p)=six();let mut db=Connection::open_in_memory().unwrap();db.execute_batch("CREATE TABLE scope_picker_meta(x);").unwrap();
 assert!(matches!(view(&db,&s),Err(Error::Persistence)));
 assert_eq!(save(&mut db,0,&[],&s,&p),Err(Error::Persistence));
}
#[test] fn safe_atomic_mirror_rolls_back_selection_and_external_rows(){
 let (s,p)=six();let mut db=Connection::open_in_memory().unwrap();
 db.execute_batch("CREATE TABLE external_roots(id TEXT PRIMARY KEY);").unwrap();
 let rejected=save_with(&mut db,0,&[req(r"D:\",8)],&s,&p,|t,roots|{
  t.execute("INSERT INTO external_roots VALUES(?)",[&roots[0].id])?;Err(Error::InvalidId)
 });
 assert_eq!(rejected,Err(Error::InvalidId));assert!(!view(&db,&s).unwrap().configured);
 assert_eq!(db.query_row("SELECT count(*) FROM external_roots",[],|r|r.get::<_,u8>(0)).unwrap(),0);
 let ok=save_with(&mut db,0,&[req(r"D:\",8)],&s,&p,|t,roots|{
  t.execute("INSERT INTO external_roots VALUES(?)",[&roots[0].id])?;Ok(())
 });
 assert_eq!(ok,Ok(1));
 assert_eq!(db.query_row("SELECT id FROM external_roots",[],|r|r.get::<_,String>(0)).unwrap(),"scope-1");
}

//! Explicit, bounded Windows known-folders menu evidence. Does not launch links,
//! expose shortcut names, read a personal Desktop/Documents, or visit remote roots.
use std::{collections::{BTreeMap,BTreeSet},path::PathBuf};
#[cfg(any(test,windows))]use std::{path::Path,time::Instant};
#[cfg(windows)]use std::time::Duration;
#[derive(Clone)] pub struct KnownFile{pub path:PathBuf,pub volume_id:String,pub file_id:String}
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug)] pub enum Source{CurrentUserPrograms,CommonPrograms}
#[derive(Default)] pub struct Output{pub by_file:BTreeMap<(String,String),BTreeSet<Source>>,pub counts:BTreeMap<&'static str,usize>,pub coverage_complete:bool}
impl Output{fn count(&mut self,s:&'static str){*self.counts.entry(s).or_default()+=1}fn incomplete(&mut self,s:&'static str){self.count(s);self.coverage_complete=false}}
#[cfg(any(windows,test))]
fn maintenance(p:&Path)->bool{let n=p.file_stem().and_then(|x|x.to_str()).unwrap_or("").to_lowercase();
 ["uninstall","unins","repair","updater","setup","installer","update","crashreport","remove","卸载","修复","安装","更新"].iter().any(|x|n.starts_with(x))
 || ["uninstall","repair","updater","setup","installer","crashreport","卸载","修复","安装","更新"].iter().any(|x|n.split(|c:char|!c.is_alphanumeric()).any(|n|n==*x))}
#[cfg(any(windows,test))]
fn key(p:&Path)->Option<String>{
 let s=p.to_str()?.replace('\\',"/");let b=s.as_bytes();
 if b.len()<4||!b[0].is_ascii_alphabetic()||&b[1..3]!=b":/"||s.len()>32760{return None}
 if s[3..].split('/').any(|x|x.is_empty()||x=="."||x==".."||x.ends_with(['.',' '])||x.chars().any(|c|c.is_control()||"<>:\"|?*%".contains(c))){return None}
 Some(s.to_ascii_lowercase())
}
#[cfg(any(windows,test))]
#[derive(Clone)]struct Node{path:PathBuf,kind:Kind}
#[cfg(any(windows,test))]#[derive(Clone,Copy,PartialEq,Eq)]enum Kind{Directory,Link,Other}
#[cfg(any(windows,test))]
#[derive(Debug,PartialEq,Eq)]enum Issue{UnverifiedFolder,NotInScope,ArgumentsOrWorkingDirectory,Untrusted,TargetChanged}
#[cfg(any(windows,test))]
trait ReadMenu{
 fn list(&mut self,p:&Path,remaining:usize)->Result<(Vec<Node>,bool),Issue>;
 fn shortcut(&mut self,p:&Path,allowed:&BTreeMap<String,KnownFile>)->Result<(String,String),Issue>;
}
#[cfg(any(windows,test))]
fn walk(r:&mut impl ReadMenu,roots:Vec<(Source,PathBuf)>,files:&[KnownFile],max_items:usize,max_dir:usize,max_depth:usize,until:Instant,out:&mut Output){
 let mut allowed=BTreeMap::new();let mut conflicts=BTreeSet::new();for f in files{
  if let Some(k)=key(&f.path).filter(|k|k.ends_with(".exe")&&!maintenance(&f.path)){
   if let Some(old)=allowed.insert(k.clone(),f.clone()){if old.file_id!=f.file_id||old.volume_id!=f.volume_id{conflicts.insert(k);}}
  }
 }
 for k in conflicts{allowed.remove(&k);}
 if allowed.is_empty(){out.count("no_selected_executable_identity");return}
 let mut q:std::collections::VecDeque<_>=roots.into_iter().map(|(s,p)|(s,p,0)).collect();
 let mut seen=BTreeSet::new();let mut total=0;let mut dirs=0;
 while let Some((source,folder,depth))=q.pop_front(){
  if Instant::now()>=until{out.incomplete("menu_time_budget");break}
  if dirs>=max_dir||total>=max_items{out.incomplete("menu_item_or_directory_budget");break}
  if !seen.insert((source,folder.clone())){continue}dirs+=1;
  let (mut entries,complete)=match r.list(&folder,max_items-total){Ok(v)=>v,Err(_)=>{out.incomplete("menu_directory_unavailable");continue}};
  total+=entries.len();if !complete{out.incomplete("menu_directory_incomplete")}
  entries.sort_by(|a,b|a.path.cmp(&b.path));
  for n in entries{if Instant::now()>=until{out.incomplete("menu_time_budget");return}
   match n.kind{
    Kind::Directory=>if depth<max_depth{q.push_back((source,n.path,depth+1))}else{out.incomplete("menu_depth_boundary")},
    Kind::Link=>{out.count("menu_shortcut_observed");if maintenance(&n.path){out.count("menu_maintenance_name");continue}
     match r.shortcut(&n.path,&allowed){
      Ok(id)=>{out.by_file.entry(id).or_default().insert(source);out.count("menu_same_identity_shortcut");},
      Err(Issue::NotInScope)=>out.count("menu_target_not_in_selected_files"),
      Err(Issue::ArgumentsOrWorkingDirectory)=>out.count("menu_custom_launch_context_withheld"),
      Err(Issue::TargetChanged)=>out.incomplete("menu_target_identity_changed"),
      Err(_)=>out.count("menu_shortcut_not_static_safe"),
     }
    },Kind::Other=>{}
   }
  }
 }
 *out.counts.entry("menu_directory_count").or_default()+=dirs;
 *out.counts.entry("menu_entries_observed").or_default()+=total;
}
#[cfg(windows)]mod win;
pub fn collect(files:&[KnownFile],explicit_opt_in:bool)->Output{
 let mut o=Output::default();
 if !explicit_opt_in{o.count("menu_not_requested");return o}
 if files.len()>512{o.incomplete("menu_selected_input_limit");return o}
 #[cfg(windows)]{win::collect(files,&mut o);}
 #[cfg(not(windows))]{let _=files;o.incomplete("menu_unsupported_platform");}
 o
}
#[cfg(test)]mod tests{
use super::*;use std::time::Duration;
fn file(path:&str,vol:&str,id:&str)->KnownFile{KnownFile{path:path.into(),volume_id:vol.into(),file_id:id.into()}}
#[derive(Default)]struct Mock{dirs:BTreeMap<PathBuf,Vec<Node>>,results:BTreeMap<PathBuf,(PathBuf,String,String,bool)>,called:Vec<PathBuf>}
impl ReadMenu for Mock{
 fn list(&mut self,p:&Path,limit:usize)->Result<(Vec<Node>,bool),Issue>{let x=self.dirs.get(p).ok_or(Issue::UnverifiedFolder)?;Ok((x.iter().take(limit).cloned().collect(),x.len()<=limit))}
 fn shortcut(&mut self,p:&Path,a:&BTreeMap<String,KnownFile>)->Result<(String,String),Issue>{
  self.called.push(p.into());let (path,v,id,safe)=self.results.get(p).ok_or(Issue::Untrusted)?;let f=a.get(&key(path).ok_or(Issue::NotInScope)?).ok_or(Issue::NotInScope)?;
  if !safe{return Err(Issue::ArgumentsOrWorkingDirectory)} if f.volume_id!=*v||f.file_id!=*id{return Err(Issue::TargetChanged)}Ok((v.clone(),id.clone()))
 }}
fn n(p:&str,kind:Kind)->Node{Node{path:p.into(),kind}}
fn run(m:&mut Mock,files:&[KnownFile],r:&str,item:usize,depth:usize)->Output{
 let mut o=Output{coverage_complete:true,..Default::default()};walk(m,vec![(Source::CurrentUserPrograms,r.into())],files,item,10,depth,Instant::now()+Duration::from_secs(2),&mut o);o
}
#[test]fn private_identity_and_recursive_budget(){
 let f=file("H:/Apps/Leaf/Main.exe","v","file1");let mut m=Mock::default();
 m.dirs.insert("menu".into(),vec![n("menu/Group",Kind::Directory),n("menu/skip.txt",Kind::Other)]);
 m.dirs.insert("menu/Group".into(),vec![n("menu/Group/start.lnk",Kind::Link),n("menu/Group/repair.lnk",Kind::Link)]);
 m.results.insert("menu/Group/start.lnk".into(),(f.path.clone(),"v".into(),"file1".into(),true));
 let o=run(&mut m,&[f.clone()],"menu",32,4);
 assert!(o.coverage_complete);assert_eq!(o.by_file.len(),1);assert_eq!(m.called,vec![PathBuf::from("menu/Group/start.lnk")]);
 assert!(!run(&mut m,&[f.clone()],"menu",16,0).coverage_complete);
 assert!(!run(&mut m,&[f],"menu",1,4).coverage_complete);
}
#[test]fn distinct_objects_and_arguments_never_prove_launch(){
 let f=file("H:/Only/Main.exe","vol","direct");let mut m=Mock::default();m.dirs.insert("m".into(),vec![n("m/wrong.lnk",Kind::Link),n("m/args.lnk",Kind::Link),n("m/other.lnk",Kind::Link)]);
 m.results.insert("m/wrong.lnk".into(),(f.path.clone(),"vol".into(),"replaced".into(),true));
 m.results.insert("m/args.lnk".into(),(f.path.clone(),"vol".into(),"direct".into(),false));
 m.results.insert("m/other.lnk".into(),("H:/Somewhere/Main.exe".into(),"vol".into(),"different".into(),true));
 let o=run(&mut m,&[f],"m",100,4);assert!(o.by_file.is_empty());assert!(!o.coverage_complete);assert_eq!(o.counts["menu_target_not_in_selected_files"],1);assert_eq!(o.counts["menu_custom_launch_context_withheld"],1)
}
#[test]fn no_auto_and_key_collisions_refuse(){
 assert!(collect(&[],false).by_file.is_empty());assert_eq!(collect(&[],false).counts["menu_not_requested"],1);
 for bad in [r"\\server\share\App.exe",r"..\Other.exe","https://foo/entry","A:/Apps/../Main.exe"]{assert!(key(Path::new(bad)).is_none())}
 let mut m=Mock::default();let o=run(&mut m,&[file("H:/A/Main.exe","v","a"),file("h:/a/main.exe","v","b")],"unused",5,0);
 assert!(o.by_file.is_empty());assert!(m.called.is_empty());
}
}

mod paged;
pub use paged::{Limits as MenuLimits,ResultData as MenuResult,Stats as MenuStats};
pub fn collect_paged(files:&[KnownFile],selected:bool,limits:MenuLimits,mut stop:impl FnMut()->bool)->MenuResult{
    let Some(limits)=limits.bounded()else{return paged::empty("menu_invalid_limits",false)};
    if !selected{return paged::empty("menu_not_requested",false)}
    if files.is_empty(){return paged::empty("menu_no_selected_executables",true)}
    if files.len()>16_384{return paged::empty("menu_selected_input_limit",false)}
    if stop(){let mut r=paged::empty("menu_cancel_before_open",false);r.stats.canceled=true;return r}
    #[cfg(windows)] {win::collect_paged(files,limits,stop)}
    #[cfg(not(windows))] {let _=(limits,stop);paged::empty("menu_unsupported_platform",false)}
}

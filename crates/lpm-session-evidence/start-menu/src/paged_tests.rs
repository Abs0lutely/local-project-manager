use super::*;
#[derive(Default)]
struct Memory{
    children:BTreeMap<PathBuf,Vec<Node>>,overlay:BTreeMap<PathBuf,(String,String,bool)>,
    names:BTreeMap<PathBuf,usize>,calls:usize,
}
impl MenuStream for Memory{
    type Cursor=std::vec::IntoIter<Node>;
    fn open(&mut self,p:&Path)->Result<Self::Cursor,Issue>{
        *self.names.entry(p.to_owned()).or_default()+=1;
        self.children.get(p).cloned().map(Vec::into_iter).ok_or(Issue::UnverifiedFolder)
    }
    fn next(&mut self,c:&mut Self::Cursor)->Result<Option<Node>,Issue>{Ok(c.next())}
    fn shortcut(&mut self,_:&mut Self::Cursor,p:&Path,allowed:&BTreeMap<String,KnownFile>)->Result<(String,String),Issue>{
        self.calls+=1;
        let (target,id,clean)=self.overlay.get(p).ok_or(Issue::NotInScope)?;
        if !clean{return Err(Issue::ArgumentsOrWorkingDirectory)}
        let f=allowed.get(target).ok_or(Issue::NotInScope)?;
        if &f.file_id!=id{return Err(Issue::TargetChanged)}
        Ok((f.volume_id.clone(),id.clone()))
    }
}
fn world()->(Memory,Vec<KnownFile>,Vec<(Source,PathBuf)>){
    let mut r=Memory::default();let a:PathBuf="C:/Start/User".into();let b:PathBuf="C:/Start/Common".into();
    let f=vec![KnownFile{path:"D:/Installed/Vale/bin/run.exe".into(),volume_id:"a".into(),file_id:"file-1".into()},
        KnownFile{path:"E:/Tools/Dune/bin/start.exe".into(),volume_id:"b".into(),file_id:"file-2".into()}];
    let mut children=(0..4512).map(|i|Node{path:a.join(format!("notes-{i}.tmp")),kind:Kind::Other}).collect::<Vec<_>>();
    for (i,root) in [&a,&b].into_iter().enumerate(){
        let short=root.join("Activation.lnk");
        let n=Node{path:short.clone(),kind:Kind::Link};
        if i==0{children.push(n);}else{r.children.insert(b.clone(),vec![n,Node{path:b.join("Params.lnk"),kind:Kind::Link}]);}
        r.overlay.insert(short,(key(&f[i].path).unwrap(),f[i].file_id.clone(),true));
    }
    r.overlay.insert(b.join("Params.lnk"),(key(&f[0].path).unwrap(),f[0].file_id.clone(),false));
    r.children.insert(a.clone(),children);
    (r,f,vec![(Source::CurrentUserPrograms,a.clone()),(Source::CommonPrograms,b),(Source::CurrentUserPrograms,a)])
}
#[test]
fn multi_root_index_drains_more_than_old_limit_without_repeated_enumeration(){
    let (mut r,files,roots)=world();let mut state=Crawl::new(roots,&files,Limits{page_items:64,..Limits::default()});
    state.page(&mut r,&mut ||false);assert!(!state.result.stats.done);
    assert_eq!(state.result.output.by_file.len(),0);
    while !state.result.stats.done{state.page(&mut r,&mut ||false);}
    assert!(state.result.output.coverage_complete);
    assert_eq!(state.result.stats.items,4515);assert!(state.result.stats.pages>70);
    assert_eq!(state.result.stats.open_attempts,2);assert_eq!(state.result.stats.repeated_dirs,1);
    assert_eq!(r.names.values().copied().collect::<Vec<_>>(),[1,1]);assert_eq!(r.calls,3);
    assert_eq!(state.result.output.by_file.len(),2);
    assert_eq!(state.result.output.counts["menu_custom_launch_context_withheld"],1);
}
#[test]
fn cancel_and_hard_page_limit_are_not_complete(){
    let (mut r,f,roots)=world();let mut state=Crawl::new(roots.clone(),&f,Limits{page_items:64,max_pages:2,..Limits::default()});
    while !state.result.stats.done{state.page(&mut r,&mut ||false);}
    assert!(!state.result.output.coverage_complete);assert_eq!(state.result.stats.pages,2);
    assert_eq!(state.result.output.counts["menu_page_limit"],1);
    let mut state=Crawl::new(roots,&f,Limits{page_items:64,..Limits::default()});
    let mut n=0;state.page(&mut r,&mut ||{n+=1;n==27});
    assert!(state.result.stats.canceled);assert!(state.result.stats.pending_dirs>0);assert!(!state.result.output.coverage_complete);
    assert_eq!(state.result.stats.items,25);
}

//! Bounded, side-effect-free loose Git/standard v2 index reader.
//! Never spawns Git, executes hooks/filters, or consults another repo, remote or user config.
use crate::{excluded,join,relative,pinned::Dir,Config,Walk};
use flate2::read::ZlibDecoder;
use sha1::{Digest,Sha1};
use serde_json::{json,Value};
use std::{collections::BTreeMap,io::{Read,ErrorKind}};

const MAX_INDEX:usize=128*1024;
const MAX_ITEMS:usize=128;
const MAX_OBJECT:usize=128*1024;
const MAX_REPO_BYTES:usize=2*1024*1024;
const MAX_LOOKUPS:usize=512;
static ZERO:[u8;20]=[0;20];
type Hash=[u8;20];
type Snapshot=BTreeMap<String,(u32,Hash)>;
fn be32(buf:&[u8],at:usize)->Option<u32>{Some(u32::from_be_bytes(buf.get(at..at+4)?.try_into().ok()?))}
fn hash_hex(oid:&Hash)->String{oid.iter().map(|b|format!("{b:02x}")).collect()}
fn oid(s:&str)->Option<Hash>{
    if s.len()!=40||!s.bytes().all(|v|v.is_ascii_hexdigit()){return None}
    let mut out=ZERO;
    for (i,b) in out.iter_mut().enumerate(){*b=u8::from_str_radix(&s[2*i..2*i+2],16).ok()?;}
    (out!=ZERO).then_some(out)
}
fn index(bytes:&[u8])->Option<Snapshot>{
    let tail=bytes.len().checked_sub(20)?;
    if !bytes.starts_with(b"DIRC")||be32(bytes,4)?!=2||&Sha1::digest(bytes.get(..tail)?)[..]!=bytes.get(tail..)?{return None}
    let n=be32(bytes,8)? as usize;
    if n>MAX_ITEMS{return None}
    let mut at=12;
    let mut out=BTreeMap::new();
    for _ in 0..n {
        let entry=at;
        let mode=be32(bytes,at+24)?;
        if !matches!(mode,0o100644|0o100755){return None}
        let h:Hash=bytes.get(at+40..at+60)?.try_into().ok()?;
        if h==ZERO{return None}
        let flags=u16::from_be_bytes(bytes.get(at+60..at+62)?.try_into().ok()?);
        if flags&0xf000!=0{return None}
        at+=62;
        let name_end=bytes.get(at..tail)?.iter().position(|b|*b==0)?.checked_add(at)?;
        let path=std::str::from_utf8(bytes.get(at..name_end)?).ok()?;
        if !relative(path)||(flags&0xfff) as usize!=path.len().min(0xfff)||out.contains_key(path){return None}
        out.insert(path.to_owned(),(mode,h));
        let padded=(name_end-entry+1).div_ceil(8)*8;
        if bytes.get(name_end..entry+padded)?.iter().any(|b|*b!=0){return None}
        at=entry+padded;
    }
    // Do not use indexes containing any extension other than ordinary TREE cache or EOIE metadata.
    while at<tail{
        let tag=bytes.get(at..at+4)?;
        if tag!=b"TREE"&&tag!=b"EOIE"{return None}
        let len=be32(bytes,at+4)? as usize;
        at=at.checked_add(8)?.checked_add(len)?;
    }
    if at!=tail{return None}
    Some(out)
}
#[derive(Default)]
struct Limited { bytes:usize, lookups:usize }
struct Scope<'a> {root:&'a Dir,cfg:&'a Config,common:&'a str,local:&'a str,limit:Limited}
impl Scope<'_>{
    fn read(&mut self,path:&str,cap:usize)->Option<Vec<u8>>{
        if !relative(path)||excluded(self.cfg,path)||self.limit.lookups>=MAX_LOOKUPS{return None}
        self.limit.lookups+=1;
        let (b,cut)=self.root.read_relative(path,cap).ok()?;
        self.limit.bytes=self.limit.bytes.checked_add(b.len())?;
        (!cut&&self.limit.bytes<=MAX_REPO_BYTES).then_some(b)
    }
    fn missing(&self,path:&str)->bool {
        if excluded(self.cfg,path){return false}
        matches!(self.root.read_relative(path,0),Err(e) if e.kind()==ErrorKind::NotFound)
    }
    fn object(&mut self,h:&Hash,kind:&str)->Option<Vec<u8>>{
        let hx=hash_hex(h);
        let file=join(self.common,&format!("objects/{}/{}",&hx[..2],&hx[2..]));
        let compressed=self.read(&file,MAX_OBJECT)?;
        let mut inflated=Vec::new();
        let mut decoder=ZlibDecoder::new(&compressed[..]);
        decoder.by_ref().take((MAX_OBJECT+1) as u64).read_to_end(&mut inflated).ok()?;
        if inflated.len()>MAX_OBJECT||decoder.total_in()!=compressed.len() as u64||&Sha1::digest(&inflated)[..]!=h{return None}
        self.limit.bytes=self.limit.bytes.checked_add(inflated.len())?;
        if self.limit.bytes>MAX_REPO_BYTES{return None}
        let nul=inflated.iter().position(|b|*b==0)?;
        let header=std::str::from_utf8(&inflated[..nul]).ok()?;
        let (prefix,bytes)=header.split_once(' ')?;
        if prefix!=kind||bytes.parse::<usize>().ok()?!=inflated.len()-nul-1{return None}
        Some(inflated.split_off(nul+1))
    }
    fn tree(&mut self,h:&Hash,base:&str,depth:u8,s:&mut Snapshot)->Option<()>{
        if depth>16{return None}
        let data=self.object(h,"tree")?;
        let mut at=0;
        while at<data.len(){
            let pos=data.get(at..)?.iter().position(|b|*b==b' ')?+at;
            let mode=std::str::from_utf8(data.get(at..pos)?).ok()?;
            let end=data.get(pos+1..)?.iter().position(|b|*b==0)?+pos+1;
            let name=std::str::from_utf8(data.get(pos+1..end)?).ok()?;
            if !crate::pathish(name)||name.eq_ignore_ascii_case(".git"){return None}
            let path=join(base,name);
            let child:Hash=data.get(end+1..end+21)?.try_into().ok()?;
            if child==ZERO{return None}
            match mode{
                "40000"=>self.tree(&child,&path,depth+1,s)?,
                mode if matches!(mode,"100644"|"100755")=>{
                    if s.len()>=MAX_ITEMS||s.insert(path,(u32::from_str_radix(mode,8).ok()?,child)).is_some(){return None}
                }
                _=>return None,
            }
            at=end+21;
        }
        Some(())
    }
}
fn permitted_config(src:&[u8])->Option<bool>{
    let s=std::str::from_utf8(src).ok()?;
    let mut section="";
    let mut filemode=None;
    for raw in s.lines(){
        let l=raw.trim();
        if l.is_empty()||l.starts_with(['#',';']){continue}
        if let Some(s)=l.strip_prefix('[').and_then(|l|l.strip_suffix(']')){
            section=s.split_ascii_whitespace().next()?;
            if !matches!(section,"core"|"remote"|"branch"|"user"){return None}
            continue;
        }
        let (key,val)=l.split_once('=')?;let k=key.trim();let v=val.trim();
        match (section,k){
            ("core","repositoryformatversion") if v=="0"=>{},
            ("core","bare"|"ignorecase"|"precomposeunicode"|"symlinks"|"logallrefupdates") if matches!(v,"true"|"false")=>{
                if k=="bare"&&v=="true"{return None}
            }
            ("core","filemode") if matches!(v,"true"|"false")=>{
                if filemode.replace(v=="true").is_some(){return None}
            }
            ("remote","url"|"fetch"|"pushurl")|("branch","remote"|"merge")|("user","name"|"email")=>{},
            _=>return None,
        }
    }
    Some(filemode.unwrap_or(true))
}
fn workspace_scoped(p:&str,d:&str)->bool{
    d=="."||p==d||p.strip_prefix(d).is_some_and(|m|m.starts_with('/'))
}
pub(crate) fn assess(state:&Walk,root:&Dir,cfg:&Config,dir:&str,common:&str,local:&str,head:&str)->Value{
    evaluation(state,Scope{root,cfg,common,local,limit:Limited::default()},dir,head)
        .map(|(dirty,by)|json!({"dirty":dirty,"status_basis":by}))
        .unwrap_or_else(||json!({"dirty":"unknown","status_basis":"not_safely_proven"}))
}
fn evaluation(state:&Walk,mut scope:Scope<'_>,dir:&str,head:&str)->Option<(bool,&'static str)>{
    let head_name=join(scope.local,"HEAD");
    let own_head=scope.read(&head_name,1024)?;
    if std::str::from_utf8(&own_head).ok()?.trim()!=head.trim(){return None}
    let config=scope.read(&join(scope.common,"config"),8192)?;
    let filemode=permitted_config(&config)?;
    for forbidden in ["config.worktree","info/attributes","objects/info/alternates","objects/info/http-alternates","shallow"]{
        if !scope.missing(&join(scope.common,forbidden)){return None}
    }
    if scope.local!=scope.common&&!scope.missing(&join(scope.local,"config.worktree")){return None}
    if state.items.keys().any(|p|workspace_scoped(p,dir)&&matches!(crate::leaf(p),".gitmodules"|".gitattributes"|".gitignore")){return None}
    // For a false/clean result, this slice requires full scanned worktree evidence.
    if state.coverage.iter().any(|r|{
        let Some(p)=r["path"].as_str()else{return true};
        workspace_scoped(p,dir)&&r["status"]!="completed"&&r["reason"]!="git_objects_not_traversed"
    }){return None}
    let branch_ref=head.trim().strip_prefix("ref: ").filter(|r|r.starts_with("refs/heads/")&&relative(r));
    let ref_path=branch_ref.map(|name|join(scope.common,name));
    let branch=if let Some(p)=&ref_path{Some(scope.read(p,256)?)}else{None};
    let commit=oid(branch.as_ref().map_or(Some(head.trim()),|x|std::str::from_utf8(x).ok().map(str::trim))?)?;
    let data=scope.object(&commit,"commit")?;
    let first=data.split(|b|*b==b'\n').next()?;
    let tree=oid(std::str::from_utf8(first).ok()?.strip_prefix("tree ")?)?;
    let mut head_tree=Snapshot::new();
    scope.tree(&tree,".",0,&mut head_tree)?;
    let index_path=join(scope.local,"index");
    let bytes=scope.read(&index_path,MAX_INDEX)?;
    let staged=index(&bytes)?;
    let stable=|scope:&mut Scope<'_>|scope.read(&head_name,1024).as_ref()==Some(&own_head)&&
        scope.read(&index_path,MAX_INDEX).as_ref()==Some(&bytes)&&
        ref_path.as_ref().is_none_or(|p|scope.read(p,256).as_ref()==branch.as_ref());
    if staged!=head_tree{return stable(&mut scope).then_some((true,"head_tree_and_validated_index_differ"))}
    for (path,(mode,expected)) in &staged{
        let full=join(dir,path);
        if !state.items.get(&full).is_some_and(|f|f["kind"]=="file"){return None}
        let working=scope.read(&full,MAX_OBJECT)?;
        let baseline=scope.object(expected,"blob")?;
        if working!=baseline{return stable(&mut scope).then_some((true,"tracked_blob_bytes_differ"))}
        #[cfg(target_os="linux")]
        if filemode {
            let measured=state.items.get(&full).and_then(|v|v["unix_user_executable"].as_bool()).unwrap_or(false);
            if measured!=(*mode==0o100755){return stable(&mut scope).then_some((true,"tracked_executable_mode_differs"))}
        }
        #[cfg(not(target_os="linux"))]
        if filemode {let _=mode;return None}
    }
    if state.items.iter().any(|(path,row)|{
        if row["kind"]!="file"||!workspace_scoped(path,dir){return false}
        let rel=if dir=="."{path.as_str()}else{path.strip_prefix(&format!("{dir}/")).unwrap_or(path)};
        rel!=".git"&&!staged.contains_key(rel)
    }) {
        return None // Cannot prove untracked versus ignored under arbitrary Git configuration.
    }
    stable(&mut scope).then_some((false,"observed_tracked_files_match_index_and_head"))
}

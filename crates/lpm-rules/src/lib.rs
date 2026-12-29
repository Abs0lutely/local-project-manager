mod wire_yaml;
mod extract;
pub mod simulation;
pub mod suite_declaration;
pub mod source_declaration;
pub mod shallow_project_names;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
const SIGNALS:&str="installed portable_official third_party_distribution self_deployed suite_distribution suite_launcher course chapter git_repo service_entry independent_cli user_registered static_component environment model_resource user_trained archive_complete archive_partial install_entry_agreement distributor_with_launch_instructions pep668 conda_env node_service python_service csharp_solution go_workspace executable daily_entry maintenance_entry uninstall_entry shortcut_to_primary plausible_launcher_without_source invokes_local_runtime python_distribution_record source_declaration_ambiguous";
const COLORS:&str="builtin pack personal";
const KINDS:&str="app project package learning_collection cli_tool script archive unknown";
const DELIVERY:&str="unknown installed portable repack self_deployed dev_repo";
const PURPOSE:&str="unknown development learning application command_line archival";
fn has(list:&str,v:&str)->bool{list.split_ascii_whitespace().any(|x|x==v)}
fn valid_id(x:&str)->bool{!x.is_empty()&&x.len()<=96&&x.bytes().all(|b|b.is_ascii_alphanumeric()||[b'.',b'-',b'_'].contains(&b))}
fn valid_path(x:&str,glob:bool)->bool{
    x=="."||(!x.is_empty()&&x.len()<=32760&&x.split('/').count()<=64&&x.split('/').all(|s|
        !s.is_empty()&&s!="."&&s!=".."&&s.len()<=1024&&!s.chars().any(|c|c.is_control()||matches!(c,':'|'\\'|'<'|'>'|'"'|'|')||(!glob&&matches!(c,'*'|'?')))))
}
fn strict_rule_path(x:&str,glob:bool)->bool{
    valid_path(x,glob)&&x.split('/').all(|s|!s.ends_with([' ','.']))
}
fn within(path:&str,base:&str)->bool{base=="." || (path.starts_with(base)&&path.as_bytes().get(base.len())==Some(&b'/'))}
fn parent(path:&str)->&str{path.rsplit_once('/').map_or(".",|(parent,_)|parent)}
fn name(path:&str)->&str{path.rsplit('/').next().unwrap_or(path)}

#[derive(Clone,Debug,Deserialize)]
pub struct Observation {
    pub path:String,
    pub kind:String,
    #[serde(default)] pub signals:Vec<String>,
    #[serde(default)] pub text:Option<String>,
    #[serde(default)] pub references:Vec<Reference>,
    #[serde(default)] pub identity:Option<Identity>,
    #[serde(default)] pub details:ObservationDetails,
    #[serde(default)] pub product:Option<Product>,

}
#[derive(Clone,Debug,Default,Deserialize)]
pub struct ObservationDetails {
    #[serde(default)] pub content_truncated:Option<bool>,
    #[serde(default)] pub git:Option<GitDetails>,
    #[serde(default)] pub bytes:Option<u64>,
    #[serde(default)] pub resource_name_only:Option<String>,

}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Product{
    pub name:String,pub publisher:String,pub version:String,pub origin:String,
}
#[derive(Clone,Debug,Deserialize)]
pub struct GitDetails {
    pub kind:String,
    #[serde(default)] pub branch:Option<String>,
    #[serde(default)] pub dirty:Value,
    #[serde(default, deserialize_with="parse_git_basis")] pub status_basis:GitBasis,
}
#[derive(Clone,Copy,Debug,Default,Deserialize,Serialize)]
#[serde(rename_all="snake_case")]
pub enum GitBasis{
    ObservedTrackedFilesMatchIndexAndHead,
    TrackedBlobBytesDiffer,
    HeadTreeAndValidatedIndexDiffer,
    TrackedExecutableModeDiffers,
    #[default] #[serde(other)] NotSafelyProven,
}
fn parse_git_basis<'de,D:serde::Deserializer<'de>>(d:D)->std::result::Result<GitBasis,D::Error>{
    let v=Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="snake_case")]
pub enum UnknownState{Unknown}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
#[serde(untagged)]
pub enum DirtyState{Known(bool),Unknown(UnknownState)}
impl GitDetails{
    fn proven_status(&self)->(DirtyState,GitBasis){
        use GitBasis::*;
        let unknown=(DirtyState::Unknown(UnknownState::Unknown),NotSafelyProven);
        match (self.dirty.as_bool(),self.status_basis){
            (Some(false),ObservedTrackedFilesMatchIndexAndHead)=>(DirtyState::Known(false),self.status_basis),
            (Some(true),TrackedBlobBytesDiffer|HeadTreeAndValidatedIndexDiffer|TrackedExecutableModeDiffers)=>
                (DirtyState::Known(true),self.status_basis),
            _=>unknown,
        }
    }
}
#[derive(Clone,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub struct Identity{pub volume_id:String,pub file_id:String}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference{pub target:String,pub relation:String}
#[derive(Clone,Debug,Deserialize)]
pub struct Input{
    pub schema_version:String,
    pub observations:Vec<Observation>,
    #[serde(default)] pub manual_decisions:Vec<Decision>,
}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision{pub path:String,pub identity:Identity,pub kind:String}
impl Observation{fn has(&self,v:&str)->bool{self.signals.iter().any(|x|x==v)}}
#[derive(Debug,Serialize)]
pub struct Candidate{
    pub path:String,pub kind:String,pub delivery_form:String,pub primary_purpose:String,pub tier:&'static str,
    pub confidence:f64,pub reason:&'static str,pub evidence:Vec<Evidence>,pub entries:Vec<Entry>,
    #[serde(skip_serializing_if="Option::is_none")]pub owner:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]pub identity:Option<Identity>,
    #[serde(skip_serializing_if="Vec::is_empty")]pub extraction_resource_hints:Vec<extract::Hint>,
    pub protected:bool,
    #[serde(skip_serializing_if="std::ops::Not::not")]pub override_retained:bool,
    #[serde(skip_serializing_if="std::ops::Not::not")]pub requires_review:bool,
    #[serde(skip_serializing_if="std::ops::Not::not")]
    pub invokes_local_runtime:bool,
    #[serde(skip_serializing_if="Vec::is_empty")]pub declared_evidence:Vec<DeclaredEvidence>,
    #[serde(skip_serializing_if="Option::is_none")]pub archive_state:Option<&'static str>,
}
#[derive(Clone,Debug,Serialize)]
pub struct DeclaredEvidence{pub fact:&'static str,pub path:String}
#[derive(Debug,Serialize)]
pub struct Evidence{pub rule:String,pub source:String,pub confidence:f64,pub kind:String,pub delivery:String,
 #[serde(skip_serializing_if="Option::is_none")]pub pack_id:Option<String>,#[serde(skip_serializing_if="Option::is_none")]pub pack_version:Option<String>}
#[derive(Debug,Serialize)]
pub struct Entry{pub path:String,pub role:&'static str,pub requires_review:bool}
#[derive(Debug,Serialize)]
pub struct Exclusion{pub path:String,pub reason:&'static str,pub rule_id:String}
#[derive(Debug,Serialize,PartialEq,Eq,PartialOrd,Ord)]
pub struct Relation{pub from:String,pub to:String,pub kind:String}
#[derive(Debug,Serialize)]
pub struct Output{
    pub schema_version:&'static str,pub candidates:Vec<Candidate>,pub relations:BTreeSet<Relation>,pub exclusions:Vec<Exclusion>,
    pub resources:Vec<Resource>,
    pub deployments:Vec<Deployment>,
    pub deployment_groups:Vec<DeploymentGroup>,
    pub resource_identities:Vec<ResourceIdentity>,
}
#[derive(Debug,Serialize)]
pub struct DeploymentGroup {
    pub paths:Vec<String>,pub representative:String,pub basis:&'static str,
}
#[derive(Debug,Serialize)]
pub struct ResourceIdentity {
    pub aliases:Vec<String>,pub count_once:bool,pub physical_bytes:u64,
}
#[derive(Debug,Serialize)]
pub struct Deployment {
    pub path:String,pub branch:Option<String>,pub dirty:DirtyState,pub status_basis:GitBasis,pub upstream:&'static str,
    pub independent:bool,pub git_source:String,
}
#[derive(Debug,Serialize)]
pub struct Resource{pub path:String,pub kind:&'static str,pub protected:bool}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pack{
    schema_version:String,min_app_version:String,pack_id:String,version:String,rules:Vec<WireRule>,#[serde(default,rename="name")] _name:Option<String>,#[serde(default,rename="author")] _author:Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRule{
    id:String,priority_tier:String,target_kind:String,target_delivery:String,#[serde(default="unknown")]primary_purpose:String,
    confidence:f64,when:Value,#[serde(default)]extract:Option<extract::Wire>,
}
fn unknown()->String{"unknown".into()}
enum Expr{
    All(Vec<Expr>),Any(Vec<Expr>),Not(Box<Expr>),Signal(String),File(Vec<String>,bool),Dir(Vec<String>,bool),
    FileGlob(FilePatterns),Name(Vec<Regex>),PathNot(Vec<String>),Doc{files:FilePatterns,keywords:Vec<String>},
    Json{file:String,keys:Vec<String>},StaticKeys{file:String,keys:Vec<String>,toml:bool},Pe{fields:Vec<(String,String)>},Parent(String),Child(usize),
}
struct Rule{wire:WireRule,expr:Expr,tier:u8,extraction:Option<extract::Compiled>,pack_id:String,pack_version:String}
pub struct Rules(Vec<Rule>);
fn vec_str(v:Value,limit:usize)->Result<Vec<String>>{
    let a:Vec<String>=serde_json::from_value(v).map_err(|_|"invalid string list")?;
    if a.is_empty()||a.len()>64||a.iter().any(|s|s.is_empty()||s.len()>limit){return Err("string list limits");}
    Ok(a)
}
fn path_vec(v:Value,glob:bool)->Result<Vec<String>>{
    let list=vec_str(v,512)?;
    if list.iter().any(|v|v=="."||!strict_rule_path(v,glob)){return Err("invalid rule relative path");}
    Ok(list)
}
fn glob_compile(s:&str)->Result<Regex>{
    let mut p=String::from("(?i)\\A");
    let mut it=s.chars().peekable();
    while let Some(c)=it.next(){
        match c{
            '*' if it.peek()==Some(&'*')=>{it.next(); if it.peek()==Some(&'/'){it.next();p.push_str("(?:[^/]+/)*");}else{p.push_str(".*");}},
            '*'=>p.push_str("[^/]*"),
            '?'=>p.push_str("[^/]"),
            _=>p.push_str(&regex::escape(&c.to_string())),
        }
    }
    p.push_str("\\z");
    RegexBuilder::new(&p).size_limit(256*1024).dfa_size_limit(256*1024).build().map_err(|_|"invalid glob")
}
fn globs(v:Value)->Result<Vec<Regex>>{path_vec(v,true)?.iter().map(|s|glob_compile(s)).collect()}
/// Only a pure "*.<ASCII token>" or a direct glob (no '/' or '**') can
/// restrict its search without changing the original Unicode regex semantics.
/// General recursive rules still use their original, bounded traversal.
struct FilePatterns { compiled:Vec<Regex>,direct:bool,exts:Option<BTreeSet<String>> }
impl FilePatterns {
    fn compile(v:Value)->Result<Self>{
        let raw=path_vec(v,true)?;
        let direct=raw.iter().all(|p|!p.contains('/')&&!p.contains("**"));
        let exts=raw.iter().map(|p|p.strip_prefix("*.").filter(|e|!e.is_empty()&&e.bytes().all(|b|b.is_ascii_alphanumeric())).map(str::to_ascii_lowercase)).collect::<Option<BTreeSet<_>>>();
        Ok(Self{compiled:raw.iter().map(|p|glob_compile(p)).collect::<Result<_>>()?,direct,exts})
    }
}
fn expr(v:Value,depth:usize,nodes:&mut usize)->Result<Expr>{
    *nodes+=1;
    if *nodes>5000||depth>12{return Err("rule AST limits");}
    let Value::Object(o)=v else{return Err("condition is not an object")};
    if o.len()!=1{return Err("condition needs exactly one operator");}
    let (k,v)=o.into_iter().next().ok_or("empty condition")?;
    Ok(match k.as_str(){
        "all"|"any"=>{
            let Value::Array(a)=v else{return Err("expected condition array")};
            if a.is_empty()||a.len()>64{return Err("condition array limits");}
            let inner=a.into_iter().map(|v|expr(v,depth+1,nodes)).collect::<Result<Vec<_>>>()?;
            if k=="all"{Expr::All(inner)}else{Expr::Any(inner)}
        },
        "not"=>Expr::Not(Box::new(expr(v,depth+1,nodes)?)),
        "signal"=>{
            let v=v.as_str().filter(|v|has(SIGNALS,v)).ok_or("unknown signal")?;
            Expr::Signal(v.into())
        },
        "has_windows_uninstall_entry"=>bool_expr(v,"installed")?,
        "has_shortcut_pointing_here"=>bool_expr(v,"shortcut_to_primary")?,
        "has_git_repo"=>bool_expr(v,"git_repo")?,
        "env_detected"=>bool_expr(v,"environment")?,
        "file_exists_any"|"file_exists_all"=>Expr::File(path_vec(v,false)?,k.ends_with("_all")),
        "dir_exists_any"|"dir_exists_all"=>Expr::Dir(path_vec(v,false)?,k.ends_with("_all")),
        "file_matches_glob"=>Expr::FileGlob(FilePatterns::compile(v)?),
        "dir_name_matches"=>Expr::Name(globs(v)?),
        "path_segment_not_in"=>Expr::PathNot(path_vec(v,false)?),
        "doc_contains_any"=>{
            let Value::Object(mut o)=v else{return Err("invalid doc operand")};
            if o.len()!=2{return Err("invalid doc fields");}
            Expr::Doc{files:FilePatterns::compile(o.remove("files").ok_or("doc needs files")?)?,
                keywords:vec_str(o.remove("keywords").ok_or("doc needs keywords")?,512)?}
        },
        "json_has_keys"=>{
            let Value::Object(mut o)=v else{return Err("invalid json operand")};
            if o.len()!=2{return Err("invalid json fields");}
            let file=o.remove("file").and_then(|s|s.as_str().map(str::to_owned)).filter(|s|s!="."&&strict_rule_path(s,false)).ok_or("invalid JSON filename")?;
            Expr::Json{file,keys:vec_str(o.remove("keys").ok_or("json needs keys")?,128)?}
        },
        "toml_has_keys"|"yaml_has_keys"=>{
            let Value::Object(mut o)=v else{return Err("invalid metadata keys operand")};if o.len()!=2{return Err("unsupported metadata key options")}
            let file=o.remove("file").and_then(|s|s.as_str().map(str::to_owned)).filter(|s|s!="."&&strict_rule_path(s,false)).ok_or("invalid metadata filename")?;
            let keys=vec_str(o.remove("keys").ok_or("missing metadata keys")?,128)?;
            if keys.iter().any(|k|!valid_id(k)){return Err("invalid metadata key")}
            Expr::StaticKeys{file,keys,toml:k=="toml_has_keys"}
        },
        "exe_product_info_matches"=>{
            let Value::Object(o)=v else{return Err("invalid PE fields")};if o.is_empty()||o.len()>3{return Err("invalid PE fields")}
            let mut fields=Vec::new();for (k,v) in o{if !["name","publisher","version"].contains(&k.as_str()){return Err("unknown PE key")}
             let s=v.as_str().filter(|s|!s.trim().is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)).ok_or("invalid PE literal")?;
             fields.push((k,s.trim().to_lowercase()));}
            Expr::Pe{fields}
        },
        "parent_has_rule_match"=>Expr::Parent(v.as_str().filter(|id|valid_id(id)).ok_or("parent rule id must be literal")?.into()),
        "child_count_gte"=>Expr::Child(v.as_u64().and_then(|x|usize::try_from(x).ok()).filter(|x|*x>0&&*x<=100000).ok_or("invalid child count")?),
        _=>return Err("unsupported rule operator"),
    })
}
fn bool_expr(v:Value,s:&str)->Result<Expr>{
    match v.as_bool(){Some(true)=>Ok(Expr::Signal(s.into())),Some(false)=>Ok(Expr::Not(Box::new(Expr::Signal(s.into())))),None=>Err("invalid Boolean condition")}
}
/// The full bounded compiler is the import validator; tier comes from
/// the actual source, never from an external file's priority declaration.
#[derive(Debug,Serialize)]
pub struct ImportMetadata {
 pub pack_id:String,pub version:String,pub name:String,pub author:String,
 pub rule_count:usize,pub schema_version:String,pub min_app_version:String,
}
pub fn validate_import(bytes:&[u8])->Result<ImportMetadata>{
 let raw=wire_yaml::parse(bytes)?;
 // Per-regex compiled size is bounded by the existing compiler. Aggregate
 // count and input budget also bound the total retained regex work.
 fn pattern_budget(v:&Value,n:&mut usize,total:&mut usize)->Result<()>{
   match v{
    Value::Object(m)=>for (k,x) in m{
     if ["glob","files","exclude_names","if_name_matches","file_matches_glob","dir_name_matches"].contains(&k.as_str()){
      if let Some(a)=x.as_array(){for p in a.iter().filter_map(Value::as_str){
       *n+=1;*total+=p.len();if *n>256||*total>32*1024{return Err("aggregate pattern budget")}
      }}
     }
     pattern_budget(x,n,total)?;
    },
    Value::Array(a)=>for x in a{pattern_budget(x,n,total)?},
    _=>{},
   }
   Ok(())
 }
 pattern_budget(&raw,&mut 0,&mut 0)?;
 Rules::compile(Some(bytes))?;
 let p:Pack=serde_json::from_value(raw).map_err(|_|"invalid rule package")?;
 if p.rules.is_empty(){return Err("empty rule package")}
 let valid_label=|s:&str,max:usize|!s.is_empty()&&s.len()<=max&&!s.chars().any(char::is_control);
 let name=p._name.unwrap_or_else(||p.pack_id.clone());let author=p._author.unwrap_or_default();
 if !valid_label(&name,256)||(!author.is_empty()&&!valid_label(&author,256)){return Err("invalid package metadata label")}
 if p.pack_id.starts_with("builtin.")||p.pack_id.starts_with("personal."){return Err("reserved imported package namespace")}
 Ok(ImportMetadata{pack_id:p.pack_id,version:p.version,name,author,rule_count:p.rules.len(),schema_version:p.schema_version,min_app_version:p.min_app_version})
}
impl Rules{
    pub fn compile(extra:Option<&[u8]>)->Result<Self>{
        Self::compile_layers(extra,None)
    }
    /// Personal provenance may be supplied ONLY by the explicit local-owner route.
    /// External files cannot promote their own declarations to this tier.
    pub fn compile_layers(extra:Option<&[u8]>,personal:Option<&[u8]>)->Result<Self>{
        Self::compile_iter(extra.into_iter().map(|x|(x,2)).chain(personal.map(|x|(x,3))))
    }
    pub fn compile_active(packs:&[&[u8]])->Result<Self>{
        if packs.len()>4{return Err("active package limit")}
        let mut count=0usize;let mut bytes=0usize;
        for p in packs{count+=validate_import(p)?.rule_count;bytes+=p.len();}
        if count>64||bytes>1024*1024{return Err("active rule aggregate limit")}
        let out=Self::compile_iter(packs.iter().map(|x|(*x,2)))?;
        fn has_parent(e:&Expr)->bool{match e{Expr::Parent(_)=>true,Expr::All(v)|Expr::Any(v)=>v.iter().any(has_parent),Expr::Not(e)=>has_parent(e),_=>false}}
        if out.0.iter().any(|r|r.tier==2&&has_parent(&r.expr)){return Err("当前正式扫描尚不支持外部规则的父级关系条件（parent_has_rule_match），不能启用")}
        if out.0.iter().any(|r|r.tier==2&&r.extraction.as_ref().is_some_and(|x|x.has_resource_patterns())){return Err("当前正式扫描尚不支持外部规则的共享资源抽取（shared_resources），不能启用")}
        Ok(out)
    }
    fn compile_iter<'a>(extra:impl Iterator<Item=(&'a [u8],u8)>)->Result<Self>{
        let mut out=Vec::new(); let mut nodes=0; let mut ids=HashSet::new();
        for (bytes,tier) in std::iter::once((include_bytes!("rules.json").as_slice(),1)).chain(extra){
            if bytes.len()>512*1024{return Err("rule package bytes limit");}
            let p:Pack=serde_json::from_value(wire_yaml::parse(bytes)?).map_err(|_|"invalid or unsupported rule package schema")?;
            if p.schema_version!="1.0"||!(p.min_app_version=="0.1.0"||p.min_app_version=="0.0.0")
                || !valid_id(&p.pack_id)||!valid_id(&p.version)||p.rules.len()>200{return Err("rule package compatibility or bounds");}
            for mut wire in p.rules{
                if !valid_id(&wire.id)||!ids.insert(wire.id.clone())||!has(COLORS,&wire.priority_tier)
                    ||!has(KINDS,&wire.target_kind)||!has(DELIVERY,&wire.target_delivery)||!has(PURPOSE,&wire.primary_purpose)
                    ||!(0.0..=1.0).contains(&wire.confidence){return Err("invalid rule fields or duplicate rule id");}
                // An untrusted file cannot promote itself into the personal tier.
                wire.priority_tier=(match tier{1=>"builtin",2=>"pack",_=>"personal"}).into();
                let conditions=std::mem::take(&mut wire.when);
                let e=expr(conditions,1,&mut nodes)?;
                let extraction=wire.extract.take().map(|q|q.compile()).transpose()?;
                out.push(Rule{wire,expr:e,tier,extraction,pack_id:p.pack_id.clone(),pack_version:p.version.clone()});
            }
        }
        fn validate(e:&Expr,ids:&HashSet<String>)->bool{match e{Expr::Parent(id)=>ids.contains(id),Expr::All(v)|Expr::Any(v)=>v.iter().all(|e|validate(e,ids)),Expr::Not(e)=>validate(e,ids),_=>true}}
        if out.iter().any(|r|!validate(&r.expr,&ids)){return Err("unknown parent rule reference")}
        Ok(Self(out))
    }
}
struct Tree<'a>{
    direct_ext:BTreeMap<&'a str,BTreeMap<String,Vec<&'a Observation>>>,
    obs:BTreeMap<&'a str,&'a Observation>,children:BTreeMap<&'a str,Vec<&'a Observation>>,
    blockers:BTreeMap<&'a str,&'static str>, parent_matches:BTreeMap<String,BTreeSet<String>>,
}
impl<'a> Tree<'a>{
    fn same(&self,base:&str,rel:&str,kind:&str)->bool{
        let p=if base=="."{rel.into()}else{format!("{base}/{rel}")};
        self.obs.get(p.as_str()).is_some_and(|o|o.kind==kind)&&self.blocker(&p).is_none()
    }
    fn children(&self,base:&str)->impl Iterator<Item=&'a Observation>+Clone+'_{
        self.children.get(base).into_iter().flatten().copied()
    }
    fn blocker(&self,path:&str)->Option<&'static str>{
        let mut p=path;
        loop{
            if let Some(r)=self.blockers.get(p){return Some(r);}
            if p=="."{return None;}
            p=parent(p);
        }
    }
    fn files_matching(&self,base:&str,patterns:&FilePatterns,mut pred:impl FnMut(&Observation)->bool,deadline:Instant)->Result<bool>{
        let pre=if base=="."{String::new()}else{format!("{base}/")};
        let mut eligible=|o:&Observation|->Result<bool>{
            if Instant::now()>deadline{return Err("condition time budget");}
            Ok(o.kind=="file"&&patterns.compiled.iter().any(|rx|rx.is_match(&o.path[pre.len()..]))&&self.blocker(&o.path).is_none()&&pred(o))
        };
        if let Some(keys)=&patterns.exts {
            // Non-ASCII suffixes can be Unicode case-fold equivalents (e.g. ſ).
            // Recheck all of them with the original regex; never infer a match from the index.
            if let Some(by)=self.direct_ext.get(base){
                for k in keys.iter().map(String::as_str).chain(std::iter::once("#unicode")){
                    for o in by.get(k).into_iter().flatten(){if eligible(o)?{return Ok(true)}}
                }
            }
            return Ok(false)
        }
        if patterns.direct{
            for o in self.children(base){if eligible(o)?{return Ok(true)}}return Ok(false)
        }
        for (p,o) in self.obs.range(pre.as_str()..){
            if !p.starts_with(&pre){break}if eligible(o)?{return Ok(true)}
        }
        Ok(false)
    }
}
impl Expr{
    // Truth + positive supporting evidence. NOT never proves existence.
    fn eval(&self,o:&Observation,t:&Tree,deadline:Instant)->Result<(bool,bool)>{
        if Instant::now()>deadline{return Err("condition time budget");}
        let yes=|b|(b,b);
        Ok(match self{
            Expr::All(es)=>{
                let mut has_positive=false;
                for e in es{let(y,p)=e.eval(o,t,deadline)?;if !y{return Ok((false,false));} has_positive|=p;}
                (true,has_positive)
            },
            Expr::Any(es)=>{
                let mut any=false;
                for e in es{let(y,p)=e.eval(o,t,deadline)?;if y&&p{return Ok((true,true));}any|=y;}
                (any,false)
            },
            Expr::Not(e)=>(!e.eval(o,t,deadline)?.0,false),
            Expr::Signal(s)=>yes(o.has(s)),
            Expr::File(p,all)=>yes(if *all{p.iter().all(|v|t.same(&o.path,v,"file"))}else{p.iter().any(|v|t.same(&o.path,v,"file"))}),
            Expr::Dir(p,all)=>yes(if *all{p.iter().all(|v|t.same(&o.path,v,"directory"))}else{p.iter().any(|v|t.same(&o.path,v,"directory"))}),
            Expr::Name(r)=>yes(r.iter().any(|r|r.is_match(name(&o.path)))),
            Expr::PathNot(p)=>(!o.path.split('/').any(|seg|p.iter().any(|n|n.eq_ignore_ascii_case(seg))),false),
            Expr::FileGlob(r)=>yes(t.files_matching(&o.path,r,|_|true,deadline)?),
            Expr::Doc{files,keywords}=>yes(t.files_matching(&o.path,files,|f|f.text.as_ref().is_some_and(|v|
                keywords.iter().any(|kw|v.contains(kw))),deadline)?),
            Expr::Json{file,keys}=>{
                let path=if o.path=="."{file.into()}else{format!("{}/{file}",o.path)};
                let data=t.obs.get(path.as_str()).filter(|f|f.kind=="file").and_then(|f|f.text.as_deref());
                yes(t.blocker(&path).is_none()&&data.and_then(|s|serde_json::from_str::<Value>(s).ok()).and_then(|d|
                    d.as_object().map(|m|keys.iter().all(|k|m.contains_key(k)))).unwrap_or(false))
            },
            Expr::StaticKeys{file,keys,toml}=>{
                let p=if o.path=="." {file.clone()}else{format!("{}/{}",o.path,file)};
                let v=t.obs.get(p.as_str()).filter(|o|o.kind=="file"&&t.blocker(&p).is_none()).and_then(|o|o.text.as_ref()).filter(|s|s.len()<=8192)
                    .and_then(|s|if *toml{::toml::from_str::<::toml::Table>(s).ok().and_then(|m|serde_json::to_value(m).ok())}else{wire_yaml::parse(s.as_bytes()).ok()});
                yes(v.as_ref().and_then(Value::as_object).is_some_and(|m|keys.iter().all(|k|m.contains_key(k))))
            },
            Expr::Pe{fields}=>{
                let matches=|v:&Observation|v.product.as_ref().is_some_and(|p|p.origin=="pe"&&fields.iter().all(|(k,x)|match k.as_str(){"name"=>&p.name,"publisher"=>&p.publisher,_=>&p.version}.trim().to_lowercase()==*x));
                yes(matches(o)||t.children(&o.path).any(|c|c.kind=="file"&&t.blocker(&c.path).is_none()&&matches(c)))
            },
            Expr::Parent(id)=>yes(o.path!="."&&t.parent_matches.get(parent(&o.path)).is_some_and(|ids|ids.contains(id))),
            Expr::Child(n)=>yes(t.children(&o.path).filter(|c|c.kind=="directory"&&t.blocker(&c.path).is_none()).take(*n).count()>=*n),
        })
    }
}
fn valid_identity(i:&Identity)->bool{valid_id(&i.file_id)&&valid_id(&i.volume_id)}
fn tree(input:&Input)->Result<Tree<'_>>{
    if input.schema_version!="1.0"||input.observations.len()>150000||input.manual_decisions.len()>20000{return Err("unsupported observation version or limits");}
    let mut t=Tree{obs:BTreeMap::new(),children:BTreeMap::new(),direct_ext:BTreeMap::new(),blockers:BTreeMap::new(),parent_matches:BTreeMap::new()};
    for o in &input.observations{
        if !valid_path(&o.path,false)||!has("directory file",&o.kind)||(o.path=="."&&o.kind!="directory")
            ||o.signals.len()>32||o.signals.iter().any(|x|!has(SIGNALS,x))||o.text.as_ref().is_some_and(|s|s.len()>8192)
            ||o.references.len()>128||o.references.iter().any(|r|!valid_path(&r.target,false)||!has("uses_resource bundled_component worktree_of archive_of workspace_member launches_source distribution_member",&r.relation))
            ||o.identity.as_ref().is_some_and(|i|!valid_identity(i)){return Err("invalid observation fields");}
        if t.obs.insert(&o.path,o).is_some(){return Err("duplicate observation path");}
        if o.path!="."{t.children.entry(parent(&o.path)).or_default().push(o);}
        if o.kind=="file"{
            if let Some((_,e))=name(&o.path).rsplit_once('.') {
                // Indexed ASCII extensions are bounded (rule wire max length 512).
                let key=if !e.is_ascii(){Some("#unicode".to_owned())}else if e.len()<=512&&e.bytes().all(|b|b.is_ascii_alphanumeric()){Some(e.to_ascii_lowercase())}else{None};
                if let Some(key)=key{t.direct_ext.entry(parent(&o.path)).or_default().entry(key).or_default().push(o);}
            }
        }
    }
    for children in t.children.values_mut(){children.sort_by(|a,b|a.path.cmp(&b.path));}
    for o in t.obs.values(){
        if o.path=="."{continue;}
        let p=parent(&o.path);
        if p!="."&&!t.obs.get(p).is_some_and(|d|d.kind=="directory"){return Err("missing observed parent directory");}
        if o.kind!="directory"{continue;}
        let n=name(&o.path).to_ascii_lowercase();
        let p_name=name(p);
        let npm=n=="_npx"&&["npm","npm-cache",".npm"].iter().any(|a|p_name.eq_ignore_ascii_case(a));
        let excluded=if npm{Some("npm_temporary_execution_directory")}
            else if n==".git"{Some("git_internal_directory")}
            else if [".venv","venv"].contains(&n.as_str())||o.has("environment"){Some("environment_not_main")}
            else if ["build","dist","node_modules",".pnpm","__pycache__"].contains(&n.as_str()){Some("generated_or_dependency_directory")}
            else{None};
        let exempt=n!=".git"&&o.has("git_repo")&&o.has("service_entry")&&[
            "package.json","pyproject.toml","Cargo.toml","go.mod","CMakeLists.txt"
        ].iter().any(|f|t.same(&o.path,f,"file"));
        if let Some(reason)=excluded{if !exempt||npm{t.blockers.insert(&o.path,reason);}}
    }
    Ok(t)
}
fn maintenance(o:&Observation)->bool{
    o.has("maintenance_entry")||o.has("uninstall_entry")||{
        let n=name(&o.path).to_ascii_lowercase();
        ["unins","uninstall","updat","repair","crashreport","crashpad","git-credential-"].iter().any(|p|n.starts_with(p))
            || ["卸载","更新","修复","崩溃报告"].iter().any(|p|n.contains(p))
    }
}
fn is_entry(o:&Observation)->bool{
    o.kind=="file"&&(o.has("daily_entry")||o.has("service_entry")||o.has("executable")||maintenance(o)
        || name(&o.path).rsplit_once('.').is_some_and(|(_,ext)|["exe","bat","cmd","sh","ps1"].contains(&ext.to_ascii_lowercase().as_str())))
}
fn entries(t:&Tree,o:&Observation,source:u8)->Vec<Entry>{
    t.children(&o.path).filter(|c|is_entry(c)&&!c.references.iter().any(|r|
        r.relation=="bundled_component"&&r.target==o.path)).map(|c|Entry{
        path:c.path.clone(),role:if maintenance(c){"maintenance"}else{"primary"},requires_review:source>1,
    }).collect()
}
fn winner(o:&Observation,t:&Tree,rules:&Rules,d:Option<&Decision>)->Candidate{
    let mut matches=Vec::new();let mut timeouts=false;
    for r in &rules.0{
        match r.expr.eval(o,t,Instant::now()+Duration::from_millis(50)){
            Ok((true,true))=>matches.push(r),Err(_)=>timeouts=true,_=>{},
        }
    }
    matches.sort_by(|a,b|b.tier.cmp(&a.tier).then_with(||b.wire.confidence.total_cmp(&a.wire.confidence)).then_with(||a.wire.id.cmp(&b.wire.id)));
    let best=matches.first().copied();
    let conflict=best.is_some_and(|u|matches.iter().any(|r|r.tier==u.tier&&(
        r.wire.target_kind!=u.wire.target_kind||r.wire.target_delivery!=u.wire.target_delivery
    )&&u.wire.confidence-r.wire.confidence+1e-9<0.15));
    let mut evidence:Vec<_>=matches.iter().map(|r|Evidence{
        rule:r.wire.id.clone(),source:r.wire.priority_tier.clone(),confidence:r.wire.confidence,kind:r.wire.target_kind.clone(),delivery:r.wire.target_delivery.clone(),pack_id:(r.tier==2).then(||r.pack_id.clone()),pack_version:(r.tier==2).then(||r.pack_version.clone()),
    }).collect();
    let winning=best.map(|r|&r.wire);
    let mut kind=winning.map_or("unknown",|r|&r.target_kind).to_owned();
    let mut delivery=winning.map_or("unknown",|r|&r.target_delivery).to_owned();
    let mut purpose=winning.map_or("unknown",|r|&r.primary_purpose).to_owned();
    let mut score=winning.map_or(0.0,|r|r.confidence);
    if winning.is_some(){
        if o.has("installed")&&o.has("install_entry_agreement"){score+=0.10;}
        if o.has("third_party_distribution")&&o.has("distributor_with_launch_instructions"){score+=0.15;}
    }
    score=score.clamp(0.0,1.0);
    let mut reason=if timeouts{"condition_budget_exceeded"}else if conflict{"rule_conflict"}else if winning.is_none(){"no_positive_rule"}else{"rule_evidence"};
    let mut tier=if timeouts||conflict||score>=0.45&&score<0.8{"pending_review"}else if score>=0.8{"auto_recommended"}else{"excluded_log"};
    if conflict{kind="unknown".into();delivery="unknown".into();}
    if o.has("source_declaration_ambiguous")&&!o.has("installed")&&!timeouts&&!conflict{
        if kind!="project"{kind="unknown".into();purpose="unknown".into();}
        delivery="unknown".into();tier="pending_review";reason="source_declaration_ambiguous";score=score.min(0.69);
    }
    if o.has("archive_partial"){
        kind="archive".into();tier="pending_review";reason="archive_missing_parts";
    }
    if let Some(d)=d{
        if o.identity.as_ref()==Some(&d.identity){
            kind=d.kind.clone();tier="auto_recommended";reason="manual_exact_identity";
            evidence.insert(0,Evidence{rule:"manual.same_file_identity".into(),source:"manual".into(),
                confidence:1.0,kind:kind.clone(),delivery:delivery.clone(),pack_id:None,pack_version:None});
            score=1.0;
        }
        else{tier="pending_review";reason="manual_identity_changed_or_unverified";}
    }
    let mut eps=entries(t,o,best.map_or(0,|r|r.tier));
    let mut hints=vec![];
    if let Some(ex)=best.and_then(|r|r.extraction.as_ref()){
        if !conflict&&!timeouts{
          match ex.run(o,t){Ok((some,h))=>{if let Some(ee)=some{eps=ee;}hints=h;},Err(_)=>{eps.clear();if d.is_none(){tier="pending_review";reason="rule_extraction_incomplete";}}}
        }else{eps.clear();}
    }
    Candidate{path:o.path.clone(),kind,delivery_form:delivery,primary_purpose:purpose,tier,confidence:score,reason,
        evidence,entries:eps,extraction_resource_hints:hints,owner:None,identity:o.identity.clone(),protected:o.has("archive_partial")||o.has("user_trained"),override_retained:reason=="manual_exact_identity",requires_review:tier=="pending_review",invokes_local_runtime:o.has("invokes_local_runtime"),declared_evidence:Vec::new(),
        archive_state:if o.has("archive_partial"){Some("partial_missing")}else if o.has("archive_complete"){Some("complete")}else{None}}
}
/// External rules influence only independently observed classification proposals.
/// Builtin/native physical relations and protected items remain authoritative.
/// A rule package never establishes a new parent, deployment grouping, or execution.
pub fn apply_active(input:&Input,out:&mut Output,rules:&Rules)->Result<()>{
    if !rules.0.iter().any(|r|r.tier==2){return Ok(())}
    let start=Instant::now();
    let facts=collect_declarations(&tree(input)?);
    let mut augmented=input.clone();
    for o in &mut augmented.observations{if let Some(f)=facts.get(&o.path){
        for fact in f{if !o.has(fact.fact){o.signals.push(fact.fact.to_owned());}}
    }}
    let t=tree(&augmented)?;
    let mut positions:BTreeMap<String,usize>=out.candidates.iter().enumerate().map(|(i,c)|(c.path.clone(),i)).collect();
    let protected:BTreeSet<String>=out.relations.iter().filter(|r|matches!(r.kind.as_str(),"bundled_component"|"parent_child"|"course_chapter"|"workspace_member"|"deployment_of"|"distribution_member")).flat_map(|r|[r.from.clone(),r.to.clone()]).chain(out.resources.iter().map(|r|r.path.clone())).collect();
    for o in t.obs.values(){
        if start.elapsed()>Duration::from_secs(8){return Err("active rule evaluation total budget")}
        if o.kind!="directory"||t.blocker(&o.path).is_some()||o.identity.is_none()||protected.contains(&o.path){continue}
        let old=positions.get(&o.path).copied();
        if old.is_some_and(|i|out.candidates[i].protected||out.candidates[i].delivery_form=="installed"||out.candidates[i].owner.is_some()||out.candidates[i].override_retained){continue}
        let mut c=winner(o,&t,rules,None);
        if !c.evidence.iter().any(|e|e.source=="pack"){continue}
        if c.reason=="condition_budget_exceeded"||c.reason=="rule_extraction_incomplete"{return Err("active rule evaluation incomplete")}
        if c.reason=="rule_conflict"{
            c.kind="unknown".into();c.delivery_form="unknown".into();c.primary_purpose="unknown".into();c.entries.clear();
        }else{
            if c.evidence.first().is_none_or(|e|e.source!="pack")||c.confidence<0.45{continue}
            c.reason="imported_rule_proposal";
        }
        // An external declaration is never a verified product/relationship.
        // Keep it in explicit review and lock every entry.
        c.tier="pending_review";c.requires_review=true;c.owner=None;c.extraction_resource_hints.clear();
        c.entries.retain(|e|within(&e.path,&o.path)&&e.path!=o.path&&t.obs.get(e.path.as_str()).is_some_and(|f|f.kind=="file"&&f.identity.is_some()&&t.blocker(&e.path).is_none()));
        for e in &mut c.entries{e.requires_review=true;}
        if let Some(ds)=facts.get(&c.path){c.declared_evidence=ds.clone();}
        if let Some(i)=old{out.candidates[i]=c;}else{positions.insert(o.path.clone(),out.candidates.len());out.candidates.push(c);}
    }
    Ok(())
}
pub fn recognize(input:&Input,rules:&Rules)->Result<Output>{
    // Verify unlike provenance separately: extracted statements are a limited,
    // explicit claim in a local file; we do not authenticate its author.
    let facts=collect_declarations(&tree(input)?);
    let mut augmented=input.clone();
    for o in &mut augmented.observations {
        if let Some(f)=facts.get(&o.path){
            for fact in f {
                if !o.has(fact.fact){o.signals.push(fact.fact.to_owned());}
            }
        }
    }
    recognize_core(&augmented,rules,&facts)
}
/// Conservative local statement grammar, not publisher authentication.
/// Complete named daily launcher tokens only. Ambiguous/negative language
/// and unsupported multi-launch syntax are withheld.
pub fn distribution_launch_names(text:&str)->Option<BTreeSet<String>>{
 if text.len()>8192{return None}
 let lower=text.to_lowercase();
 if lower.contains(['?','？']){return None}
 if ["discussion","example only","not a ","not ","never ","do not ","don't ","must not","cannot ","no longer","仅讨论","示例","不是","并非","不要","不得","禁止","不运行","不再"].iter().any(|x|lower.contains(x)){return None}
 let mut declaration=false;let mut names=BTreeSet::new();
 // Periods inside filenames are retained; sentence punctuation followed
 // by whitespace, CJK punctuation or newline ends a clause.
 let normalized=lower.replace(". ","\n").replace(['。','！','？','!','?',';','；'],"\n");
 for clause in normalized.lines().map(|x|x.trim().trim_end_matches('.').trim()){
   if ["third-party repack","third-party ready-to-run repack","third-party preconfigured repack"].iter().any(|prefix|clause.strip_prefix(prefix).is_some_and(|s|s.is_empty()||s.starts_with(" by ")||s.starts_with(", repackaged by ")))||clause=="第三方整合包"||clause.starts_with("第三方整合作者："){declaration=true;continue}
   let Some(mut tail)=clause.strip_prefix("run ").or_else(||clause.strip_prefix("launch ")).or_else(||clause.strip_prefix("use ")).or_else(||clause.strip_prefix("运行 ")).or_else(||clause.strip_prefix("启动 "))else{continue};
   if let Some(rest)=tail.strip_prefix("either "){tail=rest}
   let values:Vec<_>=tail.split(" or ").collect();
   if values.is_empty()||values.len()>2{return None}
   for v in values{
      if v.is_empty()||v.len()>255||!v.chars().all(|c|c.is_alphanumeric()||matches!(c,'_'|'-'|'.'))||![".bat",".cmd"].iter().any(|x|v.ends_with(x)){return None}
      names.insert(v.to_owned());
   }
 }
 (declaration&&!names.is_empty()&&names.len()<=8).then_some(names)
}
fn collect_declarations(t:&Tree<'_>)->BTreeMap<String,Vec<DeclaredEvidence>> {
    let mut facts:BTreeMap<String,Vec<DeclaredEvidence>>=BTreeMap::new();
    for d in t.obs.values().filter(|o|o.kind=="directory"&&t.blocker(&o.path).is_none()){
        let mut local=t.children(&d.path).filter(|f|f.kind=="file");
        let claim_doc=|x:&Observation|{
            let n=name(&x.path).to_ascii_lowercase();
            n.starts_with("readme")||n.starts_with("使用说明")||n.starts_with("整合说明")||n.starts_with("课程说明")
        };
        let contains=|s:&str,list:&[&str]|list.iter().any(|n|s.contains(n));
        let mut found=Vec::new();
        let all_direct=local.clone().filter(|f|is_entry(f)&&!maintenance(f)).collect::<Vec<_>>();
        for doc in local.clone().filter(|f|claim_doc(f)){
            let Some(text)=doc.text.as_ref() else{continue};
            let text=text.to_lowercase();
            if contains(&text,&["discussion only","not a distribution","not a repack","不是整合包","并非整合包","示例文档"]){continue;}
            let mut record=|fact|found.push(DeclaredEvidence{fact,path:doc.path.clone()});
            if doc.details.content_truncated!=Some(true)&&distribution_launch_names(&text).is_some_and(|names|names.iter().all(|n|all_direct.iter().any(|f|name(&f.path).to_lowercase()==*n))){record("third_party_distribution");}
            if contains(&text,&["course syllabus","课程目录","课程大纲"])&&contains(&text,&["chapter","章节","练习"]) {
                record("course");
            }
        }
        // Resolve all local source documents as one bounded set. Exact
        // direct normal-entry identities and a manifest/source pair are
        // prerequisites, not authorization to run or a verified publisher.
        let docs=local.clone().filter(|f|source_declaration::doc_name(name(&f.path))).take(source_declaration::MAX_DOCUMENTS+1).collect::<Vec<_>>();
        let text=docs.iter().map(|f|if f.details.content_truncated==Some(false)&&f.identity.is_some(){f.text.as_deref()}else{None}).collect::<Vec<_>>();
        let direct_names=all_direct.iter().filter(|f|f.identity.is_some()).map(|f|name(&f.path)).collect::<Vec<_>>();
        let source_manifest=d.has("service_entry")&&local.clone().any(|f|f.identity.is_some()&&["pyproject.toml","requirements.txt","setup.py","package.json","Cargo.toml","go.mod","CMakeLists.txt"].contains(&name(&f.path)))&&all_direct.iter().any(|f|f.identity.is_some()&&f.has("service_entry"));
        use source_declaration::Resolution;
        match source_declaration::resolve(&text,&direct_names,source_manifest){
          Resolution::Positive{document,claim}=>{
            found.push(DeclaredEvidence{fact:claim.source.fact(),path:docs[document].path.clone()});
          }
          Resolution::Ambiguous if !all_direct.is_empty()||source_manifest=>{
            if let Some(doc)=docs.first(){found.push(DeclaredEvidence{fact:"source_declaration_ambiguous",path:doc.path.clone()});}
          }
          Resolution::None if (!all_direct.is_empty()||source_manifest)&&docs.iter().any(|f|f.text.as_deref().is_some_and(source_declaration::mentions_source))&&(docs.len()>source_declaration::MAX_DOCUMENTS||text.iter().any(Option::is_none))=>{
            if let Some(doc)=docs.first(){found.push(DeclaredEvidence{fact:"source_declaration_ambiguous",path:doc.path.clone()});}
          }
          _=>{},
        }
        // One complete affirmative declaration and precisely one observed direct
        // normal launcher. All relevant documents participate in ambiguity checks.
        if let [entry]=all_direct.as_slice(){
            let mut suite_doc=None;let mut ambiguous=false;let mut doc_count=0;
            for doc in local.clone().filter(|f|suite_declaration::doc_name(name(&f.path))){
                doc_count+=1;if doc_count>suite_declaration::MAX_DOCUMENTS{ambiguous=true;break}
                use suite_declaration::Claim;
                let claim=if doc.details.content_truncated==Some(false)&&doc.identity.is_some(){
                  doc.text.as_deref().map(suite_declaration::parse).unwrap_or(Claim::Ambiguous)
                }else{Claim::Ambiguous};
                match claim{
                  Claim::None=>{},
                  Claim::Affirmative(n) if n==name(&entry.path)&&entry.identity.is_some()&&suite_doc.is_none()=>suite_doc=Some(doc.path.clone()),
                  _=>ambiguous=true,
                }
            }
            if !ambiguous{if let Some(path)=suite_doc{
                found.push(DeclaredEvidence{fact:"suite_distribution",path:path.clone()});
                found.push(DeclaredEvidence{fact:"suite_launcher",path});
            }}
        }
        // Competing distribution families cannot each supply independently
        // usable evidence. Keep diagnostics at the uncertainty level, not a
        // positive receipt/collapse/entry from one arbitrarily matched rule.
        let file_source = text.iter().flatten().any(|v|matches!(source_declaration::parse(v),source_declaration::Claim::Positive(_)));
        if file_source && found.iter().any(|f|matches!(f.fact,"third_party_distribution"|"suite_distribution")) {
            found.retain(|f|!matches!(f.fact,"portable_official"|"independent_cli"|"self_deployed"|"third_party_distribution"|"suite_distribution"|"suite_launcher"));
            if !found.iter().any(|f|f.fact=="source_declaration_ambiguous") {
                if let Some(first)=docs.first(){found.push(DeclaredEvidence{fact:"source_declaration_ambiguous",path:first.path.clone()});}
            }
        }
        if found.iter().any(|f|f.fact=="course"){
            for child in t.children(&d.path).filter(|c|c.kind=="directory"&&!c.has("git_repo")){
                if let Some(marker)=t.children(&child.path).find(|p|p.text.as_ref().is_some_and(|text|
                    contains(&text.to_lowercase(),&["chapter exercise","章节练习","本章练习"]))){
                    facts.entry(child.path.clone()).or_default().push(DeclaredEvidence{fact:"chapter",path:marker.path.clone()});
                }
            }
        }
        if found.is_empty()&&local.clone().any(|f|is_entry(f)&&!maintenance(f)&&name(&f.path).to_ascii_lowercase().ends_with(".exe"))
            &&local.any(|f|is_entry(f)&&!maintenance(f)&&name(&f.path).rsplit_once('.').is_some_and(|(_,e)|
                ["bat","cmd","sh"].contains(&e.to_ascii_lowercase().as_str()))){
            found.push(DeclaredEvidence{fact:"plausible_launcher_without_source",path:d.path.clone()});
        }
        found.sort_by(|a,b|a.fact.cmp(b.fact).then(a.path.cmp(&b.path)));
        found.dedup_by(|a,b|a.fact==b.fact&&a.path==b.path);
        if !found.is_empty(){facts.entry(d.path.clone()).or_default().extend(found);}
    }
    facts
}
fn product_key(p:&Product,origin:&str)->Option<(String,String,String)>{
    fn text(s:&str)->Option<String>{
        let s=s.trim();
        (!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)).then(||s.to_lowercase())
    }
    (p.origin==origin).then_some(())?;
    Some((text(&p.name)?,text(&p.publisher)?,text(&p.version)?))
}
// V116: names of vendors or executable stems are not product identity. Only
// withhold the manifest-only recommendation when an observed host layout
// supplies contrary packing context; never assign ownership from the layout.
fn manifest_in_unpacked_app(o:&Observation,c:&Candidate,t:&Tree,host_volumes:&BTreeMap<&str,BTreeSet<&str>>)->bool{
 if o.kind!="directory"||o.identity.is_none()||c.reason!="rule_evidence"||c.kind!="project"||
    c.evidence.is_empty()||!c.evidence.iter().all(|e|e.source=="builtin"&&matches!(e.rule.as_str(),"project.manifest-and-entry"|"project.manifest-review"))
    ||o.product.is_some()||["git_repo","installed","self_deployed","user_registered","independent_cli","portable_official","third_party_distribution","source_declaration_ambiguous"].iter().any(|s|o.has(s))
    ||t.same(&o.path,".git","file")||t.children(&o.path).any(|e|name(&e.path)==".git"){return false}
 let volume=&o.identity.as_ref().unwrap().volume_id;
 let observed=|p:&str|t.obs.get(p).is_some_and(|d|d.kind=="directory"&&d.identity.as_ref().is_some_and(|i|&i.volume_id==volume));
 let mut p=o.path.as_str();let mut unpacked=false;
 while p!="."{
  if !observed(p){return false}
  let n=name(p);
  if n.len()>14&&n.to_ascii_lowercase().ends_with(".asar.unpacked"){unpacked=true}
  if unpacked&&n.eq_ignore_ascii_case("resources"){
   let host=parent(p);
   return observed(host)&&host_volumes.get(host).is_some_and(|v|v.contains(volume.as_str()));
  }
  p=parent(p);
 }
 false
}
fn recognize_core(input:&Input,rules:&Rules,facts:&BTreeMap<String,Vec<DeclaredEvidence>>)->Result<Output>{
    let mut t=tree(input)?;
    let mut decisions=BTreeMap::new();
    for d in &input.manual_decisions{
        if !valid_path(&d.path,false)||!has(KINDS,&d.kind)||!valid_identity(&d.identity)||decisions.insert(d.path.as_str(),d).is_some(){return Err("invalid or duplicate manual decision");}
    }
    let mut host_volumes:BTreeMap<&str,BTreeSet<&str>>=BTreeMap::new();
    for file in t.obs.values().filter(|o|o.kind=="file"&&name(&o.path).rsplit_once('.').is_some_and(|(_,e)|e.eq_ignore_ascii_case("exe"))&&!maintenance(o)){
        if let Some(i)=&file.identity{host_volumes.entry(parent(&file.path)).or_default().insert(&i.volume_id);}
    }
    let mut out=Output{schema_version:"1.0",candidates:Vec::new(),relations:BTreeSet::new(),exclusions:Vec::new(),resources:Vec::new(),deployments:Vec::new(),deployment_groups:Vec::new(),resource_identities:Vec::new()};
    for (p,r) in &t.blockers{if t.blocker(parent(p)).is_none(){out.exclusions.push(Exclusion{path:(*p).into(),reason:r,rule_id:format!("builtin.{r}")});}}
    let mut sorted:Vec<_>=t.obs.values().copied().collect();
    sorted.sort_by_key(|o|if o.path=="."{0}else{1+o.path.bytes().filter(|&b|b==b'/').count()});
    for o in sorted{
        let model_hint=o.kind=="file"&&o.details.resource_name_only.as_deref()==Some("model")&&t.blocker(&o.path).is_none();
        if o.has("environment")||o.has("model_resource")||o.has("user_trained")||model_hint{out.resources.push(Resource{
            path:o.path.clone(),kind:if o.has("user_trained"){"user_trained"}else if o.has("environment"){"environment"}else if o.has("model_resource"){"model"}else{"model_name_unverified"},protected:o.has("user_trained"),
        });}
        if t.blocker(&o.path).is_some()&&!decisions.contains_key(o.path.as_str()){continue;}
        if o.kind=="file"&&!["archive_partial","archive_complete","independent_cli","user_registered"].iter().any(|s|o.has(s))&&!decisions.contains_key(o.path.as_str()){
            continue;
        }
        let c=winner(o,&t,rules,decisions.get(o.path.as_str()).copied());
        if manifest_in_unpacked_app(o,&c,&t,&host_volumes){
            out.exclusions.push(Exclusion{path:o.path.clone(),reason:"embedded_layout_not_independent_evidence",rule_id:"builtin.unpacked_app_manifest_context".into()});
            continue;
        }
        if c.reason=="rule_evidence"&&c.tier=="auto_recommended"&&o.kind=="directory"{
            if let Some(first)=c.evidence.first(){t.parent_matches.insert(o.path.clone(),c.evidence.iter().filter(|e|e.source==first.source&&e.kind==first.kind&&e.delivery==first.delivery).map(|e|e.rule.clone()).collect());}
        }
        if c.tier!="excluded_log"{out.candidates.push(c);}
        else if !c.evidence.is_empty()||!o.signals.is_empty(){out.exclusions.push(Exclusion{path:o.path.clone(),reason:c.reason,rule_id:c.evidence.first().map(|e|e.rule.clone()).unwrap_or_else(||format!("builtin.{}",c.reason))});}
        else if o.kind=="directory"&&o.path!="."&&t.children(&o.path).any(|f|f.kind=="file"&&
            name(&f.path).rsplit_once('.').is_some_and(|(_,ext)|["json","toml","yaml","yml","ini"].iter().any(|e|ext.eq_ignore_ascii_case(e)))){
            out.exclusions.push(Exclusion{path:o.path.clone(),reason:"configuration_without_project_evidence",rule_id:"builtin.configuration_without_project_evidence".into()});
        }
    }
    let statuses:BTreeMap<String,&str>=out.candidates.iter().map(|c|(c.path.clone(),c.tier)).collect();
    let mut slots:BTreeMap<String,usize>=out.candidates.iter().enumerate().map(|(i,c)|(c.path.clone(),i)).collect();
    let kinds:BTreeMap<String,String>=out.candidates.iter().map(|c|(c.path.clone(),c.kind.clone())).collect();
    // Independently identified nested installations or user decisions are
    // negative constraints on suite ownership, not overlooked children.
    let independent_source=|o:&Observation|o.product.is_some()||["installed","portable_official","independent_cli","self_deployed","user_registered","third_party_distribution","source_declaration_ambiguous"].iter().any(|s|o.has(s));
    let mut independent_ancestors=BTreeSet::new();
    for o in t.obs.values().filter(|v|v.path!="."&&(independent_source(v)||decisions.contains_key(v.path.as_str()))){
      let mut p=parent(&o.path);loop{independent_ancestors.insert(p);if p=="."{break}p=parent(p);}
    }
    let mut boundaries=BTreeMap::new();
    for o in t.obs.values(){
        if o.kind!="directory"||t.blocker(&o.path).is_some(){continue;}
        let suite=facts.get(&o.path).is_some_and(|ds|ds.iter().any(|d|d.fact=="suite_distribution"&&ds.iter().any(|l|l.fact=="suite_launcher"&&l.path==d.path)))
            &&!independent_ancestors.contains(o.path.as_str())
            && !decisions.contains_key(o.path.as_str())
            && !o.has("installed")&&o.product.is_none();
        let course=o.has("course");
        let repack=statuses.get(&o.path)==Some(&"auto_recommended")&&o.has("third_party_distribution");
        let resolved_children:Vec<_>=t.children(&o.path).filter(|c|matches!(statuses.get(&c.path),Some(&"auto_recommended"))).collect();
        let is_suite=suite&&(2..=32).contains(&resolved_children.len())&&resolved_children.iter().all(|c|kinds.get(&c.path).is_some_and(|k|k=="project"));
        let is_course=course&&t.children(&o.path).filter(|v|v.has("chapter")&&!independent_source(v)&&!v.has("git_repo")&&!decisions.contains_key(v.path.as_str())).take(2).count()>=2;
        if is_suite||is_course||repack{
            if let Some(c)=slots.get(&o.path).and_then(|&i|out.candidates.get_mut(i)){
                if c.reason=="rule_evidence"&&(is_suite||is_course){
                    c.kind=if is_suite{"package"}else{"learning_collection"}.into();
                }
            }else if is_suite||is_course{
                let r=if is_suite{"verified_common_distribution_and_launcher"}else{"verified_course_and_repeated_chapters"};
                slots.insert(o.path.clone(),out.candidates.len());
                out.candidates.push(Candidate{path:o.path.clone(),kind:if is_suite{"package"}else{"learning_collection"}.into(),
                   delivery_form:"unknown".into(),primary_purpose:if is_course{"learning"}else{"unknown"}.into(),tier:"auto_recommended",
                   confidence:0.9,reason:r,evidence:Vec::new(),entries:entries(&t,o,0),extraction_resource_hints:Vec::new(),owner:None,identity:o.identity.clone(),protected:false,override_retained:false,requires_review:false,invokes_local_runtime:o.has("invokes_local_runtime"),declared_evidence:Vec::new(),archive_state:None});
            }
            boundaries.insert(o.path.clone(),(is_suite,is_course,repack));
        }
    }
    let mut suppressed=BTreeSet::new();
    for c in &mut out.candidates{
        let mut p=parent(&c.path);
        let o=t.obs[c.path.as_str()];
        if c.path=="."||c.reason.starts_with("manual_"){continue;}
        loop{
            if let Some(&(suite,course,repack))=boundaries.get(p){
                if suite&&p==parent(&c.path)&&c.tier=="auto_recommended"&&c.kind=="project"{
                    c.owner=Some(p.into());out.relations.insert(Relation{from:c.path.clone(),to:p.into(),kind:"parent_child".into()});
                }else if course&&o.has("chapter")&&!independent_source(o)&&!o.has("git_repo")||repack&&o.has("git_repo")&&p==parent(&c.path)&&!independent_source(o)
                    &&facts.get(p).is_some_and(|decls|decls.iter().filter(|d|d.fact=="third_party_distribution").any(|d|{
                       let Some(doc)=t.obs.get(d.path.as_str()).and_then(|x|x.text.as_ref())else{return false};
                       let Some(named)=distribution_launch_names(doc)else{return false};
                       named.iter().all(|n|t.children(p).filter(|f|f.kind=="file"&&is_entry(f)&&!maintenance(f)).any(|launcher|
                          name(&launcher.path).to_lowercase()==*n&&launcher.references.iter().any(|r|r.relation=="launches_source"&&r.target==c.path)))
                    })){
                    c.owner=Some(p.into());suppressed.insert(c.path.clone());
                    out.relations.insert(Relation{from:c.path.clone(),to:p.into(),kind:if course{"course_chapter"}else{"bundled_component"}.into()});
                }
                if c.owner.is_some(){break;}
            }
            if p=="."{break;}
            p=parent(p);
        }
    }
    // Explicitly observed relations never deduplicate by filename or content.
    for o in t.obs.values(){
        if t.blocker(&o.path).is_some(){continue;}
        for r in &o.references{
            let Some(target)=t.obs.get(r.target.as_str()) else{continue};
            if r.target==o.path || (t.blocker(&r.target).is_some() && !(r.relation=="uses_resource" && target.has("environment"))){continue;}
            let allowed=match r.relation.as_str(){
                "bundled_component"=>within(&o.path,&r.target)&&r.target!=o.path&&!independent_source(o)&&matches!(statuses.get(&r.target),Some(&"auto_recommended")),
                "uses_resource"=>target.has("model_resource")||target.has("environment")||target.has("user_trained"),
                "worktree_of"=>o.has("git_repo")&&target.has("git_repo"),
                "archive_of"=>o.has("archive_complete")&&!o.has("archive_partial")&&target.kind=="directory",
                "distribution_member"=>o.kind=="file"&&target.kind=="directory"&&target.has("python_distribution_record")&&o.identity.is_some()&&target.identity.is_some(),
                "workspace_member"=>within(&o.path,&r.target)
                    &&o.kind=="directory"&&(target.has("go_workspace")||target.has("csharp_solution"))
                    &&statuses.get(&r.target)==Some(&"auto_recommended"),
                _=>false,
            };
            if !allowed{continue;}
            out.relations.insert(Relation{from:o.path.clone(),to:r.target.clone(),kind:if r.relation=="uses_resource"&&target.has("environment"){"uses_environment".into()}else{r.relation.clone()}});
            if r.relation=="bundled_component"&&!decisions.contains_key(o.path.as_str()){
                suppressed.insert(o.path.clone());
            } else if r.relation=="workspace_member"&&!decisions.contains_key(o.path.as_str()){
                if let Some(c)=slots.get(&o.path).and_then(|&i|out.candidates.get_mut(i)).filter(|c|c.owner.is_none()&&c.reason=="rule_evidence"){
                    c.owner=Some(r.target.clone());
                }
            }
        }
    }
    // Do not collapse two installs merely because they share a display name.
    // Require concordant registry AND PE producer metadata for each specific
    // deployment. Multiple observations of the same version are ambiguous.
    let mut families:BTreeMap<(String,String),Vec<(String,usize)>>=BTreeMap::new();
    for (idx,c) in out.candidates.iter().enumerate() {
        if c.tier!="auto_recommended"||c.kind!="app"||c.delivery_form!="installed"||
            c.owner.is_some()||c.reason!="rule_evidence"||suppressed.contains(&c.path){continue;}
        let Some((name,publisher,version))=t.obs[c.path.as_str()].product.as_ref().and_then(|p|product_key(p,"registry"))else{continue;};
        let same=c.entries.iter().filter(|e|e.role=="primary"&&!e.requires_review).filter_map(|e|{
            let p=t.obs.get(e.path.as_str())?.product.as_ref()?;
            product_key(p,"pe")
        }).filter(|k|k.0==name&&k.1==publisher&&k.2==version).take(2).count();
        if same==1{families.entry((name,publisher)).or_default().push((version,idx));}
    }
    for (_,family) in families{
        let unique=family.iter().map(|(v,_)|v).collect::<HashSet<_>>().len()==family.len();
        let idx:Vec<usize>=family.into_iter().map(|(_,i)|i).collect();
        let index_groups=if unique{vec![idx]}else{idx.into_iter().map(|i|vec![i]).collect()};
        for members in index_groups{
            let Some(&first)=members.first()else{continue;};
            let representative=out.candidates[first].path.clone();
            let paths=members.iter().map(|&i|out.candidates[i].path.clone()).collect();
            for &i in members.iter().skip(1){
                let c=&mut out.candidates[i];
                c.owner=Some(representative.clone());
                out.relations.insert(Relation{from:c.path.clone(),to:representative.clone(),kind:"deployment_of".into()});
            }
            out.deployment_groups.push(DeploymentGroup{paths,representative,basis:"registry_and_pe_exact_distinct_versions"});
        }
    }
    out.deployment_groups.sort_by(|a,b|a.representative.cmp(&b.representative));
    let mut resource_ids:BTreeMap<(&str,&str),Vec<(&str,u64)>>=BTreeMap::new();
    for res in &out.resources{
        let o=t.obs[res.path.as_str()];
        if o.kind!="file"||t.blocker(&o.path).is_some(){continue;}
        if let (Some(id),Some(bytes))=(&o.identity,o.details.bytes){
            resource_ids.entry((&id.volume_id,&id.file_id)).or_default().push((&o.path,bytes));
        }
    }
    for (_,physical) in resource_ids{
        if physical.len()<2{continue;}
        let bytes=physical[0].1;
        if !physical.iter().all(|p|p.1==bytes){continue;}
        out.resource_identities.push(ResourceIdentity{aliases:physical.into_iter().map(|(p,_)|p.to_owned()).collect(),
            count_once:true,physical_bytes:bytes});
    }
    out.resource_identities.sort_by(|a,b|a.aliases.cmp(&b.aliases));
    out.candidates.retain(|c|!suppressed.contains(&c.path));
    let linked:BTreeSet<&str>=out.relations.iter().filter(|r|r.kind=="worktree_of").map(|r|r.from.as_str()).collect();
    for o in t.obs.values(){
        if !o.has("git_repo")||t.blocker(&o.path).is_some(){continue;}
        let Some(g)=&o.details.git else{continue;};
        if !has("local_repository_metadata in_root_worktree_metadata",&g.kind){continue;}
        if (g.kind=="in_root_worktree_metadata")!=linked.contains(o.path.as_str()){continue;}
        let branch=g.branch.clone().filter(|s|!s.is_empty()&&s.len()<=255&&!s.chars().any(char::is_control));
        // Never infer a clean tree or synchronized origin from HEAD alone.
        let (dirty,status_basis)=g.proven_status();
        out.deployments.push(Deployment{path:o.path.clone(),branch,dirty,status_basis,upstream:"unknown",
            independent:!linked.contains(o.path.as_str()),git_source:g.kind.clone()});
    }
    for c in &mut out.candidates {
        if let Some(d)=facts.get(&c.path){c.declared_evidence=d.clone();}
    }
    out.candidates.sort_by(|a,b|a.path.cmp(&b.path));
    out.exclusions.sort_by(|a,b|a.path.cmp(&b.path).then(a.reason.cmp(b.reason)).then(a.rule_id.cmp(&b.rule_id)));
    Ok(out)
}

#[cfg(test)]
mod exclusion_provenance_tests{
 use super::*;
 use serde_json::json;
 #[test]
 fn scoped_npm_cache_has_real_builtin_rule_id_same_name_project_survives(){
    for (carrier,name) in [("npm","Canvas"),("NPM-cache","课程工具 同名")]{
       let cache=format!("{carrier}/_npx");
       let cached=format!("{cache}/{name}");
       let real=format!("{carrier}/{name}");
       let mut observations=vec![json!({"path":".","kind":"directory"}),json!({"path":carrier,"kind":"directory"}),
          json!({"path":cache,"kind":"directory"})];
       for p in [&cached,&real]{
           observations.push(json!({"path":p,"kind":"directory","signals":["node_service","service_entry"]}));
           observations.push(json!({"path":format!("{p}/package.json"),"kind":"file","text":"{\"name\":\"canvas\",\"scripts\":{\"start\":\"node server.js\"}}"}));
           observations.push(json!({"path":format!("{p}/server.js"),"kind":"file","signals":["service_entry"]}));
       }
       let i:Input=serde_json::from_value(json!({"schema_version":"1.0","observations":observations})).unwrap();
       let r=recognize(&i,&Rules::compile(None).unwrap()).unwrap();
       let blocked=r.exclusions.iter().find(|e|e.path==cache).expect("cache boundary");
       assert_eq!(blocked.reason,"npm_temporary_execution_directory");assert_eq!(blocked.rule_id,"builtin.npm_temporary_execution_directory");
       assert!(r.candidates.iter().any(|c|c.path==real&&c.kind=="project"),"{real}");
       assert!(!r.candidates.iter().any(|c|c.path==cached));
    }
 }
}

#[cfg(test)]
mod indexed_file_patterns_v54 {
    use super::*;
    use serde_json::json;
    #[test]
    fn direct_index_agrees_with_slow_regex_on_scopes_unicode_and_blockers() {
        let ds=[".","A","A/deep","A/node_modules","A_lookalike"];
        let fs=["x.SLN","A/a.ſln","A/no.txt","A/deep/z.exe","A/node_modules/a.abc","A_lookalike/b.exe"];
        let rows=ds.into_iter().map(|p|json!({"path":p,"kind":"directory"}))
            .chain(fs.into_iter().map(|p|json!({"path":p,"kind":"file","text":"sample"}))).collect::<Vec<_>>();
        let inp:Input=serde_json::from_value(json!({"schema_version":"1.0","observations":rows})).unwrap();
        let t=tree(&inp).unwrap();
        for base in ds {
            for pattern in ["*.sln","*.EXE","?.txt","**/*.exe","*.abc","*.nonsense","no*","*/z.exe","*sln*"] {
                let f=FilePatterns::compile(json!([pattern])).unwrap();
                let pre=if base=="."{String::new()}else{format!("{base}/")};
                let slow=t.obs.iter().any(|(p,o)|o.kind=="file"&&p.starts_with(&pre)&&t.blocker(p).is_none()&&f.compiled.iter().any(|r|r.is_match(&p[pre.len()..])));
                assert_eq!(slow,t.files_matching(base,&f,|_|true,Instant::now()+Duration::from_secs(1)).unwrap(),"{base} {pattern}");
            }
        }
        let suffix=FilePatterns::compile(json!(["*.sln"])).unwrap();
        assert_eq!(t.files_matching("A",&suffix,|v|v.path=="A/a.ſln",Instant::now()+Duration::from_secs(1)),Ok(true));
        let mixed=FilePatterns::compile(json!(["*.txt","deep/*.exe"])).unwrap();
        assert!(t.files_matching("A",&mixed,|o|o.path=="A/deep/z.exe",Instant::now()+Duration::from_secs(1)).unwrap());
        assert!(!t.files_matching("A",&mixed,|_|false,Instant::now()+Duration::from_secs(1)).unwrap());
    }
}

pub mod cargo_manifest;
pub mod pyproject;

pub mod node_manifest;

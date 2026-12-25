//! Static rule extraction, scoped to observed descendants only. Never opens files.
use super::*;
#[derive(Deserialize,Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Wire {
 #[serde(default)] entrypoints:Vec<RawEntry>,#[serde(default)] shared_resources:Vec<RawResource>,
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct RawEntry{glob:Vec<String>,#[serde(default)]exclude_names:Vec<String>,#[serde(default)]role_rules:Vec<RoleRule>,default_role:Option<String>}
#[derive(Deserialize)] #[serde(untagged)]
enum RoleRule{Match(RoleMatch),Default(RoleDefault)}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct RoleMatch{if_name_matches:Vec<String>,role:String}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct RoleDefault{default_role:String}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct RawResource{glob:Vec<String>,resource_type:String}
struct EP{glob:Vec<Regex>,ex:Vec<Regex>,rules:Vec<(Vec<Regex>,&'static str)>,default:&'static str}
pub(super) struct Compiled{entries:Vec<EP>,resources:Vec<(Vec<Regex>,&'static str)>}
#[derive(Serialize,Debug)]
pub struct Hint{pub path:String,pub resource_type:&'static str,pub basis:&'static str}
fn patterns(x:Vec<String>,names:bool)->Result<Vec<Regex>>{
 if x.is_empty()||x.len()>24{return Err("extraction pattern count")}
 x.iter().map(|s|if s.len()>256||s=="."||!strict_rule_path(s,true)||(names&&s.contains('/')){Err("invalid extraction pattern")}else{glob_compile(s)}).collect()
}
fn role(s:&str)->Result<&'static str>{["primary","maintenance","uninstall","secondary","service","cli"].into_iter().find(|r|r==&s).ok_or("unknown extraction role")}
impl Wire{pub(super) fn compile(self)->Result<Compiled>{
 if self.entrypoints.len()+self.shared_resources.len()>24{return Err("extraction limit")}
 let mut entries=vec![];
 for e in self.entrypoints{if e.role_rules.len()>16{return Err("role rules limit")}
  let mut def=e.default_role.as_deref().map(role).transpose()?;let mut rules=vec![];
  for r in e.role_rules{match r{RoleRule::Match(x)=>rules.push((patterns(x.if_name_matches,true)?,role(&x.role)?)),RoleRule::Default(x)=>{if def.replace(role(&x.default_role)?).is_some(){return Err("duplicate default role")}}}}
  entries.push(EP{glob:patterns(e.glob,false)?,ex:if e.exclude_names.is_empty(){vec![]}else{patterns(e.exclude_names,true)?},rules,default:def.unwrap_or("primary")});
 }
 let mut resources=vec![];for r in self.shared_resources{
  let typ=["model","dataset","media","asset"].into_iter().find(|t|t==&r.resource_type).ok_or("unknown resource type")?;
  resources.push((patterns(r.glob,false)?,typ));
 }Ok(Compiled{entries,resources})
}}
fn mat(rr:&[Regex],s:&str)->bool{rr.iter().any(|r|r.is_match(s))}
impl Compiled{pub(super) fn has_resource_patterns(&self)->bool{!self.resources.is_empty()}
 pub(super) fn run(&self,o:&Observation,t:&Tree)->Result<(Option<Vec<Entry>>,Vec<Hint>)>{
 let mut ep=BTreeMap::new();let mut resources=BTreeMap::new();
 let pre=if o.path=="."{String::new()}else{format!("{}/",o.path)};
 let until=Instant::now()+Duration::from_millis(50);
 for (path,f) in t.obs.range(pre.as_str()..){if !path.starts_with(&pre){break}if Instant::now()>until{return Err("extraction time budget")}
  if f.kind!="file"||t.blocker(path).is_some(){continue}
  let mut anc=parent(path);let mut nested=false;
  while anc!="."&&anc!=o.path{
    if let Some(dir)=t.obs.get(anc){if dir.has("git_repo")||dir.has("installed")||dir.has("service_entry")||dir.has("independent_cli")
     || ["package.json","pyproject.toml","go.mod","Cargo.toml"].iter().any(|x|t.same(anc,x,"file")){nested=true;break}}
    anc=parent(anc)
  }
  if nested{continue}
  let rel=&path[pre.len()..];let n=name(path);
  for e in &self.entries{
   if !mat(&e.glob,rel)||mat(&e.ex,n)||!is_entry(f){continue}
   let mut role=e.rules.iter().find(|(rr,_)|mat(rr,n)).map_or(e.default,|(_,r)|*r);
   if maintenance(f){role=if f.has("uninstall_entry"){"uninstall"}else{"maintenance"}}
   if let Some(old)=ep.insert(f.path.clone(),role){if old!=role{return Err("conflicting extracted roles")}}
  }
  for (p,typ) in &self.resources{if mat(p,rel){resources.insert((f.path.clone(),*typ),());}}
  if ep.len()+resources.len()>2048{return Err("extraction output budget")}
 }
 let ep=(!self.entries.is_empty()).then(||ep.into_iter().map(|(path,role)|Entry{path,role,requires_review:true}).collect());
 Ok((ep,resources.into_keys().map(|(path,resource_type)|Hint{path,resource_type,basis:"rule_pattern_on_observed_file_not_proof_of_consumer"}).collect()))
}}

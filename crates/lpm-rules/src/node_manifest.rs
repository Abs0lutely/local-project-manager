//! Strict, bounded npm manifest source-target planning. No execution, no
//! package-manager lookup, no source contents or external path resolution.
use serde::de::{self,Deserialize,Deserializer,MapAccess,SeqAccess,Visitor};
use serde_json::{Map,Value};
use std::fmt;
pub const MAX_MANIFEST_BYTES:usize=64*1024;
pub const MAX_TARGETS:usize=16;
struct Strict(Value);
impl<'de> Deserialize<'de> for Strict{
    fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{
        struct V;
        impl<'de> Visitor<'de> for V{
            type Value=Strict;
            fn expecting(&self,f:&mut fmt::Formatter)->fmt::Result{f.write_str("JSON with unique object keys")}
            fn visit_bool<E:de::Error>(self,v:bool)->Result<Strict,E>{Ok(Strict(Value::Bool(v)))}
            fn visit_i64<E:de::Error>(self,v:i64)->Result<Strict,E>{Ok(Strict(Value::from(v)))}
            fn visit_u64<E:de::Error>(self,v:u64)->Result<Strict,E>{Ok(Strict(Value::from(v)))}
            fn visit_f64<E:de::Error>(self,v:f64)->Result<Strict,E>{serde_json::Number::from_f64(v).map(|n|Strict(Value::Number(n))).ok_or_else(||E::custom("nonfinite number"))}
            fn visit_str<E:de::Error>(self,v:&str)->Result<Strict,E>{Ok(Strict(Value::String(v.to_owned())))}
            fn visit_string<E:de::Error>(self,v:String)->Result<Strict,E>{Ok(Strict(Value::String(v)))}
            fn visit_unit<E:de::Error>(self)->Result<Strict,E>{Ok(Strict(Value::Null))}
            fn visit_none<E:de::Error>(self)->Result<Strict,E>{Ok(Strict(Value::Null))}
            fn visit_seq<A:SeqAccess<'de>>(self,mut a:A)->Result<Strict,A::Error>{
                let mut values=Vec::new();while let Some(v)=a.next_element::<Strict>()?{values.push(v.0)}
                Ok(Strict(Value::Array(values)))
            }
            fn visit_map<A:MapAccess<'de>>(self,mut a:A)->Result<Strict,A::Error>{
                let mut values=Map::new();while let Some((key,value))=a.next_entry::<String,Strict>()?{
                    if values.insert(key,value.0).is_some(){return Err(de::Error::custom("duplicate key"))}
                }
                Ok(Strict(Value::Object(values)))
            }
        }
        d.deserialize_any(V)
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Target{pub path:String,pub basis:&'static str}
#[derive(Debug,Clone)]
pub struct Plan{pub package:String,pub private:Option<bool>,pub metadata_basis:&'static str,pub targets:Vec<Target>}
pub fn package_name(s:&str)->bool{
    fn component(s:&str)->bool{
        !s.is_empty()&&!s.starts_with(['.','_'])&&s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||matches!(b,b'.'|b'_'|b'-'))
    }
    if s.len()>214{return false}
    if let Some(scoped)=s.strip_prefix('@'){scoped.split_once('/').is_some_and(|(a,b)|component(a)&&component(b))}
    else{component(s)}
}
fn local_path(s:&str)->Option<&str>{
    let s=s.strip_prefix("./").unwrap_or(s);
    if s.is_empty()||s.len()>512||s.contains(['\\',':','\0','%','*','?','<','>','"','|','!','&','$',';'])||
        s.split('/').count()>4||s.split('/').any(|p|p.is_empty()||p=="."||p==".."||p.ends_with(['.',' '])||p.chars().any(char::is_control)){None}else{Some(s)}
}
pub fn source_path(s:&str)->bool{
    local_path(s)==Some(s)&&s.split('/').all(|part|!matches!(part.to_ascii_lowercase().as_str(),"node_modules"|"bower_components"|"jspm_packages"|".pnpm"|".pnpm-store"|"pnpm-store"|"dist"|"build"|"out"|"target"|"vendor"|"cache"|".cache"|"coverage"|".next"|".nuxt"|".output"|".git"|".obsidian"|"resources"|"plugins"|"generated"|"app.asar"|"app.asar.unpacked"))&&
      [".js",".mjs",".cjs",".jsx",".ts",".tsx",".mts",".cts"].iter().any(|x|s.ends_with(x))&&
      !s.ends_with(".d.ts")&&!s.ends_with(".d.mts")&&!s.ends_with(".d.cts")&&!s.ends_with(".min.js")&&!s.ends_with(".bundle.js")&&!s.ends_with(".chunk.js")
}
fn simple_script(s:&str)->Option<(&str,&str)>{
    let s=s.trim();
    let (cmd,arg)=s.split_once(char::is_whitespace)?;
    if !matches!(cmd,"node"|"tsx"|"ts-node"){return None}
    let arg=arg.trim();
    let path=if arg.starts_with('"')&&arg.ends_with('"')&&arg.len()>2{&arg[1..arg.len()-1]}
      else if arg.starts_with('\'')&&arg.ends_with('\'')&&arg.len()>2{&arg[1..arg.len()-1]}
      else if arg.chars().any(char::is_whitespace){return None}else{arg};
    if path.contains('\'')||path.contains('"'){return None}
    Some((cmd,path))
}
fn object_strings<'a>(v:Option<&'a Value>)->Result<Option<&'a Map<String,Value>>,&'static str>{
    match v{None=>Ok(None),Some(v)=>v.as_object().filter(|m|m.values().all(Value::is_string)).map(Some).ok_or("node_manifest_invalid")}
}
pub fn parse(bytes:&[u8])->Result<Plan,&'static str>{
    if bytes.is_empty()||bytes.len()>MAX_MANIFEST_BYTES{return Err("node_manifest_budget")}
    let v=serde_json::from_slice::<Strict>(bytes).map_err(|_|"node_manifest_invalid")?.0;
    let obj=v.as_object().ok_or("node_manifest_invalid")?;
    let name=obj.get("name").and_then(Value::as_str).filter(|s|package_name(s)).ok_or("node_manifest_invalid")?.to_owned();
    if obj.contains_key("workspaces"){return Err("node_workspace_unconfirmed")}
    let private=match obj.get("private"){None=>None,Some(v)=>Some(v.as_bool().ok_or("node_manifest_invalid")?)};
    let scripts=object_strings(obj.get("scripts"))?;let deps=object_strings(obj.get("dependencies"))?;let dev=object_strings(obj.get("devDependencies"))?;
    let version=match obj.get("version"){None=>false,Some(v)=>{v.as_str().filter(|s|!s.trim().is_empty()&&s.len()<=64&&!s.chars().any(char::is_control)).ok_or("node_manifest_invalid")?;true}};
    let ty=match obj.get("type"){None=>false,Some(v) if matches!(v.as_str(),Some("module"|"commonjs"))=>true,_=>return Err("node_manifest_invalid")};
    let meta=if private==Some(true){"private"}else if version{"version"}else if scripts.is_some_and(|s|!s.is_empty()){"scripts"}
        else if deps.is_some_and(|s|!s.is_empty())||dev.is_some_and(|s|!s.is_empty()){"dependencies"}else if ty{"type"}else{return Err("node_metadata_unconfirmed")};
    let mut targets=Vec::<Target>::new();
    let mut add=|path:&str,basis|->Result<(),&'static str>{
        let path=local_path(path).ok_or("node_target_unconfirmed")?;
        if !source_path(path){return Ok(())} // named generated/unsupported targets are not source evidence
        if targets.iter().any(|t|t.path==path){return Ok(())}
        if targets.len()>=MAX_TARGETS{return Err("node_target_unconfirmed")}
        targets.push(Target{path:path.to_owned(),basis});Ok(())
    };
    let mut explicit=false;
    if let Some(exports)=obj.get("exports"){
        // Deliberately do not guess conditional/multi-entry exports.
        let path=exports.as_str().or_else(||exports.as_object().filter(|m|m.len()==1).and_then(|m|m.get(".")).and_then(Value::as_str)).ok_or("node_exports_unconfirmed")?;
        add(path,"exports")?;explicit=true;
    }
    for field in ["main","module"]{
        if let Some(v)=obj.get(field){add(v.as_str().ok_or("node_target_unconfirmed")?,field)?;explicit=true;}
    }
    if let Some(bin)=obj.get("bin"){
        explicit=true;
        if let Some(path)=bin.as_str(){add(path,"bin")?;}
        else if let Some(map)=bin.as_object().filter(|m|!m.is_empty()&&m.len()<=8){
            for v in map.values(){add(v.as_str().ok_or("node_target_unconfirmed")?,"bin")?;}
        }else{return Err("node_target_unconfirmed")}
    }
    let mut vite=false;let mut unsupported_script=false;
    if let Some(scripts)=scripts{
        for key in ["start","dev"]{
            let Some(cmd)=scripts.get(key).and_then(Value::as_str)else{continue};
            if cmd.trim()=="vite"||cmd.trim()=="vite dev"{
                if deps.into_iter().chain(dev).any(|m|m.get("vite").and_then(Value::as_str).is_some_and(|x|!x.trim().is_empty())){vite=true}else{unsupported_script=true}
            }else if let Some((_,path))=simple_script(cmd){add(path,if key=="start"{"script_start"}else{"script_dev"})?;explicit=true;}
            else{unsupported_script=true;}
        }
    }
    if vite{
        for p in ["src/main.tsx","src/main.ts","src/main.jsx","src/main.js","src/index.tsx","src/index.ts","src/index.jsx","src/index.js"]{add(p,"vite_layout")?;}
    }
    // A dynamic or explicit unresolved command cannot fall back to an unrelated
    // file. With no declared entry, limited source defaults require real
    // project metadata (private, scripts/deps or version/type).
    if !explicit&&!vite&&!unsupported_script{
        for p in ["src/index.ts","src/index.tsx","src/index.js","src/index.jsx","src/index.mjs","src/index.cjs"]{add(p,"default_src")?}
    }
    if targets.is_empty(){return Err("node_target_unconfirmed")}
    Ok(Plan{package:name,private,metadata_basis:meta,targets})
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn s6b_node_json_strict_targets_and_context(){
    let p=parse(br#"{"name":"@scope/real-app","private":true,"scripts":{"start":"node ./src/index.js"}}"#).unwrap();
    assert_eq!(p.targets,vec![Target{path:"src/index.js".into(),basis:"script_start"}]);
    let p=parse(br#"{"name":"vite-app","private":true,"scripts":{"dev":"vite"},"devDependencies":{"vite":"^6"}}"#).unwrap();
    assert!(p.targets.iter().any(|t|t.path=="src/main.tsx"&&t.basis=="vite_layout"));
    assert_eq!(parse(br#"{"name":"library","version":"0.0.1","exports":{".":"./src/index.mjs"}}"#).unwrap().targets[0].basis,"exports");
    for generated in [".next/server/index.js",".nuxt/index.js","out/main.js",".pnpm-store/pkg/index.js","generated/index.js","src/a.chunk.js"]{assert!(!source_path(generated),"{generated}");}
    for (raw,reason) in [
      (r#"{"name":"x","name":"y","private":true}"#,"node_manifest_invalid"),
      (r#"{"name":"x","scripts":{"start":"node a.js","start":"node b.js"}}"#,"node_manifest_invalid"),
      (r#"{"name":"x","private":true,"workspaces":["packages/*"]}"#,"node_workspace_unconfirmed"),
      (r#"{"name":"bad name","private":true}"#,"node_manifest_invalid"),
      (r#"{"name":"x","main":"src/a.js"}"#,"node_metadata_unconfirmed"),
      (r#"{"name":"x","private":true,"main":"../a.js"}"#,"node_target_unconfirmed"),
      (r#"{"name":"x","private":true,"main":"dist/a.js"}"#,"node_target_unconfirmed"),
      (r#"{"name":"x","private":true,"exports":{"import":"./a.js"}}"#,"node_exports_unconfirmed"),
      (r#"{"name":"x","private":true,"scripts":{"start":"node $ROOT/a.js"}}"#,"node_target_unconfirmed"),
      (r#"{"name":"x","private":true,"scripts":{"start":"node src/a.js && other"}}"#,"node_target_unconfirmed"),
    ]{assert_eq!(parse(raw.as_bytes()).unwrap_err(),reason,"{raw}")}
 }
}

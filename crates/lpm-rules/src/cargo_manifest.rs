//! Pure, narrow Cargo manifest planning. No filesystem, Cargo invocation,
//! workspace expansion, environment interpolation, or source text access.
pub const MAX_MANIFEST_BYTES:usize=64*1024;
pub const MAX_TARGETS:usize=16;
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Target{pub path:String,pub kind:&'static str,pub basis:&'static str}
#[derive(Debug,Clone)]
pub struct Plan{pub package:String,pub workspace_declared:bool,pub targets:Vec<Target>}
pub fn package_name(x:&str)->bool{
    !x.is_empty()&&x.len()<=64&&x.as_bytes()[0].is_ascii_alphabetic()&&x.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'))
}
pub fn target_path(x:&str)->bool{
    !x.is_empty()&&x.len()<=512&&x.ends_with(".rs")&&!x.contains(['\\',':','\0','%','*','?','<','>','"','|'])&&
        x.split('/').count()<=4&&x.split('/').all(|part|{
            !part.is_empty()&&part!="."&&part!=".."&&!part.ends_with(['.',' '])&&!part.chars().any(char::is_control)&&
            !matches!(part.to_ascii_lowercase().as_str(),"target"|"vendor"|"node_modules"|"site-packages"|"build"|"dist"|"cache"|".cache"|".git"|"generated"|".obsidian")
        })
}
fn flag(package:&toml::Table,name:&str,default:bool)->Result<bool,&'static str>{
    match package.get(name){None=>Ok(default),Some(v)=>v.as_bool().ok_or("cargo_manifest_invalid")}
}
pub fn parse(bytes:&[u8])->Result<Plan,&'static str>{
    if bytes.is_empty()||bytes.len()>MAX_MANIFEST_BYTES{return Err("cargo_manifest_budget")}
    let text=std::str::from_utf8(bytes).map_err(|_|"cargo_manifest_invalid")?;
    let table=text.parse::<toml::Table>().map_err(|_|"cargo_manifest_invalid")?;
    let workspace=match table.get("workspace"){None=>false,Some(v) if v.is_table()=>true,_=>return Err("cargo_manifest_invalid")};
    let Some(package)=table.get("package").and_then(toml::Value::as_table)else{
        return Err(if workspace&&table.get("package").is_none(){"cargo_virtual_workspace"}else{"cargo_manifest_invalid"});
    };
    let name=package.get("name").and_then(toml::Value::as_str).filter(|n|package_name(n)).ok_or("cargo_manifest_invalid")?.to_owned();
    // Membership in another workspace is not a standalone root proof here.
    if package.contains_key("workspace"){return Err("cargo_external_workspace_unconfirmed")}
    // Cargo 2015 (default when edition is absent) historically disables
    // automatic discovery if any target is declared. For inherited edition
    // also avoid assuming the newer defaults when targets are declared.
    let modern=match package.get("edition"){
        None=>false,
        Some(v) if matches!(v.as_str(),Some("2018"|"2021"|"2024"))=>true,
        Some(v) if v.as_str()==Some("2015")=>false,
        Some(v) if v.as_table().is_some_and(|t|t.get("workspace").and_then(toml::Value::as_bool)==Some(true))=>false,
        _=>return Err("cargo_manifest_invalid"),
    };
    let explicit_any=["lib","bin","example","test","bench"].iter().any(|k|table.contains_key(*k));
    let auto_default=modern||!explicit_any;
    let autobins=flag(package,"autobins",auto_default)?;let autolib=flag(package,"autolib",auto_default)?;
    let mut targets=Vec::new();
    let mut add=|path:&str,kind,basis|->Result<(),&'static str>{
        if !target_path(path)||targets.len()>=MAX_TARGETS{return Err("cargo_target_unconfirmed")}
        if !targets.iter().any(|t:&Target|t.path==path&&t.kind==kind){
            targets.push(Target{path:path.to_owned(),kind,basis});
        }
        Ok(())
    };
    // A declared target replaces the corresponding automatic inference for
    // this deliberately conservative first slice. No guessed name-to-bin path.
    if let Some(v)=table.get("lib"){
        let lib=v.as_table().ok_or("cargo_manifest_invalid")?;
        let path=match lib.get("path"){None=>"src/lib.rs",Some(v)=>v.as_str().ok_or("cargo_target_unconfirmed")?};
        add(path,"lib","explicit")?;
    }else if autolib{add("src/lib.rs","lib","default")?;}
    if let Some(v)=table.get("bin"){
        let bins=v.as_array().ok_or("cargo_manifest_invalid")?;
        if bins.is_empty()||bins.len()>MAX_TARGETS{return Err("cargo_target_unconfirmed")}
        for b in bins{
            let bin=b.as_table().ok_or("cargo_manifest_invalid")?;
            let path=bin.get("path").and_then(toml::Value::as_str).ok_or("cargo_target_unconfirmed")?;
            add(path,"bin","explicit")?;
        }
    }else if autobins{add("src/main.rs","bin","default")?;}
    if targets.is_empty(){return Err("cargo_target_unconfirmed")}
    Ok(Plan{package:name,workspace_declared:workspace,targets})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn s6a_cargo_real_toml_default_explicit_and_exclusions(){
        let p=parse(b"[package]\nname='demo'\nversion='0.1.0'").unwrap();
        assert_eq!(p.targets.iter().map(|t|t.path.as_str()).collect::<Vec<_>>(),["src/lib.rs","src/main.rs"]);
        let p=parse(b"[package]\nname='demo'\nautobins=false\nautolib=false\n[[bin]]\nname='custom'\npath='app/entry.rs'").unwrap();
        assert_eq!(p.targets,vec![Target{path:"app/entry.rs".into(),kind:"bin",basis:"explicit"}]);
        let p=parse(b"[package]\nname='legacy'\n[lib]\npath='custom/lib.rs'").unwrap();
        assert_eq!(p.targets,vec![Target{path:"custom/lib.rs".into(),kind:"lib",basis:"explicit"}]);
        let p=parse(b"[package]\nname='modern'\nedition='2024'\n[lib]\npath='custom/lib.rs'").unwrap();
        assert!(p.targets.iter().any(|t|t.path=="src/main.rs"&&t.basis=="default"));
        for (txt,reason) in [
            ("[workspace]\nmembers=['a']","cargo_virtual_workspace"),
            ("[package]\nname='demo'\nworkspace='..'","cargo_external_workspace_unconfirmed"),
            ("[package]\nname='bad name'","cargo_manifest_invalid"),
            ("[package]\nname='demo'\nname='dup'","cargo_manifest_invalid"),
            ("[package]\nname='demo'\nautobins=false\nautolib=false","cargo_target_unconfirmed"),
            ("[package]\nname='demo'\n[lib]\npath='../lib.rs'","cargo_target_unconfirmed"),
            ("[package]\nname='demo'\n[[bin]]\npath='target/main.rs'","cargo_target_unconfirmed"),
            ("[package]\nname='demo'\n[[bin]]\nname='implicit'","cargo_target_unconfirmed"),
        ]{assert_eq!(parse(txt.as_bytes()).unwrap_err(),reason,"{txt}");}
        assert_eq!(parse(&vec![0;MAX_MANIFEST_BYTES+1]).unwrap_err(),"cargo_manifest_budget");
    }
}

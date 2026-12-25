use pandian_scanner::{scan,Config};
use std::{collections::BTreeSet,path::PathBuf};
fn parse()->Result<Config,&'static str>{
    let mut args=std::env::args_os().skip(1);
    let (mut root,mut stage,mut cancel_file,mut depth)=(None,None,None,None);
    let mut exclude=BTreeSet::new();
    while let Some(arg)=args.next(){
        let value=args.next().ok_or("missing argument value")?;
        match arg.to_str(){
            Some("--root") if root.is_none()=>root=Some(PathBuf::from(value)),
            Some("--stage") if stage.is_none()=>stage=Some(PathBuf::from(value)),
            Some("--cancel-file") if cancel_file.is_none()=>cancel_file=Some(PathBuf::from(value)),
            Some("--depth") if depth.is_none()=>depth=Some(value.to_str().and_then(|x|x.parse().ok()).filter(|n|*n<=32).ok_or("bad depth")?),
            Some("--exclude")=>{exclude.insert(value.into_string().map_err(|_|"invalid exclusion")?);},
            _=>return Err("unknown or repeated argument"),
        }
    }
    Ok(Config{root:root.ok_or("--root required")?,stage:stage.ok_or("--stage required")?,depth:depth.unwrap_or(6),exclude,cancel_file})
}
fn main(){
    match parse().map_err(std::io::Error::other).and_then(|c|scan(&c,|_|false)){
        Ok(x)=>{
            if serde_json::to_writer(std::io::stdout().lock(),&x).is_err(){std::process::exit(1)}
            println!();
            std::process::exit(match x["run"]["status"].as_str(){Some("completed")=>0,Some("canceled")=>130,Some("offline")=>3,_=>1});
        }
        Err(e)=>{eprintln!("{}; usage: pandian-scanner --root ABS --stage ABS [--depth 0..32] [--exclude REL] [--cancel-file ABS]",e);std::process::exit(2)}
    }
}

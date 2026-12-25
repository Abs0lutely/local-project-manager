use pandian_history_lab::{init,open,ingest,pin,view};
use serde_json::Value;
use std::{io::{self,Read},path::Path};
fn run()->Result<Value,String>{
 let a:Vec<String>=std::env::args().skip(1).collect();
 match a.iter().map(|s|s.as_str()).collect::<Vec<_>>().as_slice(){
  ["view",dir,k]=>view(&open(Path::new(dir),false)?,k),
  ["init",dir]=>init(Path::new(dir)),
  ["ingest",dir,k]=>{let mut bytes=vec![];io::stdin().lock().take(134217729).read_to_end(&mut bytes).map_err(|_|"unreadable input")?;
   if bytes.len()>134217728{return Err("input exceeds documented 128 MiB lab limit".into())};let x:Value=serde_json::from_slice(&bytes).map_err(|_|"invalid JSON")?;
   ingest(&mut open(Path::new(dir),true)?,k,&x["scan"],&x["recognized"])
  },
  ["pin",dir,k,path,seq,kind]=>pin(&mut open(Path::new(dir),true)?,k,path,seq.parse().map_err(|_|"invalid version")?,kind),
  _=>Err("usage: init ABS_NEW_DIR | ingest ABS_DIR ROOT_KEY (stdin JSON) | pin ABS_DIR ROOT_KEY REL SCAN_SEQ KIND".into())
 }
}
fn main(){match run(){Ok(v)=>println!("{v}"),Err(e)=>{eprintln!("{e}");std::process::exit(2)}}}

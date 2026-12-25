use std::{fs::File,io::{self,Read,Write},path::PathBuf,process::ExitCode};
use pandian_recognize_m1_dev::{recognize,Input,Observation,Rules};
const MAX_INPUT:u64=64*1024*1024;

fn read_bounded(r:impl Read,limit:u64)->Result<Vec<u8>,&'static str>{
    let mut bytes=Vec::new();
    r.take(limit+1).read_to_end(&mut bytes).map_err(|_|"cannot read input")?;
    if bytes.len() as u64>limit{Err("byte budget exceeded")}else{Ok(bytes)}
}
fn run()->Result<(),&'static str>{
    let mut args=std::env::args_os().skip(1);
    let mut extra=None;
    let mut jsonl=false;let mut simulate=false;
    while let Some(arg)=args.next(){
        match arg.to_str(){
            Some("--simulate") if !simulate=>simulate=true,
            Some("--jsonl") if !jsonl=>jsonl=true,
            Some("--rules") if extra.is_none()=>{
                let p=args.next().ok_or("missing rule pack path")?;
                let p=PathBuf::from(p);
                if !p.is_file(){return Err("rule pack must be an explicit ordinary file");}
                extra=Some(read_bounded(File::open(p).map_err(|_|"cannot open rules")?,512*1024)?);
            },
            Some("--help")=>{println!("recognize [--simulate] [--jsonl] [--rules explicit-pack.yaml|json] < observations.json"); return Ok(());}
            _=>return Err("unknown or duplicate option"),
        }
    }
    let rules=Rules::compile(extra.as_deref())?;
    let raw=read_bounded(io::stdin().lock(),MAX_INPUT)?;
    let input:Input=if jsonl{
        let mut observations=Vec::<Observation>::new();
        for line in raw.split(|b|*b==b'\n'){
            if line.iter().all(|b|b.is_ascii_whitespace()){continue;}
            if line.len()>256*1024||observations.len()>=150000{return Err("JSONL input limits");}
            observations.push(serde_json::from_slice(line).map_err(|_|"invalid observation JSONL")?);
        }
        Input{schema_version:"1.0".into(),observations,manual_decisions:Vec::new()}
    }else{serde_json::from_slice(&raw).map_err(|_|"invalid observation JSON")?};
    if simulate&&extra.is_none(){return Err("--simulate requires an explicit rule pack")}
    let mut writer=io::stdout().lock();
    if simulate{let out=pandian_recognize_m1_dev::simulation::simulate(&input,&Rules::compile(None)?,&rules)?;serde_json::to_writer(&mut writer,&out)}
    else{let out=recognize(&input,&rules)?;serde_json::to_writer(&mut writer,&out)}.map_err(|_|"cannot write recognition result")?;
    writer.write_all(b"\n").map_err(|_|"cannot write output")?;
    Ok(())
}
fn main()->ExitCode{
    match run(){Ok(())=>ExitCode::SUCCESS,Err(e)=>{eprintln!("recognition refused: {e}");ExitCode::FAILURE}}
}

//! Test-only synthetic quarantine fixture. No caller-selected directory or disk operation API.
use crate::{consume, initialize, issue, CoreError};
use rusqlite::Connection;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{fs::{self,File,OpenOptions},io::{self,Read,Write},path::{Path,PathBuf}};

#[derive(Debug,PartialEq,Eq)]
pub enum Recovery { NoAttempt, PreparedSourceIntact, MovedAndCommitted, MovedButUncommitted, ManualReview }
#[derive(Clone,Copy,Debug)]
pub enum Interrupt { None, AfterPrepare, AfterMove }
pub struct Preview { token:String, observation:Value }
pub struct Lab { root:tempfile::TempDir, source:PathBuf, quarantine:PathBuf, ledger:PathBuf, marker:PathBuf }
fn fault(code:&'static str,text:&str)->CoreError { CoreError { code,message:text.into() } }
fn io_fault(_:io::Error)->CoreError { fault("ERR_IO_PERMISSION","fixture I/O could not be validated") }
const DATA:&[u8]=b"isolated synthetic fixture bytes; never execute";

fn observe(path:&Path)->Result<Value,CoreError>{
    let m=fs::symlink_metadata(path).map_err(io_fault)?;
    if !m.is_file() || m.file_type().is_symlink() || m.len()>8192 {
        return Err(fault("ERR_VALIDATION","fixture target is not a bounded regular file"));
    }
    let f=File::open(path).map_err(io_fault)?;
    let a=f.metadata().map_err(io_fault)?;
    #[cfg(unix)]
    fn identity(m:&fs::Metadata)->Value {
        use std::os::unix::fs::MetadataExt;
        json!({"dev":m.dev(),"inode":m.ino(),"links":m.nlink()})
    }
    #[cfg(not(unix))]
    fn identity(m:&fs::Metadata)->Value {
        json!({"created":m.created().ok().and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok()).map(|v|v.as_nanos().to_string())})
    }
    let mut data=Vec::new();f.take(8193).read_to_end(&mut data).map_err(io_fault)?;
    let b=fs::symlink_metadata(path).map_err(io_fault)?;
    if b.file_type().is_symlink()||identity(&a)!=identity(&b)||identity(&a)!=identity(&m)||data.len() as u64 != b.len() || a.modified().ok()!=b.modified().ok() {
        return Err(fault("ERR_STALE_REVISION","fixture target changed while observed"));
    }
    // Moving the file changes ctime on Unix. mtime, byte hash, and physical identity remain valid.
    let modified=b.modified().ok().and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t|t.as_nanos().to_string());
    Ok(json!({"identity":identity(&b),"modified":modified,"length":b.len(),"sha256":format!("{:x}",Sha256::digest(data))}))
}

impl Lab {
    pub fn new()->Result<Self,CoreError>{
        let root=tempfile::Builder::new().prefix("lpm-fixture-only-").tempdir().map_err(io_fault)?;
        let base=root.path().canonicalize().map_err(io_fault)?;
        let ledger=base.join("ledger"); fs::create_dir(&ledger).map_err(io_fault)?;initialize(&ledger)?;
        let source=base.join("synthetic.txt"); fs::write(&source,DATA).map_err(io_fault)?;
        let zone=base.join("quarantine"); fs::create_dir(&zone).map_err(io_fault)?;
        Ok(Self{root,source,quarantine:zone.join("synthetic.txt"),ledger,marker:zone.join("prepare.json")})
    }
    pub fn preview(&self)->Result<Preview,CoreError> {
        let observation=observe(&self.source)?;
        let token=issue(&self.ledger,"cleanup","cli",&observation)?;
        Ok(Preview{token,observation})
    }
    pub fn deny(&self,_preview:Preview) { /* deny creates no transaction or disk move */ }
    pub fn expire_for_test(&self)->Result<(),CoreError>{
        let c=Connection::open(self.ledger.join("catalog.sqlite3"))?;
        c.execute("UPDATE confirm_tokens SET expires_at=datetime('now','-10 seconds')",[])?;
        Ok(())
    }
    pub fn replace_for_test(&self,data:&[u8])->Result<(),CoreError>{
        fs::rename(&self.source,self.root.path().join("previous-fixture.txt")).map_err(io_fault)?;
        fs::write(&self.source,data).map_err(io_fault)
    }
    pub fn source_present(&self)->bool {self.source.is_file()}
    pub fn quarantine_present(&self)->bool{self.quarantine.is_file()}
    pub fn quarantine_bytes(&self)->Result<Vec<u8>,CoreError>{fs::read(&self.quarantine).map_err(io_fault)}
    pub fn apply(&self,preview:&Preview,interrupt:Interrupt)->Result<(),CoreError>{
        let history=self.recovery()?;
        if matches!(history, Recovery::MovedAndCommitted | Recovery::MovedButUncommitted | Recovery::ManualReview) {
            return Err(fault("ERR_CONFIRM_REQUIRED","fixture already processed or requires recovery"));
        }
        let current=observe(&self.source)?;
        // The database validates the current source against the ticket's preview and revision.
        // Immediately before rename, validate again inside the serialized transaction.
        let mut interruption=false;
        let result=consume(&self.ledger,"cleanup",&preview.token,&current,|tx|{
            let aborted=|_|rusqlite::Error::InvalidQuery;
            if observe(&self.source).map_err(aborted)? != preview.observation || fs::symlink_metadata(&self.quarantine).is_ok() {return Err(rusqlite::Error::InvalidQuery);}
            if history==Recovery::NoAttempt{
                let mut m=OpenOptions::new().create_new(true).write(true).open(&self.marker).map_err(|_|rusqlite::Error::InvalidQuery)?;
                m.write_all(preview.observation.to_string().as_bytes()).and_then(|_|m.sync_all()).map_err(|_|rusqlite::Error::InvalidQuery)?;
            }
            if matches!(interrupt,Interrupt::AfterPrepare){interruption=true;return Err(rusqlite::Error::InvalidQuery);}
            fs::rename(&self.source,&self.quarantine).map_err(|_|rusqlite::Error::InvalidQuery)?;
            if matches!(interrupt,Interrupt::AfterMove){interruption=true;return Err(rusqlite::Error::InvalidQuery);}
            tx.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,created_at,updated_at) VALUES('fixture-only','cleanup',1,'completed',datetime('now'),datetime('now'))",[])?;
            Ok(())
        });
        if interruption{return Err(fault("ERR_IO_PERMISSION","injected interruption; consult fixture recovery"));}
        result
    }
    pub fn recovery(&self)->Result<Recovery,CoreError>{
        let known=match fs::read(&self.marker){
            Ok(v)=>match serde_json::from_slice::<Value>(&v){Ok(v)=>v,Err(_)=>return Ok(Recovery::ManualReview)},
            Err(e) if e.kind()==io::ErrorKind::NotFound => return Ok(if fs::symlink_metadata(&self.quarantine).is_ok(){Recovery::ManualReview}else{Recovery::NoAttempt}),
            Err(e)=>return Err(io_fault(e))
        };
        let c=Connection::open_with_flags(self.ledger.join("catalog.sqlite3"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let committed:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM operation_journal WHERE id='fixture-only' AND status='completed')",[],|r|r.get(0))?;
        let s=fs::symlink_metadata(&self.source).is_ok();let q=fs::symlink_metadata(&self.quarantine).is_ok();
        Ok(match(s,q,committed){
            (true,false,false) if observe(&self.source).ok().as_ref()==Some(&known)=>Recovery::PreparedSourceIntact,
            (false,true,true) if observe(&self.quarantine).ok().as_ref()==Some(&known)=>Recovery::MovedAndCommitted,
            (false,true,false) if observe(&self.quarantine).ok().as_ref()==Some(&known)=>Recovery::MovedButUncommitted,
            _=>Recovery::ManualReview
        })
    }
}

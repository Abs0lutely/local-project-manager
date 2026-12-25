//! Bounded readiness parsing and owned-stream observation. No public API,
//! launch, process lookup, kill, external network, or group integration here.
//! The caller must own the OS handle and scope of the pipe, revalidate the
//! candidate's review and process birth, and supply a trusted live check.
//! Windows job ownership, cancellation, persistent log draining and fresh
//! service-level reassessment remain required before real group execution.
use regex::{Regex,RegexBuilder};
use std::{sync::{Arc,Mutex,atomic::{AtomicBool,AtomicU8,Ordering}},thread,time::{Duration,Instant}};
const MAX_LINE:usize=16*1024;
const MAX_BYTES:usize=2*1024*1024;
const MAX_LINES:usize=2000;
const MAX_PATTERN:usize=512;
const MAX_WAIT:Duration=Duration::from_secs(30);
const POLL:Duration=Duration::from_millis(10);
#[derive(Clone,Debug,PartialEq,Eq)]
struct Binding {run:String, epoch:u64,step:String,entry:String,pid:u32,birth:u64,review_sha256:String,cmdline_sha256:String}
impl Binding{
 fn valid(&self)->bool{
  let token=|s:&str|!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b));
  let digest=|s:&str|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())&&!s.bytes().all(|b|b==b'0');
  token(&self.run)&&token(&self.step)&&token(&self.entry)&&self.pid!=0&&self.birth!=0&&digest(&self.cmdline_sha256)&&digest(&self.review_sha256)
 }
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum Refusal {InvalidConfig,BindingMismatch,NotAlive,Timeout,StaleMatch,Disconnected,OutputBudget,InvalidLine}
struct Receipt {binding:Binding,matched_at:Instant,signal:Signal}
impl Receipt{
 // This permits consumption of the event only soon after it was observed.
 // It is NOT a repeating current-ready test: later dependents still need a
 // trustworthy renewed service probe from a future adapter.
 fn consume(self,b:&Binding,live_and_pipe:impl FnOnce(&Binding)->bool)->bool{
  &self.binding==b&&self.matched_at.elapsed()<=Duration::from_millis(250)
    &&!self.signal.closed.load(Ordering::Acquire)&&self.signal.state.load(Ordering::Acquire)==MATCH
    &&live_and_pipe(b)&&!self.signal.closed.load(Ordering::Acquire)&&self.matched_at.elapsed()<=Duration::from_millis(250)
 }
}
const WAIT:u8=0;
const MATCH:u8=1;
const BUDGET:u8=2;
const INVALID:u8=3;
#[derive(Clone)]
struct Signal {state:Arc<AtomicU8>,closed:Arc<AtomicBool>,matched:Arc<Mutex<Option<Instant>>>}
struct Gate {binding:Binding,signal:Signal,created:Instant,timeout:Duration}
struct Parser {signal:Signal,pattern:Regex,b:Vec<u8>,total:usize,lines:usize}
impl Gate{
 fn new(b:Binding,pattern:&str,timeout:Duration)->Result<(Self,Parser),Refusal>{
  if !b.valid()||timeout.is_zero()||timeout>MAX_WAIT||pattern.is_empty()||pattern.len()>MAX_PATTERN||pattern.chars().any(char::is_control){return Err(Refusal::InvalidConfig)}
  // Use a whole single line, not a substring matching e.g. "not READY".
  // This is an intentionally narrow configured regex subset, not the
  // production UI's full future arbitrary URL-extraction contract.
  let wrapped=format!(r"\A(?:{})\z",pattern);
  let regex=RegexBuilder::new(&wrapped).size_limit(128*1024).dfa_size_limit(128*1024).nest_limit(24).build().map_err(|_|Refusal::InvalidConfig)?;
  if regex.is_match(""){return Err(Refusal::InvalidConfig)}
  let signal=Signal{state:Arc::new(AtomicU8::new(WAIT)),closed:Arc::new(AtomicBool::new(false)),matched:Arc::new(Mutex::new(None))};
  Ok((Self{binding:b,signal:signal.clone(),created:Instant::now(),timeout},Parser{signal,pattern:regex,b:Vec::with_capacity(MAX_LINE),total:0,lines:0}))
 }
 fn wait(self,current:&Binding,mut live:impl FnMut(&Binding)->bool)->Result<Receipt,Refusal>{
  if current!=&self.binding{return Err(Refusal::BindingMismatch)}
  loop{
   if !live(current){return Err(Refusal::NotAlive)}
   let elapsed=self.created.elapsed();
   if elapsed>=self.timeout{return Err(Refusal::Timeout)}
   let state=self.signal.state.load(Ordering::Acquire);
   // An exhausted/disconnected pre-ready stream is not evidence. Once
   // closed, conservatively refuse even a buffered earlier match.
   if self.signal.closed.load(Ordering::Acquire){return Err(Refusal::Disconnected)}
   match state{
    MATCH=>{
     let at=self.signal.matched.lock().ok().and_then(|v|*v).ok_or(Refusal::StaleMatch)?;
     if at.elapsed()>Duration::from_millis(250){return Err(Refusal::StaleMatch)}
     if !live(current){return Err(Refusal::NotAlive)}
     if self.signal.closed.load(Ordering::Acquire){return Err(Refusal::Disconnected)}
     if self.created.elapsed()>=self.timeout{return Err(Refusal::Timeout)}
     return Ok(Receipt{binding:current.clone(),matched_at:at,signal:self.signal.clone()})
    },
    BUDGET=>return Err(Refusal::OutputBudget),
    INVALID=>return Err(Refusal::InvalidLine),
    _=>thread::sleep(POLL.min(self.timeout-elapsed))
   }
  }
 }
}
impl Parser{
 fn finish(&mut self,state:u8){
  self.b.fill(0);self.b.clear();
  if state==MATCH{match self.signal.matched.lock(){Ok(mut v)=>*v=Some(Instant::now()),Err(_)=>{self.signal.state.store(INVALID,Ordering::Release);return}}}
  let _=self.signal.state.compare_exchange(WAIT,state,Ordering::Release,Ordering::Relaxed);
 }
 fn feed(&mut self,data:&[u8]){
  if self.signal.state.load(Ordering::Acquire)!=WAIT{return}
  for &x in data{
   self.total+=1;if self.total>MAX_BYTES{self.finish(BUDGET);return}
   if x==b'\n'{
    self.lines+=1;if self.lines>MAX_LINES{self.finish(BUDGET);return}
    let raw=self.b.strip_suffix(b"\r").unwrap_or(&self.b);
    let Ok(s)=std::str::from_utf8(raw)else{self.finish(INVALID);return};
    if s.chars().any(char::is_control){self.finish(INVALID);return}
    if self.pattern.is_match(s){self.finish(MATCH);return}
    self.b.fill(0);self.b.clear();
   }else{
    if self.b.len()==MAX_LINE{self.finish(BUDGET);return}
    self.b.push(x);
   }
  }
 }
 // Called on EOF or reader fault, not timeout. No partial line can match.
 fn close(&mut self){self.b.fill(0);self.b.clear();self.signal.closed.store(true,Ordering::Release)}
}
impl Drop for Parser{fn drop(&mut self){self.close()}}

#[cfg(all(test,unix))]
mod tests{
 use super::*;
 use std::{io::{Read,Write},process::{Child,Command,Stdio},path::PathBuf};
 use sha2::{Sha256,Digest};
 // Exact current process birth only through /proc for OUR synthetic test child.
 // It is not a production Linux backend, nor a Windows handle attestation.
 fn identity(pid:u32)->Option<(u64,String)>{
  let base=PathBuf::from(format!("/proc/{pid}"));
  let stat=std::fs::read_to_string(base.join("stat")).ok()?;
  let start=stat.rsplit_once(") ")?.1.split_whitespace().nth(19)?.parse().ok()?;
  let cmd=std::fs::read(base.join("cmdline")).ok()?;if cmd.is_empty(){return None}
  Some((start,format!("{:x}",Sha256::digest(cmd))))
 }
 // Compiled in the test binary itself and executed only via an explicit
 // --exact child fixture. Never enumerates, searches or opens unrelated PIDs.
 #[test]fn inert_stdout_child(){
  let Ok(mode)=std::env::var("PANDIAN_V114_INERT_MODE")else{return};
  let mut out=std::io::stdout().lock();
  let mut ack=[0u8;1];std::io::stdin().read_exact(&mut ack).unwrap();assert_eq!(ack,[b'x']);
  match mode.as_str(){
   "ready"=>{out.write_all(b"noise\nSERVER RE").unwrap();out.flush().unwrap();thread::sleep(Duration::from_millis(20));out.write_all(b"ADY 127.0.0.1:8188\r\n").unwrap();}
   "wrong"=>out.write_all(b"NOT SERVER READY 127.0.0.1:8188\n").unwrap(),
   "partial"=>out.write_all(b"SERVER READY 127.0.0.1:8188").unwrap(),
   "output_budget"=>{out.write_all(&vec![b'x';MAX_LINE+1]).unwrap()},
   "invalid"=>out.write_all(b"\xff\n").unwrap(),
   "exit"=>return,
   "quiet"=>{},
   _=>panic!("unsupported inert mode")
  }
  out.flush().unwrap();drop(out);
  // An independently finite fixture lifetime even if test supervisor dies.
  thread::sleep(Duration::from_secs(3));
 }
 struct Own {child:Child,binding:Binding}
 impl Own{
  fn spawn(mode:&str)->Self{
   let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","runtime_gate::stdout_readiness::tests::inert_stdout_child","--nocapture","--test-threads=1"]).env("PANDIAN_V114_INERT_MODE",mode)
    .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
   let pid=child.id();let begin=Instant::now();
   let (birth,cmdline_sha256)=loop{
    if let Some(v)=identity(pid){break v}
    if !matches!(child.try_wait(),Ok(None))||begin.elapsed()>Duration::from_millis(100){panic!("fresh synthetic child identity unavailable")}
    thread::sleep(Duration::from_millis(2))
   };
   Self{child,binding:Binding{run:"inert_v114".into(),epoch:9,step:"shared_model".into(),entry:"model".into(),pid,birth,review_sha256:"c".repeat(64),cmdline_sha256}}
  }
  fn live(&mut self,b:&Binding)->bool{
   b==&self.binding&&matches!(self.child.try_wait(),Ok(None))&&identity(self.child.id())==Some((b.birth,b.cmdline_sha256.clone()))
  }
  fn stop(&mut self)->bool{
   // Only the exact owned process created by this test. A failure to
   // verify never becomes permission to terminate a guessed PID.
   if matches!(self.child.try_wait(),Ok(Some(_))){return true}
   let b=self.binding.clone();if !self.live(&b){return false}
   self.child.kill().is_ok()&&self.child.wait().is_ok()
  }
 }
 impl Drop for Own {fn drop(&mut self){let _=self.stop();}}
 fn sample(mode:&str,changed:bool)->Result<bool,Refusal>{
  let mut own=Own::spawn(mode);let b=own.binding.clone();
  let (g,mut parser)=Gate::new(b.clone(),r"SERVER READY 127\.0\.0\.1:8188",Duration::from_millis(380)).unwrap();
  let mut out=own.child.stdout.take().unwrap();let reader=thread::spawn(move||{
   // Continue owning/draining the pipe after the bounded readiness parser
   // is terminal; do not close it just because a match was seen.
   let mut buf=[0u8;1024];loop{match out.read(&mut buf){Ok(0)|Err(_)=>{parser.close();break},Ok(n)=>parser.feed(&buf[..n])}}
  });
  own.child.stdin.take().unwrap().write_all(b"x").unwrap();
  let mut current=b.clone();if changed{current.birth+=1;}
  let start=Instant::now();let result=g.wait(&current,|v|own.live(v));let elapsed=start.elapsed().as_millis();
  let value=result.map(|r|{
   assert!(r.consume(&b,|v|own.live(v)));
   // r has been moved; this owner cannot query or reuse a consumed receipt.
   thread::sleep(Duration::from_millis(500));assert!(own.live(&b));
   let done=own.stop();assert!(done);assert!(!own.live(&b));done
  });
  assert!(own.stop());reader.join().unwrap();println!("inert={mode} identity_changed={changed} elapsed_ms={elapsed} result={value:?} reaped=true");
  value
 }
 #[test]fn actual_owned_stdout_readiness_positive_negative_timeout_loss(){
  assert_eq!(sample("ready",false),Ok(true));
  assert_eq!(sample("wrong",false),Err(Refusal::Timeout));
  assert_eq!(sample("partial",false),Err(Refusal::Timeout));
  assert_eq!(sample("quiet",false),Err(Refusal::Timeout));
  assert_eq!(sample("output_budget",false),Err(Refusal::OutputBudget));
  assert_eq!(sample("invalid",false),Err(Refusal::InvalidLine));
  assert!(matches!(sample("exit",false),Err(Refusal::NotAlive|Refusal::Disconnected)));
  assert_eq!(sample("ready",true),Err(Refusal::BindingMismatch));
 }
 #[test]fn bounded_config_and_parser(){
  let b=Binding{run:"r".into(),epoch:1,step:"s".into(),entry:"e".into(),pid:1,birth:1,review_sha256:"c".repeat(64),cmdline_sha256:"b".repeat(64)};
  assert!(Gate::new(b.clone(),".*",Duration::from_secs(1)).is_err());
  assert!(Gate::new(b.clone(),"(a)\\1",Duration::from_secs(1)).is_err());
  assert!(Gate::new(b.clone(),"READY",Duration::from_secs(31)).is_err());
  let(g,mut p)=Gate::new(b.clone(),"READY",Duration::from_secs(1)).unwrap();
  for _ in 0..2001{p.feed(b"x\n")}
  assert!(matches!(g.wait(&b,|_|true),Err(Refusal::OutputBudget)));
  let(g,mut p)=Gate::new(b.clone(),"READY",Duration::from_secs(1)).unwrap();p.feed(b"READY\n");p.close();
  assert!(matches!(g.wait(&b,|_|true),Err(Refusal::Disconnected)));
  let(g,mut p)=Gate::new(b.clone(),"READY",Duration::from_secs(1)).unwrap();p.feed(b"READY\n");thread::sleep(Duration::from_millis(270));
  assert!(matches!(g.wait(&b,|_|true),Err(Refusal::StaleMatch)));
  let(g,mut p)=Gate::new(b.clone(),"READY",Duration::from_secs(1)).unwrap();p.feed(b"READY\n");let receipt=g.wait(&b,|_|true).unwrap();p.close();
  assert!(!receipt.consume(&b,|_|panic!("closed pipe at consume must refuse")));
  let(g,mut p)=Gate::new(b.clone(),"READY",Duration::from_secs(1)).unwrap();p.feed(b"READY\n");let receipt=g.wait(&b,|_|true).unwrap();
  let mut wrong=b.clone();wrong.review_sha256="d".repeat(64);
  assert!(!receipt.consume(&wrong,|_|panic!("wrong review must refuse")));
  let(g,mut p)=Gate::new(b.clone(),"READY",Duration::from_secs(1)).unwrap();p.feed(b"READY\n");let receipt=g.wait(&b,|_|true).unwrap();
  thread::sleep(Duration::from_millis(270));assert!(!receipt.consume(&b,|_|panic!("old receipt must refuse")));
 }
 #[test]fn own_handle_never_treats_other_child_as_ready_or_stops_it(){
  let mut a=Own::spawn("quiet");let mut b=Own::spawn("quiet");
  let ab=a.binding.clone();let bb=b.binding.clone();
  a.child.stdin.take().unwrap().write_all(b"x").unwrap();b.child.stdin.take().unwrap().write_all(b"x").unwrap();
  assert!(!a.live(&bb)&&!b.live(&ab));
  let(g,_p)=Gate::new(ab.clone(),"READY",Duration::from_millis(200)).unwrap();
  assert!(matches!(g.wait(&bb,|_|panic!("must reject before inspecting unrelated child")),Err(Refusal::BindingMismatch)));
  assert!(a.live(&ab)&&b.live(&bb));assert!(a.stop());assert!(b.live(&bb));
  assert!(b.stop());println!("two independently owned inert child processes: wrong handle identity refused, stopping first left second alive, both reaped separately");
 }

}

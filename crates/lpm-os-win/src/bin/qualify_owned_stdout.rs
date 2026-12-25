//! Self-only synthetic transport qualification. No arbitrary input programs,
//! command/working-dir paths, environment variables, service or network.
#[cfg(not(windows))]
fn main(){eprintln!("Windows-only qualification");std::process::exit(2)}
#[cfg(windows)]
mod win {
 use lpm_os_win::supervised::{Suspended,CapturePoll};
 use std::{io::{self,Read,Write},thread,time::{Duration,Instant}};
 const TAG:&str="synthetic_ready_v115";
 // Every child mode is inert and independently time-bounded.
 fn fixture(mode:&str){
  // stdin should be detached from the real operator; immediate pipe EOF.
  let mut b=[0u8;1];assert_eq!(io::stdin().read(&mut b).unwrap(),0);
  match mode{
   "stdout"=>{print!("synthetic_ready_");io::stdout().flush().unwrap();thread::sleep(Duration::from_millis(30));println!("v115");io::stdout().flush().unwrap();}
   "stderr"=>{eprintln!("{TAG}");io::stderr().flush().unwrap();}
   "wrong"=>{println!("not {TAG}");io::stdout().flush().unwrap();}
   "quiet"=>{},
   "exit"=>return,
   "closed"|"write_closed"=>{
    if mode=="write_closed"{println!("{TAG}");io::stdout().flush().unwrap();}
    use windows_sys::Win32::{Foundation::{CloseHandle,INVALID_HANDLE_VALUE},System::Console::{GetStdHandle,STD_OUTPUT_HANDLE,STD_ERROR_HANDLE}};
    let o=unsafe{GetStdHandle(STD_OUTPUT_HANDLE)};let e=unsafe{GetStdHandle(STD_ERROR_HANDLE)};
    assert!(!o.is_null()&&o!=INVALID_HANDLE_VALUE&&o==e);assert_ne!(unsafe{CloseHandle(o)},0);
   },
   "overflow"=>{for _ in 0..8{io::stdout().write_all(&[b'x';4096]).unwrap()}io::stdout().flush().unwrap();}
   // A child of our job, solely our own executable fixture. Root then exits.
   "tree"=>{let ex=std::env::current_exe().unwrap();let _leaf=std::process::Command::new(ex).args(["--fixture","leaf"]).spawn().unwrap();return}
   "leaf"=>{thread::sleep(Duration::from_secs(4));return}
   _=>panic!("unsupported synthetic fixture mode"),
  }
  thread::sleep(Duration::from_secs(3));
 }
 fn prepare(mode:&str)->Suspended{
  Suspended::create_capture_for_qualification(mode).expect("creation of owned suspended synthetic process")
 }
 #[derive(Debug,PartialEq,Eq)]enum ResultKind{Matched,Timeout,Budget,Unavailable}
 fn observe(s:&mut Suspended)->ResultKind{
  let time=Instant::now();let mut line=Vec::new();let mut total=0usize;
  while time.elapsed()<Duration::from_millis(650){
   match s.read_capture().expect("verified owned pipe read"){
    CapturePoll::Data(b)=>{
     assert!(b.len()<=4096);total+=b.len();if total>65536{return ResultKind::Budget}
     for c in b {if c==b'\n'{
      let content=line.strip_suffix(b"\r").unwrap_or(&line);if content==TAG.as_bytes(){return if s.capture_live().unwrap(){ResultKind::Matched}else{ResultKind::Unavailable}}
      line.clear();
     }else{if line.len()>=16*1024{return ResultKind::Budget}line.push(c)}}
    },
    CapturePoll::Quiet=>thread::sleep(Duration::from_millis(10)),
    CapturePoll::Closed|CapturePoll::RootUnavailable=>return ResultKind::Unavailable,
   }
  }ResultKind::Timeout
 }
 pub fn main(){
  let args:Vec<String>=std::env::args().skip(1).collect();
  if args.len()==2&&args[0]=="--fixture"{fixture(&args[1]);return}
  assert!(args.is_empty(),"qualification only accepts no args or inert internal mode");
  assert!(Suspended::create_capture_for_qualification("not-a-fixture").is_err());
  for (mode,expected) in [("stdout",ResultKind::Matched),("stderr",ResultKind::Matched),("wrong",ResultKind::Timeout),("quiet",ResultKind::Timeout),("overflow",ResultKind::Budget),("exit",ResultKind::Unavailable),("tree",ResultKind::Unavailable),("closed",ResultKind::Unavailable),("write_closed",ResultKind::Unavailable)]{
   let mut s=prepare(mode);
   // This API must not report data from a suspended/unverified root.
   assert!(matches!(s.read_capture().unwrap(),CapturePoll::RootUnavailable));
   s.resume().unwrap();if mode=="write_closed"{thread::sleep(Duration::from_millis(150));}let result=observe(&mut s);assert_eq!(result,expected,"fixture {mode}");
   if result==ResultKind::Matched {thread::sleep(Duration::from_millis(500));assert!(s.capture_live().unwrap())}
   assert!(s.abort(),"owned job was not observed empty");assert!(!s.capture_live().unwrap());
   println!("mode={mode} result={result:?} verified_job_empty=true");
  }
  let mut first=prepare("quiet");let mut second=prepare("quiet");first.resume().unwrap();second.resume().unwrap();
  assert_ne!(first.identity().ledger_parts(),second.identity().ledger_parts());
  assert!(first.capture_live().unwrap()&&second.capture_live().unwrap());assert!(first.abort());assert!(second.capture_live().unwrap());assert!(second.abort());
  println!("two separately born owned jobs: stopping one leaves the other alive; both empty after own cleanup");
 }
}
#[cfg(windows)] fn main(){win::main()}

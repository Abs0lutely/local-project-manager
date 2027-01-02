//! Opt-in timing receipts for the existing advanced scan pipeline.
//! Counts and fixed stage names only. No paths, file data, or catalog writes.
use std::{io::Write,time::{Duration,Instant}};
fn enabled()->bool { std::env::var_os("PANDIAN_SCAN_PROFILE").as_deref()==Some(std::ffi::OsStr::new("1")) }
pub struct Span(Option<Instant>);
impl Span {
    pub fn start()->Self {
        Self(enabled().then(Instant::now))
    }
    /// Best effort; a closed stderr must not change scan behavior.
    pub fn finish(self,stage:&'static str,count:usize) {
        if let Some(start)=self.0 {
            let elapsed=start.elapsed().as_micros();
            let _=writeln!(std::io::stderr().lock(),"PANDIAN_SCAN_PROFILE_V1 stage={stage} elapsed_us={elapsed} count={count}");
        }
    }
}
pub struct Accumulator { enabled:bool, elapsed:Duration, count:usize }
impl Accumulator{
    pub fn new()->Self {Self{enabled:enabled(),elapsed:Duration::ZERO,count:0}}
    pub fn measure<T>(&mut self, f:impl FnOnce()->T)->T{
        if !self.enabled{return f()}
        let start=Instant::now();
        let result=f();
        self.elapsed+=start.elapsed();
        self.count+=1;
        result
    }
    pub fn finish(self,stage:&'static str){
        if self.enabled {
            let elapsed=self.elapsed.as_micros();
            let count=self.count;
            let _=writeln!(std::io::stderr().lock(),"PANDIAN_SCAN_PROFILE_V1 stage={stage} elapsed_us={elapsed} count={count}");
        }
    }
}

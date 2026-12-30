// QA only: exercise the production in-process desktop dispatch with an
// explicit disposable test catalog; no window or production IPC listener.
use std::io::{self, Read};
fn main() {
    let path=std::env::args().nth(1).expect("disposable catalog path");
    let mut raw=String::new();
    io::stdin().read_to_string(&mut raw).unwrap();
    let value:serde_json::Value=serde_json::from_str(&raw).unwrap();
    let output=lpm_desktop::dispatch(std::path::Path::new(&path),value);
    println!("{}",output);
}

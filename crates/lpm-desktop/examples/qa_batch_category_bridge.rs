// Synthetic QA bridge. The actual ordinary desktop dispatcher, not a mocked
// category response. No native window or real drive scan is started.
use std::{io::{self, Read},path::PathBuf};
fn main(){
    let path=PathBuf::from(std::env::args().nth(1).expect("isolated fixture catalog path"));
    let mut raw=String::new();io::stdin().read_to_string(&mut raw).unwrap();
    let value:serde_json::Value=serde_json::from_str(&raw).unwrap();
    let output=if lpm_desktop::simple_inventory::is_simple_request(&value){
      lpm_desktop::simple_inventory::SimpleInventory::new_normal(path,false).dispatch(value)
    }else{lpm_desktop::dispatch(&path,value)};
    println!("{}",output);
}

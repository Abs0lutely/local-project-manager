//! Tiny conservative declarative grammar. No CMake execution, variable
//! expansion, string interpolation, includes, macros, functions or evaluation.
//! Anything outside the proved subset leaves ownership unknown.
use std::collections::{BTreeMap,BTreeSet};
#[derive(Default,Debug)]
pub struct Plan{
 pub executables:BTreeMap<String,Vec<String>>,
 pub libraries:BTreeMap<String,Vec<String>>,
 pub children:BTreeSet<String>,
 pub links:Vec<(String,Vec<String>)>,
}
fn ident(s:&str)->bool{!s.is_empty()&&s.chars().all(|c|c.is_alphanumeric()||matches!(c,'_'|'-'|'.'|'+'))}
fn path(s:&str)->bool{super::relative(s)&&s.split('/').all(|v|ident(v)&&v!="."&&v!="..")}
fn source(s:&str)->bool{path(s)&&!matches!(s,"IMPORTED"|"ALIAS"|"GLOBAL"|"EXCLUDE_FROM_ALL"|"WIN32"|"MACOSX_BUNDLE"|"STATIC"|"OBJECT")}
fn tokenize(text:&str)->Option<Vec<(String,Vec<String>)>>{
 if text.len()>8192{return None}
 let mut it=text.chars().peekable();let mut out=Vec::new();
 // Bracket comments are not line comments: reject, not accidentally parse
 // a command on a following line as active text.
 fn skip(it:&mut std::iter::Peekable<std::str::Chars<'_>>)->Option<()>{
  loop{match it.peek().copied(){
   Some(c) if c.is_whitespace()=>{it.next();},
   Some('#')=>{it.next();if it.peek()==Some(&'['){return None}while it.peek().is_some_and(|x|*x!='\n'){it.next();}},
   _=>return Some(()),
  }}
 }
 loop{
  skip(&mut it)?;if it.peek().is_none(){break}
  if out.len()>=128{return None}
  let mut name=String::new();while it.peek().is_some_and(|c|c.is_ascii_alphanumeric()||*c=='_'){name.push(it.next()?);}
  if name.is_empty()||!name.as_bytes()[0].is_ascii_alphabetic(){return None}
  skip(&mut it)?;if it.next()!=Some('('){return None}
  let mut args=Vec::new();
  loop{
   skip(&mut it)?;
   if it.peek()==Some(&')'){it.next();break}
   if args.len()>=256{return None}
   let mut arg=String::new();
   while it.peek().is_some_and(|c|c.is_alphanumeric()||matches!(c,'_'|'-'|'.'|'+'|'/'|':')){arg.push(it.next()?);}
   // Reject nested parentheses, quotes, variable/escape/bracket tokens and
   // token concatenations. Newlines and case-insensitive command names are safe.
   if arg.is_empty()||!it.peek().is_some_and(|c|c.is_whitespace()||*c==')'||*c=='#'){return None}
   args.push(arg);
  }
  out.push((name.to_ascii_lowercase(),args));
 }
 Some(out)
}
pub fn parse(text:&str)->Option<Plan>{
 let mut p=Plan::default();let mut names=BTreeSet::new();
 for (cmd,a) in tokenize(text)?{
  match cmd.as_str(){
   "cmake_minimum_required" if a.len()==2&&a[0]=="VERSION"&&a[1].chars().all(|c|c.is_ascii_digit()||c=='.')=>{},
   "project" if !a.is_empty()&&a.iter().all(|x|ident(x))=>{},
   "add_executable" if a.len()>=2&&ident(&a[0])&&a[1..].iter().all(|s|source(s))=>{
     if !names.insert(a[0].clone()){return None}p.executables.insert(a[0].clone(),a[1..].to_vec());
   },
   "add_library" if a.len()>=3&&ident(&a[0])&&matches!(a[1].as_str(),"STATIC"|"OBJECT")&&a[2..].iter().all(|s|source(s))=>{
     if !names.insert(a[0].clone()){return None}p.libraries.insert(a[0].clone(),a[2..].to_vec());
   },
   "add_subdirectory" if a.len()==1&&path(&a[0])=>{if !p.children.insert(a[0].clone()){return None}},
   "target_link_libraries" if a.len()>=3&&ident(&a[0])&&matches!(a[1].as_str(),"PRIVATE"|"PUBLIC")&&a[2..].iter().all(|s|ident(s)&&!matches!(s.as_str(),"debug"|"optimized"|"general"|"INTERFACE"|"PRIVATE"|"PUBLIC"))=>{
     p.links.push((a[0].clone(),a[2..].to_vec()));
   },
   _=>return None,
  }
 }
 Some(p)
}

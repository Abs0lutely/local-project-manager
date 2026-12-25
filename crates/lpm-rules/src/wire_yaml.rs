//! Bound scalar/event decoding; never expands external tags, aliases, or merges.
use serde_json::{Value as V,Map};
use yaml_rust2::{parser::{Event as E,Parser},scanner::TScalarStyle};
type P<'a>=Parser<std::str::Chars<'a>>;
type R<T>=Result<T,&'static str>;
fn next(p:&mut P<'_>)->R<E>{p.next_token().map(|r|r.0).map_err(|_|"ERR_VALIDATION: YAML syntax")}
fn scalar(s:String,style:TScalarStyle)->R<V>{
 if s.len()>8192||s.chars().any(|x|x.is_control()&&!matches!(x,'\t'|'\n'|'\r')){return Err("ERR_VALIDATION: scalar budget")}
 if style==TScalarStyle::Plain{
  match s.as_str(){"true"=>return Ok(V::Bool(true)),"false"=>return Ok(V::Bool(false)),"null"|"~"=>return Ok(V::Null),_=>{}}
  if let Ok(n)=s.parse::<serde_json::Number>(){return Ok(V::Number(n))}
 } Ok(V::String(s))
}
fn take(p:&mut P<'_>,v:E,dep:usize,n:&mut usize)->R<V>{
 *n+=1;if *n>5000||dep>32{return Err("ERR_VALIDATION: document bounds")}
 match v{
  E::Scalar(s,style,0,None)=>scalar(s,style),
  E::SequenceStart(0,None)=>{let mut a=vec![];loop{let e=next(p)?;if e==E::SequenceEnd{break}a.push(take(p,e,dep+1,n)?)}Ok(V::Array(a))},
  E::MappingStart(0,None)=>{let mut m=Map::new();loop{let e=next(p)?;if e==E::MappingEnd{break}
   let E::Scalar(k,_,0,None)=e else{return Err("ERR_VALIDATION: literal mapping keys only")};
   *n+=1;if k=="<<"||k.len()>256||k.is_empty()||k.chars().any(char::is_control)||m.contains_key(&k){return Err("ERR_VALIDATION: invalid or duplicate key")}
   let e=next(p)?;m.insert(k,take(p,e,dep+1,n)?);}Ok(V::Object(m))},
  _=>Err("ERR_VALIDATION: nonliteral YAML construct not supported")
 }
}
pub(super) fn parse(bytes:&[u8])->R<V>{
 if bytes.len()>512*1024{return Err("ERR_VALIDATION: byte budget")}
 let t=std::str::from_utf8(bytes).map_err(|_|"ERR_VALIDATION: rules require UTF-8")?;
 let mut p=Parser::new_from_str(t.trim_start_matches('\u{feff}'));
 if next(&mut p)?!=E::StreamStart||next(&mut p)?!=E::DocumentStart{return Err("ERR_VALIDATION: missing document")}
 let head=next(&mut p)?;let val=take(&mut p,head,1,&mut 0)?;
 if next(&mut p)?!=E::DocumentEnd||next(&mut p)?!=E::StreamEnd{return Err("ERR_VALIDATION: one complete document required")}Ok(val)
}

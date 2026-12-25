//! Literal JSON; object ordering is irrelevant, but duplicate keys are rejected.
use serde::{Deserialize,Deserializer,de::{self,Visitor,MapAccess,SeqAccess}};
use serde_json::{Value,Map,Number};
use std::fmt;
struct Unique(Value);
struct V;
impl<'de> Deserialize<'de> for Unique{fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{d.deserialize_any(V)}}
impl<'de> Visitor<'de> for V{
 type Value=Unique;
 fn expecting(&self,f:&mut fmt::Formatter)->fmt::Result{write!(f,"JSON without duplicate keys")}
 fn visit_bool<E:de::Error>(self,v:bool)->Result<Unique,E>{Ok(Unique(Value::Bool(v)))}
 fn visit_i64<E:de::Error>(self,v:i64)->Result<Unique,E>{Ok(Unique(Value::Number(v.into())))}
 fn visit_u64<E:de::Error>(self,v:u64)->Result<Unique,E>{Ok(Unique(Value::Number(v.into())))}
 fn visit_f64<E:de::Error>(self,v:f64)->Result<Unique,E>{Ok(Unique(Value::Number(Number::from_f64(v).ok_or_else(||E::custom("nonfinite number"))?)))}
 fn visit_str<E:de::Error>(self,v:&str)->Result<Unique,E>{Ok(Unique(Value::String(v.into())))}
 fn visit_string<E:de::Error>(self,v:String)->Result<Unique,E>{Ok(Unique(Value::String(v)))}
 fn visit_unit<E:de::Error>(self)->Result<Unique,E>{Ok(Unique(Value::Null))}
 fn visit_none<E:de::Error>(self)->Result<Unique,E>{Ok(Unique(Value::Null))}
 fn visit_seq<A:SeqAccess<'de>>(self,mut a:A)->Result<Unique,A::Error>{let mut v=Vec::new();while let Some(Unique(x))=a.next_element::<Unique>()?{v.push(x)}Ok(Unique(Value::Array(v)))}
 fn visit_map<A:MapAccess<'de>>(self,mut a:A)->Result<Unique,A::Error>{let mut v=Map::new();while let Some((k,Unique(x)))=a.next_entry::<String,Unique>()?{if v.insert(k,x).is_some(){return Err(de::Error::custom("duplicate key"))}}Ok(Unique(Value::Object(v)))}
}
pub(crate) fn parse(s:&str)->Option<Value>{let v=serde_json::from_str::<Unique>(s).ok()?.0;v.is_object().then_some(v)}
#[cfg(test)]mod tests{use super::*;#[test]fn unordered_and_duplicate_differ(){assert!(parse(r#"{"model":"a","environment":"b"}"#).is_some());assert!(parse(r#"{"model":"a","model":"b"}"#).is_none());assert!(parse(r#"{"model":"a","meta":{"same":1,"same":2}}"#).is_none());assert!(parse(r#"{"m\u006fdel":"a","model":"a"}"#).is_none());}}

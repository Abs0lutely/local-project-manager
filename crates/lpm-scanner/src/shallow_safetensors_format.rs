//! Strict bounded Safetensors header evidence, never tensor data or inference.
use crate::shallow_zip_format::FormatCheck;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};
use std::{fmt, io::{self, Read, Seek, SeekFrom}};

const MAX_HEADER_BYTES: u64 = 1024 * 1024;
pub const MAX_BYTES_CHECKED: u64 = 8 + MAX_HEADER_BYTES;

enum Invalid {
    Rejected,
    Pending(&'static str),
}
type Parse<T> = Result<T, Invalid>;

fn input_error(error: io::Error) -> Invalid {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        Invalid::Pending("safetensors_structure_unconfirmed")
    } else {
        Invalid::Pending("content_unavailable")
    }
}

pub(crate) fn check(file: &mut (impl Read + Seek), size: u64) -> FormatCheck {
    match header(file, size) {
        Ok(n) => FormatCheck::Verified(n),
        Err(Invalid::Rejected) => FormatCheck::Rejected("non_safetensors_structure"),
        Err(Invalid::Pending(reason)) => FormatCheck::Pending(reason),
    }
}

fn header(file: &mut (impl Read + Seek), size: u64) -> Parse<u64> {
    if size < 8 {
        return Err(if size == 0 { Invalid::Rejected } else {
            Invalid::Pending("safetensors_structure_unconfirmed")
        });
    }
    file.seek(SeekFrom::Start(0)).map_err(input_error)?;
    let mut prefix = [0u8; 8];
    file.read_exact(&mut prefix).map_err(input_error)?;
    let n = u64::from_le_bytes(prefix);
    if n == 0 { return Err(Invalid::Rejected); }
    if size == 8 {
        return Err(Invalid::Pending("safetensors_structure_unconfirmed"));
    }

    // The first JSON header byte must be '{'; do not read raw tensor data.
    let mut first = [0u8; 1];
    file.read_exact(&mut first).map_err(input_error)?;
    if first[0] != b'{' { return Err(Invalid::Rejected); }

    let data_start = n.checked_add(8).ok_or(Invalid::Rejected)?;
    if data_start > size {
        return Err(Invalid::Pending("safetensors_structure_unconfirmed"));
    }
    if n > MAX_HEADER_BYTES {
        return Err(Invalid::Pending("safetensors_metadata_budget"));
    }
    let mut json = vec![0u8; n as usize];
    json[0] = first[0];
    file.read_exact(&mut json[1..]).map_err(input_error)?;

    // The format allows ASCII spaces as padding after one UTF-8 JSON object.
    // Do not accept trailing objects, control whitespace or duplicate keys.
    let mut stream = serde_json::Deserializer::from_slice(&json).into_iter::<UniqueValue>();
    let header = stream.next().ok_or(Invalid::Rejected)?
        .map_err(|_| Invalid::Rejected)?.0;
    if json[stream.byte_offset()..].iter().any(|byte| *byte != b' ') {
        return Err(Invalid::Rejected);
    }
    let fields = header.as_object().ok_or(Invalid::Rejected)?;

    let mut extents = Vec::new();
    let mut unsupported_dtype = false;
    let capacity = size - data_start;
    for (name, value) in fields {
        if name == "__metadata__" {
            let notes = value.as_object().ok_or(Invalid::Rejected)?;
            if notes.values().any(|v| !v.is_string()) { return Err(Invalid::Rejected); }
            continue;
        }
        if name.is_empty() { return Err(Invalid::Rejected); }
        let tensor = value.as_object().ok_or(Invalid::Rejected)?;
        if tensor.len() != 3 { return Err(Invalid::Rejected); }
        let dtype = tensor.get("dtype").and_then(Value::as_str).ok_or(Invalid::Rejected)?;
        if dtype.is_empty() { return Err(Invalid::Rejected); }
        let shape = tensor.get("shape").and_then(Value::as_array).ok_or(Invalid::Rejected)?;
        let dims = shape.iter().map(|d| d.as_u64().ok_or(Invalid::Rejected))
            .collect::<Parse<Vec<_>>>()?;
        let elements = if dims.contains(&0) { 0 } else {
            dims.into_iter().try_fold(1u64, |a, b| a.checked_mul(b).ok_or(Invalid::Rejected))?
        };
        let offsets = tensor.get("data_offsets").and_then(Value::as_array).ok_or(Invalid::Rejected)?;
        let [begin, end] = offsets.as_slice() else { return Err(Invalid::Rejected) };
        let begin = begin.as_u64().ok_or(Invalid::Rejected)?;
        let end = end.as_u64().ok_or(Invalid::Rejected)?;
        if begin > end || end > capacity { return Err(Invalid::Rejected); }

        if let Some(width) = dtype_bytes(dtype) {
            let length = elements.checked_mul(width).ok_or(Invalid::Rejected)?;
            if end - begin != length { return Err(Invalid::Rejected); }
        } else {
            // Unknown/sub-byte dtype is not evidence for correct byte extents.
            unsupported_dtype = true;
        }
        extents.push((begin, end));
    }

    // Even a legitimate empty/metadata-only container is not model evidence.
    if extents.is_empty() {
        return Err(Invalid::Pending("safetensors_structure_unconfirmed"));
    }

    // Relative tensor offsets must cover the entire payload without overlaps,
    // holes or extra bytes. Zero-sized tensors are allowed at a boundary.
    extents.sort_unstable();
    let mut cursor = 0;
    for (begin, end) in extents {
        if begin != cursor { return Err(Invalid::Rejected); }
        cursor = end;
    }
    if cursor != capacity { return Err(Invalid::Rejected); }
    if unsupported_dtype {
        return Err(Invalid::Pending("safetensors_structure_unsupported"));
    }
    Ok(data_start)
}

fn dtype_bytes(dtype: &str) -> Option<u64> {
    Some(match dtype {
        "BOOL" | "U8" | "I8" | "F8_E4M3" | "F8_E5M2" | "F8_E8M0" => 1,
        "U16" | "I16" | "F16" | "BF16" => 2,
        "U32" | "I32" | "F32" => 4,
        "U64" | "I64" | "F64" => 8,
        _ => return None,
    })
}

/// The ordinary Value deserializer accepts duplicate map keys. Safetensors
/// forbids them; explicitly reject duplicates in every object before validation.
struct UniqueValue(Value);
impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueValue;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON with unique object keys")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value,E> { Ok(UniqueValue(Value::Bool(v))) }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value,E> { Ok(UniqueValue(Value::Number(v.into()))) }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value,E> { Ok(UniqueValue(Value::Number(v.into()))) }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value,E> {
                Number::from_f64(v).map(|n| UniqueValue(Value::Number(n))).ok_or_else(|| E::custom("invalid number"))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value,E> { Ok(UniqueValue(Value::String(v.into()))) }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value,E> { Ok(UniqueValue(Value::String(v))) }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value,E> { Ok(UniqueValue(Value::Null)) }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value,E> { Ok(UniqueValue(Value::Null)) }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value,A::Error> {
                let mut values = Vec::new();
                while let Some(value) = seq.next_element::<UniqueValue>()? { values.push(value.0); }
                Ok(UniqueValue(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value,A::Error> {
                let mut values = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if values.contains_key(&key) { return Err(de::Error::custom("duplicate key")); }
                    values.insert(key, map.next_value::<UniqueValue>()?.0);
                }
                Ok(UniqueValue(Value::Object(values)))
            }
        }
        d.deserialize_any(UniqueVisitor)
    }
}

#[cfg(test)]
mod tests;

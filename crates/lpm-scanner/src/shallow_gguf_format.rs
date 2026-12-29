//! Bounded GGUF model-container evidence. Tensor payloads are never read.
use crate::shallow_zip_format::FormatCheck;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read, Seek, SeekFrom},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// Common large token/merge arrays require about 10 MiB for complete metadata evidence.
// This is a hard metadata-only read budget, not a payload limit.
pub const MAX_BYTES_CHECKED: u64 = 16 * 1024 * 1024;
const MAX_IO: usize = 32_768;
const MAX_ENTRIES: u64 = 16_384;
const MAX_STRINGS: u64 = 262_144;

#[derive(Debug)]
enum Failure {
    Structure,
    Unsupported,
    Budget,
    Io,
}
type Parse<T> = Result<T, Failure>;

struct Metadata<'a, F> {
    file: &'a mut F,
    size: u64,
    cursor: u64,
    physical: u64,
    bytes: u64,
    io: usize,
    window: [u8; 4096],
    window_begin: u64,
    window_len: usize,
}

impl<F: Read + Seek> Metadata<'_, F> {
    fn end(&self, n: u64) -> Parse<u64> {
        self.cursor
            .checked_add(n)
            .filter(|end| *end <= self.size)
            .ok_or(Failure::Structure)
    }

    fn skip(&mut self, n: u64) -> Parse<()> {
        self.cursor = self.end(n)?;
        Ok(())
    }

    fn fill(&mut self, n: usize) -> Parse<()> {
        let end = self.end(n as u64)?;
        if n > self.window.len() || self.bytes + n as u64 > MAX_BYTES_CHECKED || self.io >= MAX_IO {
            return Err(Failure::Budget);
        }
        if self.physical != self.cursor {
            self.file
                .seek(SeekFrom::Start(self.cursor))
                .map_err(|_| Failure::Io)?;
        }
        self.file.read_exact(&mut self.window[..n]).map_err(|err| {
            if err.kind() == io::ErrorKind::UnexpectedEof {
                Failure::Structure
            } else {
                Failure::Io
            }
        })?;
        self.physical = end;
        self.io += 1;
        self.bytes += n as u64;
        self.window_begin = self.cursor;
        self.window_len = n;
        Ok(())
    }

    fn contains(&self, n: usize) -> bool {
        self.cursor
            .checked_sub(self.window_begin)
            .is_some_and(|offset| {
                offset <= self.window_len as u64 && n as u64 <= self.window_len as u64 - offset
            })
    }

    fn take(&mut self, n: usize) -> Parse<&[u8]> {
        if !self.contains(n) {
            self.fill(n)?;
        }
        let offset = (self.cursor - self.window_begin) as usize;
        self.cursor += n as u64;
        Ok(&self.window[offset..offset + n])
    }

    fn u32(&mut self) -> Parse<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn u64(&mut self) -> Parse<u64> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn text(&mut self, max: u64) -> Parse<String> {
        let n = self.u64()?;
        if n > max {
            return Err(Failure::Budget);
        }
        let value = std::str::from_utf8(self.take(n as usize)?).map_err(|_| Failure::Structure)?;
        if value.is_empty() || value.chars().any(char::is_control) {
            return Err(Failure::Structure);
        }
        Ok(value.to_owned())
    }

    // Optional descriptive metadata must not make an otherwise supported
    // GGUF disappear from the library. Only bounded, nonempty text is usable.
    fn optional_text(&mut self) -> Parse<Option<String>> {
        let n = self.u64()?;
        if n > 512 {
            self.skip(n)?;
            return Ok(None);
        }
        Ok(std::str::from_utf8(self.take(n as usize)?).ok()
            .filter(|v| !v.is_empty() && !v.chars().any(char::is_control))
            .map(str::to_owned))
    }

    fn skip_value(&mut self, kind: u32) -> Parse<()> {
        match kind {
            8 => {
                let n = self.u64()?;
                self.skip(n)
            }
            9 => {
                let element = self.u32()?;
                let count = self.u64()?;
                if element == 8 {
                    if count > MAX_STRINGS {
                        return Err(Failure::Budget);
                    }
                    for remaining in (1..=count).rev() {
                        // Every remaining item has at least an eight-byte length.
                        // Reading only that known metadata extent cannot read tensors.
                        let minimum = remaining * 8;
                        self.end(minimum)?;
                        if !self.contains(8) {
                            self.fill((minimum.min(4096)) as usize)?;
                        }
                        let n = self.u64()?;
                        self.skip(n)?;
                    }
                    Ok(())
                } else {
                    let width = scalar_width(element)?;
                    self.skip(width.checked_mul(count).ok_or(Failure::Structure)?)
                }
            }
            other => self.skip(scalar_width(other)?),
        }
    }
}

fn scalar_width(kind: u32) -> Parse<u64> {
    match kind {
        0 | 1 | 7 => Ok(1),
        2 | 3 => Ok(2),
        4..=6 => Ok(4),
        10..=12 => Ok(8),
        _ => Err(Failure::Unsupported),
    }
}

#[cfg(test)]
pub(crate) fn check(file: &mut (impl Read + Seek), size: u64) -> FormatCheck {
    check_with_identity(file,size).0
}

pub(crate) fn check_with_identity(file: &mut (impl Read + Seek), size: u64) -> (FormatCheck,Option<Value>) {
    let mut reader = Metadata {
        file,
        size,
        cursor: 0,
        physical: 0,
        bytes: 0,
        io: 0,
        window: [0; 4096],
        window_begin: 0,
        window_len: 0,
    };
    let initial = size.min(4) as usize;
    if initial == 0 {
        return (FormatCheck::Rejected("non_gguf_signature"),None);
    }
    match reader.take(initial) {
        Ok(prefix) if !b"GGUF".starts_with(prefix) => {
            return (FormatCheck::Rejected("non_gguf_signature"),None)
        }
        Ok(_) => {}
        Err(Failure::Io) => return (FormatCheck::Pending("content_unavailable"),None),
        Err(_) => return (FormatCheck::Pending("gguf_structure_unconfirmed"),None),
    }
    match model_structure(&mut reader) {
        Ok(identity) => (FormatCheck::Verified(reader.bytes),identity),
        Err(Failure::Budget) => (FormatCheck::Pending("gguf_metadata_budget"),None),
        Err(Failure::Unsupported) => (FormatCheck::Pending("gguf_structure_unsupported"),None),
        Err(Failure::Structure) => (FormatCheck::Pending("gguf_structure_unconfirmed"),None),
        Err(Failure::Io) => (FormatCheck::Pending("content_unavailable"),None),
    }
}

fn model_structure(reader: &mut Metadata<'_, impl Read + Seek>) -> Parse<Option<Value>> {
    if !matches!(reader.u32()?, 2 | 3) {
        return Err(Failure::Unsupported);
    }
    let tensors = reader.u64()?;
    let fields = reader.u64()?;
    if tensors == 0 || fields == 0 {
        return Err(Failure::Structure);
    }
    if tensors > MAX_ENTRIES || fields > MAX_ENTRIES {
        return Err(Failure::Budget);
    }

    let mut architecture = false;
    let mut identity_fields = BTreeMap::<String, String>::new();
    let mut group_eligible = true;
    let mut file_type = None;
    let mut quantization_version = None;
    let mut base_model_count = None;
    let mut alignment = 32;
    let mut names = BTreeSet::new();
    for _ in 0..fields {
        let key = reader.text(256)?;
        let kind = reader.u32()?;
        if !names.insert(key.clone()) {
            return Err(Failure::Structure);
        }
        match key.as_str() {
            "general.architecture" if kind == 8 => {
                let value = reader.text(64)?;
                if !value
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                {
                    return Err(Failure::Structure);
                }
                architecture = true;
                identity_fields.insert(key, value);
            }
            "general.type" if kind == 8 => {
                if reader.text(32)? != "model" {
                    return Err(Failure::Unsupported);
                }
            }
            "general.alignment" if kind == 4 => {
                alignment = u64::from(reader.u32()?);
                if !alignment.is_power_of_two() || !(8..=4096).contains(&alignment) {
                    return Err(Failure::Unsupported);
                }
            }
            "general.architecture" | "general.type" | "general.alignment" => {
                return Err(Failure::Structure)
            }
            "general.file_type" | "general.quantization_version" | "general.base_model.count"
                if kind == 4 => {
                let n = reader.u32()?;
                match key.as_str() {
                    "general.file_type" => file_type = Some(n),
                    "general.quantization_version" => quantization_version = Some(n),
                    _ => base_model_count = Some(n),
                }
            }
            _ if identity_key(&key) && kind == 8 => {
                match reader.optional_text()? {
                    Some(v) => { identity_fields.insert(key, v); }
                    None => group_eligible = false,
                }
            }
            _ if key.starts_with("split.") || key.starts_with("general.base_model.")
                || identity_key(&key) => {
                // Shards, multiple/unknown base models and ambiguous typed
                // identity fields remain individual physical observations.
                group_eligible = false;
                reader.skip_value(kind)?;
            }
            _ => reader.skip_value(kind)?,
        }
    }
    if !architecture {
        return Err(Failure::Structure);
    }

    names.clear();
    let mut extents = Vec::new();
    let mut shapes = BTreeMap::new();
    for _ in 0..tensors {
        let tensor_name = reader.text(256)?;
        if !names.insert(tensor_name.clone()) {
            return Err(Failure::Structure);
        }
        let dimensions = reader.u32()?;
        if !(1..=4).contains(&dimensions) {
            return Err(Failure::Structure);
        }
        let first = reader.u64()?;
        let mut rows = 1u64;
        let mut shape = vec![first];
        for _ in 1..dimensions {
            let n = reader.u64()?;
            rows = rows.checked_mul(n).ok_or(Failure::Structure)?;
            shape.push(n);
        }
        // Descriptor names and dimensions only: no quantized tensor values.
        if group_eligible { shapes.insert(tensor_name, shape); }
        let (block, bytes) = tensor_type(reader.u32()?)?;
        let offset = reader.u64()?;
        if first == 0 || rows == 0 || first % block != 0 || offset % alignment != 0 {
            return Err(Failure::Structure);
        }
        let length = (first / block)
            .checked_mul(rows)
            .and_then(|n| n.checked_mul(bytes))
            .ok_or(Failure::Structure)?;
        extents.push((
            offset,
            offset.checked_add(length).ok_or(Failure::Structure)?,
        ));
    }

    extents.sort_unstable();
    let start = reader
        .cursor
        .checked_add(alignment - 1)
        .ok_or(Failure::Structure)?
        & !(alignment - 1);
    let capacity = reader.size.checked_sub(start).ok_or(Failure::Structure)?;
    let mut last_end = 0;
    for (offset, end) in extents {
        if offset < last_end || end > capacity {
            return Err(Failure::Structure);
        }
        last_end = end;
    }
    let identity = (|| {
        if !group_eligible || base_model_count != Some(1) { return None; }
        let ft = file_type?;
        let quantization = quantization_name(ft)?;
        let quantization_version = quantization_version?;
        let identity = json!({
            "policy":"gguf_quantization_identity_v1",
            "fields":identity_fields,
            "tensor_count":tensors,
            "shape_sha256":format!("{:x}",Sha256::digest(serde_json::to_vec(&shapes).ok()?)),
            "quantization_version":quantization_version,
            "file_type":ft,
            "quantization":quantization,
        });
        valid_identity(&identity).then_some(identity)
    })();
    Ok(identity)
}

// General metadata provides a declared model identity and provenance, not a
// content hash or proof of weight equality. See llama.cpp include/llama.h
// llama_ftype for file-type codes (not individual GGML tensor-type codes).
fn identity_key(key: &str) -> bool {
    matches!(key, "general.name" | "general.basename" | "general.size_label"
        | "general.repo_url" | "general.base_model.0.name"
        | "general.base_model.0.organization" | "general.base_model.0.repo_url"
        | "general.finetune" | "general.organization" | "general.version"
        | "general.source.repo_url" | "general.base_model.0.version")
}
fn quantization_name(n: u32) -> Option<&'static str> {
    Some(match n {
        2=>"Q4_0", 3=>"Q4_1", 7=>"Q8_0", 8=>"Q5_0", 9=>"Q5_1",
        10=>"Q2_K", 11=>"Q3_K_S", 12=>"Q3_K_M", 13=>"Q3_K_L",
        14=>"Q4_K_S", 15=>"Q4_K_M", 16=>"Q5_K_S", 17=>"Q5_K_M", 18=>"Q6_K",
        _=>return None,
    })
}

/// An additive evidence contract checked again when importing/reopening a report.
pub fn valid_identity(v: &Value) -> bool {
    let Some(fields) = v["fields"].as_object() else { return false };
    let required = ["general.architecture", "general.name", "general.basename",
        "general.size_label", "general.repo_url", "general.base_model.0.name",
        "general.base_model.0.repo_url"];
    v.as_object().is_some_and(|m| m.len() == 7)
        && v["policy"] == "gguf_quantization_identity_v1"
        && required.iter().all(|k| fields.contains_key(*k))
        && fields.iter().all(|(k,v)| (k == "general.architecture" || identity_key(k))
            && v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 512
                && !s.chars().any(char::is_control)))
        && ["general.repo_url", "general.base_model.0.repo_url"].iter().all(|k|
            fields[*k].as_str().is_some_and(|s| s.starts_with("https://") && s.len() > 8))
        && v["tensor_count"].as_u64().is_some_and(|n| n > 0 && n <= MAX_ENTRIES)
        && v["shape_sha256"].as_str().is_some_and(|s| s.len() == 64
            && s.bytes().all(|b| b.is_ascii_digit() || matches!(b,b'a'..=b'f')))
        && v["quantization_version"].as_u64().is_some_and(|n| n > 0 && n <= u32::MAX as u64)
        && v["file_type"].as_u64().and_then(|n| u32::try_from(n).ok())
            .and_then(quantization_name).is_some_and(|name| v["quantization"] == name)
}

/// Stable layout widths for common GGML scalar and quantized tensor types.
fn tensor_type(kind: u32) -> Parse<(u64, u64)> {
    match kind {
        0 => Ok((1, 4)),      // F32
        1 | 30 => Ok((1, 2)), // F16 / BF16
        2 => Ok((32, 18)),    // Q4_0
        3 => Ok((32, 20)),    // Q4_1
        6 => Ok((32, 22)),    // Q5_0
        7 => Ok((32, 24)),    // Q5_1
        8 => Ok((32, 34)),    // Q8_0
        10 => Ok((256, 84)),  // Q2_K
        11 => Ok((256, 110)), // Q3_K
        12 => Ok((256, 144)), // Q4_K
        13 => Ok((256, 176)), // Q5_K
        14 => Ok((256, 210)), // Q6_K
        15 => Ok((256, 292)), // Q8_K
        _ => Err(Failure::Unsupported),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod quantization_identity_tests {
    use super::*;
    use std::io::Cursor;

    fn text(out:&mut Vec<u8>,s:&str){out.extend((s.len() as u64).to_le_bytes());out.extend(s.as_bytes());}
    fn fixture(ft:u32, tensor_type:u32, extra:Option<(&str,&str)>, source:&str)->(Vec<u8>,u64){
        let strings=[("general.architecture","llama"),("general.type","model"),
            ("general.name","Example"),("general.basename","Example"),("general.size_label","1B"),
            ("general.repo_url","https://example.invalid/packer"),("general.base_model.0.name","Example"),
            ("general.base_model.0.repo_url",source)];
        let mut f=b"GGUF".to_vec();f.extend(3u32.to_le_bytes());f.extend(1u64.to_le_bytes());
        f.extend((strings.len() as u64+3+u64::from(extra.is_some())).to_le_bytes());
        for (k,v) in strings.into_iter().chain(extra){text(&mut f,k);f.extend(8u32.to_le_bytes());text(&mut f,v);}
        for (k,v) in [("general.file_type",ft),("general.base_model.count",1),("general.quantization_version",2)] {
            text(&mut f,k);f.extend(4u32.to_le_bytes());f.extend(v.to_le_bytes());
        }
        text(&mut f,"weight");f.extend(1u32.to_le_bytes());f.extend(256u64.to_le_bytes());
        f.extend(tensor_type.to_le_bytes());f.extend(0u64.to_le_bytes());
        let start=f.len().next_multiple_of(32) as u64;
        let (_,bytes)=super::tensor_type(tensor_type).unwrap();f.resize((start+bytes) as usize,0);
        (f,start)
    }
    struct HeaderOnly { file:Cursor<Vec<u8>>, stop:u64 }
    impl Read for HeaderOnly {fn read(&mut self,b:&mut [u8])->io::Result<usize>{
        assert!(self.file.position()+b.len() as u64<=self.stop,"tensor payload touched");
        self.file.read(b)
    }}
    impl Seek for HeaderOnly {fn seek(&mut self,s:SeekFrom)->io::Result<u64>{self.file.seek(s)}}
    fn evidence(ft:u32,tt:u32,extra:Option<(&str,&str)>,source:&str)->Option<Value>{
        let (f,stop)=fixture(ft,tt,extra,source);let size=f.len() as u64;
        let (status,identity)=check_with_identity(&mut HeaderOnly{file:Cursor::new(f),stop},size);
        assert!(matches!(status,FormatCheck::Verified(_)));
        identity
    }
    #[test]
    fn c3_evidence_same_descriptor_shape_distinct_known_quantization_without_weights(){
        let a=evidence(15,12,None,"https://example.invalid/base").unwrap();
        let b=evidence(17,13,None,"https://example.invalid/base").unwrap();
        assert_eq!(a["fields"],b["fields"]);assert_eq!(a["shape_sha256"],b["shape_sha256"]);
        assert_eq!(a["quantization"],"Q4_K_M");assert_eq!(b["quantization"],"Q5_K_M");
        let other=evidence(17,13,None,"https://example.invalid/other").unwrap();
        assert_ne!(a["fields"],other["fields"]);
    }
    #[test]
    fn c3_unknown_quantization_shard_or_invalid_metadata_remains_individual(){
        assert!(evidence(999,13,None,"https://example.invalid/base").is_none());
        assert!(evidence(17,13,Some(("split.count","2")),"https://example.invalid/base").is_none());
        assert!(evidence(17,13,Some(("general.finetune","")),"https://example.invalid/base").is_none());
        assert!(evidence(17,13,None,"not-source").is_none());
    }
}

//! Bounded GGUF model-container evidence. Tensor payloads are never read.
use crate::shallow_zip_format::FormatCheck;
use std::{
    collections::BTreeSet,
    io::{self, Read, Seek, SeekFrom},
};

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

pub(crate) fn check(file: &mut (impl Read + Seek), size: u64) -> FormatCheck {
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
        return FormatCheck::Rejected("non_gguf_signature");
    }
    match reader.take(initial) {
        Ok(prefix) if !b"GGUF".starts_with(prefix) => {
            return FormatCheck::Rejected("non_gguf_signature")
        }
        Ok(_) => {}
        Err(Failure::Io) => return FormatCheck::Pending("content_unavailable"),
        Err(_) => return FormatCheck::Pending("gguf_structure_unconfirmed"),
    }
    match model_structure(&mut reader) {
        Ok(()) => FormatCheck::Verified(reader.bytes),
        Err(Failure::Budget) => FormatCheck::Pending("gguf_metadata_budget"),
        Err(Failure::Unsupported) => FormatCheck::Pending("gguf_structure_unsupported"),
        Err(Failure::Structure) => FormatCheck::Pending("gguf_structure_unconfirmed"),
        Err(Failure::Io) => FormatCheck::Pending("content_unavailable"),
    }
}

fn model_structure(reader: &mut Metadata<'_, impl Read + Seek>) -> Parse<()> {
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
            _ => reader.skip_value(kind)?,
        }
    }
    if !architecture {
        return Err(Failure::Structure);
    }

    names.clear();
    let mut extents = Vec::new();
    for _ in 0..tensors {
        if !names.insert(reader.text(256)?) {
            return Err(Failure::Structure);
        }
        let dimensions = reader.u32()?;
        if !(1..=4).contains(&dimensions) {
            return Err(Failure::Structure);
        }
        let first = reader.u64()?;
        let mut rows = 1u64;
        for _ in 1..dimensions {
            rows = rows.checked_mul(reader.u64()?).ok_or(Failure::Structure)?;
        }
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
    Ok(())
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

//! Bounded, read-only Windows Installer database evidence.
mod read_cache;

use crate::shallow_zip_format::FormatCheck;
use read_cache::ReadCache;
use std::{
    cell::Cell,
    io::{self, Read, Seek, SeekFrom},
};

pub const MAX_BYTES_CHECKED: u64 = 256 * 1024;
const MAX_SEEKS: usize = 4096;
const MAGIC: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const INSTALLER_CLSID: u128 = 0x000c1084_0000_0000_c000_000000000046;

#[derive(Default)]
struct Meter {
    bytes: Cell<u64>,
    seeks: Cell<usize>,
    limited: Cell<bool>,
    unavailable: Cell<bool>,
}

struct Bounded<'a, F> {
    inner: &'a mut F,
    meter: &'a Meter,
}

impl<F: Read> Read for Bounded<'_, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let allowed = buf
            .len()
            .min((MAX_BYTES_CHECKED - self.meter.bytes.get()) as usize);
        if allowed == 0 {
            self.meter.limited.set(true);
            return Err(io::Error::other("MSI read budget"));
        }
        let n = self
            .inner
            .read(&mut buf[..allowed])
            .inspect_err(|_| self.meter.unavailable.set(true))?;
        self.meter.bytes.set(self.meter.bytes.get() + n as u64);
        Ok(n)
    }
}

impl<F: Seek> Seek for Bounded<'_, F> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        if self.meter.seeks.get() == MAX_SEEKS {
            self.meter.limited.set(true);
            return Err(io::Error::other("MSI seek budget"));
        }
        self.meter.seeks.set(self.meter.seeks.get() + 1);
        self.inner
            .seek(position)
            .inspect_err(|_| self.meter.unavailable.set(true))
    }
}

pub(crate) fn check(file: &mut (impl Read + Seek), size: u64) -> FormatCheck {
    let meter = Meter::default();
    let mut cached = ReadCache::new(file, &meter.bytes);
    check_with_meter(&mut cached, size, &meter)
}

fn check_with_meter(file: &mut (impl Read + Seek), size: u64, meter: &Meter) -> FormatCheck {
    match database(Bounded { inner: file, meter }, size, meter) {
        Ok(Some(true)) => FormatCheck::Verified(meter.bytes.get()),
        Ok(Some(false)) => FormatCheck::Rejected("non_msi_installer_database"),
        _ if meter.limited.get() => FormatCheck::Pending("msi_metadata_budget"),
        _ if meter.unavailable.get() => FormatCheck::Pending("content_unavailable"),
        _ => FormatCheck::Pending("msi_database_unconfirmed"),
    }
}

/// A definite non-CFB or a parsed non-installer class is a rejection. A plausible
/// CFB without all required database evidence is indeterminate.
fn database(mut file: impl Read + Seek, size: u64, meter: &Meter) -> io::Result<Option<bool>> {
    let mut header = [0; 68];
    let length = size.min(8) as usize;
    file.read_exact(&mut header[..length])?;
    if length == 0 || !MAGIC.starts_with(&header[..length]) {
        return Ok(Some(false));
    }
    if size < 512 {
        return Ok(None);
    }
    file.read_exact(&mut header[8..])?;
    let sector_shift = integer(&header[30..32]).expect("fixed header field");
    if !matches!(sector_shift, 9 | 12) {
        return Ok(None);
    }
    // The CFB reader allocates a contiguous MiniFAT buffer after validating
    // the declared length against the chain. Bound it before opening storage.
    let mini_fat_sectors =
        u32::from_le_bytes(header[64..68].try_into().expect("fixed header field"));
    if u64::from(mini_fat_sectors) << sector_shift > MAX_BYTES_CHECKED {
        meter.limited.set(true);
        return Ok(None);
    }
    let mut storage = cfb::CompoundFile::open_strict(file)?;
    if storage.root_entry().clsid().as_u128() != INSTALLER_CLSID {
        return Ok(Some(false));
    }

    let pool_bytes = metadata(&mut storage, "_StringPool", 32 * 1024, meter)?;
    let data = metadata(&mut storage, "_StringData", 128 * 1024, meter)?;
    let tables = metadata(&mut storage, "_Tables", 16 * 1024, meter)?;
    let columns = metadata(&mut storage, "_Columns", 32 * 1024, meter)?;
    let property = metadata(&mut storage, "Property", 16 * 1024, meter)?;
    Ok(verify_tables(&pool_bytes, &data, &tables, &columns, &property).then_some(true))
}

fn metadata(
    storage: &mut cfb::CompoundFile<impl Read + Seek>,
    table: &str,
    cap: u64,
    meter: &Meter,
) -> io::Result<Vec<u8>> {
    let mut stream = storage.open_stream(table_name(table))?;
    if stream.len() > cap {
        meter.limited.set(true);
        return Err(io::Error::other("MSI metadata table size"));
    }
    if stream.len() == 0 {
        return Err(io::Error::other("empty MSI metadata table"));
    }
    let mut bytes = vec![0; stream.len() as usize];
    stream.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn table_name(table: &str) -> String {
    let alphabet = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
    let mut encoded = String::from('\u{4840}');
    for pair in table.as_bytes().chunks(2) {
        let index = |byte| {
            alphabet
                .iter()
                .position(|c| *c == byte)
                .expect("fixed table name") as u32
        };
        let code = if pair.len() == 2 {
            0x3800 + index(pair[0]) + 64 * index(pair[1])
        } else {
            0x4800 + index(pair[0])
        };
        encoded.push(char::from_u32(code).expect("MSI table character"));
    }
    encoded
}

struct Strings<'a> {
    width: usize,
    values: Vec<&'a [u8]>,
}

fn integer(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [a, b] => Some(usize::from(*a) | (usize::from(*b) << 8)),
        [a, b, c] => Some(usize::from(*a) | (usize::from(*b) << 8) | (usize::from(*c) << 16)),
        _ => None,
    }
}

impl<'a> Strings<'a> {
    fn decode(pool: &[u8], mut data: &'a [u8]) -> Option<Self> {
        let width = if pool.get(3)? & 0x80 == 0 { 2 } else { 3 };
        let mut records = pool.get(4..)?.chunks_exact(4);
        if !records.remainder().is_empty() {
            return None;
        }
        let mut values = Vec::new();
        while let Some(entry) = records.next() {
            let mut size = integer(&entry[..2])?;
            if size == 0 && integer(&entry[2..])? != 0 {
                size = u32::from_le_bytes(records.next()?.try_into().ok()?) as usize;
            }
            let (value, rest) = data.split_at_checked(size)?;
            values.push(value);
            data = rest;
        }
        data.is_empty().then_some(Self { width, values })
    }

    fn get(&self, reference: &[u8]) -> Option<&'a [u8]> {
        let index = integer(reference)?.checked_sub(1)?;
        self.values
            .get(index)
            .copied()
            .filter(|value| !value.is_empty())
    }
}

fn verify_tables(pool: &[u8], data: &[u8], tables: &[u8], columns: &[u8], property: &[u8]) -> bool {
    let Some(strings) = Strings::decode(pool, data) else {
        return false;
    };
    let width = strings.width;
    if tables.len() % width != 0
        || columns.len() % (2 * width + 4) != 0
        || property.len() % (2 * width) != 0
    {
        return false;
    }
    if tables
        .chunks_exact(width)
        .filter(|reference| strings.get(reference) == Some(b"Property"))
        .count()
        != 1
    {
        return false;
    }

    // MSI tables are column-major. Bind the two Property columns to their
    // definitions before interpreting any product metadata string references.
    let count = columns.len() / (2 * width + 4);
    let (table, rest) = columns.split_at(count * width);
    let (ordinal, rest) = rest.split_at(count * 2);
    let (name, kind) = rest.split_at(count * width);
    let mut schema = [false; 2];
    for (i, table_ref) in table.chunks_exact(width).enumerate() {
        if strings.get(table_ref) != Some(b"Property") {
            continue;
        }
        let slot = match integer(&ordinal[2 * i..2 * i + 2]) {
            Some(0x8001) => 0,
            Some(0x8002) => 1,
            _ => return false,
        };
        let expected: &[u8] = if slot == 0 { b"Property" } else { b"Value" };
        if schema[slot]
            || strings.get(&name[width * i..width * i + width]) != Some(expected)
            || integer(&kind[2 * i..2 * i + 2])
                .is_none_or(|bits| bits & 0x8800 != 0x8800 || (bits & 0x2000 != 0) != (slot == 0))
        {
            return false;
        }
        schema[slot] = true;
    }
    if schema != [true, true] {
        return false;
    }
    let (keys, values) = property.split_at(property.len() / 2);
    let mut found = [false; 3];
    for (key, value) in keys.chunks_exact(width).zip(values.chunks_exact(width)) {
        let Some(key) = strings.get(key) else {
            return false;
        };
        let slot = match key {
            b"ProductCode" => 0,
            b"ProductName" => 1,
            b"ProductVersion" => 2,
            _ => continue,
        };
        if found[slot] || strings.get(value).is_none_or(|v| !valid_property(slot, v)) {
            return false;
        }
        found[slot] = true;
    }
    found == [true; 3]
}

fn valid_property(slot: usize, value: &[u8]) -> bool {
    match slot {
        0 => {
            value.len() == 38
                && value[0] == b'{'
                && value[37] == b'}'
                && value[1..37].iter().enumerate().all(|(i, c)| {
                    if [8, 13, 18, 23].contains(&i) {
                        *c == b'-'
                    } else {
                        c.is_ascii_hexdigit()
                    }
                })
        }
        1 => {
            value.len() <= 512
                && value.iter().any(|c| !c.is_ascii_whitespace())
                && value.iter().all(|c| !c.is_ascii_control())
        }
        _ => {
            value.len() <= 40
                && (2..=4).contains(&value.split(|c| *c == b'.').count())
                && value
                    .split(|c| *c == b'.')
                    .all(|p| !p.is_empty() && p.iter().all(u8::is_ascii_digit))
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod read_cache_tests;

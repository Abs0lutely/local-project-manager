use super::*;
use std::io::{Cursor, Write};

const FIXTURE: &[u8] = include_bytes!("fixture/basic.msi");

struct Counted {
    cursor: Cursor<Vec<u8>>,
    reads: usize,
    seeks: usize,
    bytes: u64,
    reject_large_read_at: Option<u64>,
}

impl Counted {
    fn new(bytes: &[u8]) -> Self {
        Self {
            cursor: Cursor::new(bytes.to_vec()),
            reads: 0,
            seeks: 0,
            bytes: 0,
            reject_large_read_at: None,
        }
    }
}

impl Read for Counted {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.reject_large_read_at == Some(self.cursor.position()) && output.len() > 4 {
            return Err(io::Error::other("fixture only permits a four-byte read"));
        }
        let bytes = self.cursor.read(output)?;
        self.bytes += bytes as u64;
        Ok(bytes)
    }
}

impl Seek for Counted {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.seeks += 1;
        self.cursor.seek(position)
    }
}

fn evidence(result: FormatCheck) -> (&'static str, u64, &'static str) {
    match result {
        FormatCheck::Verified(bytes) => ("verified", bytes, ""),
        FormatCheck::Pending(reason) => ("pending", 0, reason),
        FormatCheck::Rejected(reason) => ("rejected", 0, reason),
    }
}

#[test]
fn msi_cache_preserves_evidence_and_both_logical_budgets() {
    let mut enlarged = cfb::CompoundFile::open(Cursor::new(FIXTURE.to_vec())).unwrap();
    enlarged
        .create_stream("InertFixtureStorage")
        .unwrap()
        .write_all(&vec![0; 1024 * 1024])
        .unwrap();
    let enlarged = enlarged.into_inner().into_inner();

    for bytes in [FIXTURE, enlarged.as_slice(), &FIXTURE[..440], b"not MSI"] {
        let size = bytes.len() as u64;
        let mut original = Counted::new(bytes);
        let before = Meter::default();
        let expected = evidence(check_with_meter(&mut original, size, &before));

        let mut input = Counted::new(bytes);
        let after = Meter::default();
        let actual = {
            let mut cache = ReadCache::new(&mut input, &after.bytes);
            evidence(check_with_meter(&mut cache, size, &after))
        };
        assert_eq!(actual, expected);
        assert_eq!(after.bytes.get(), before.bytes.get());
        assert_eq!(after.seeks.get(), before.seeks.get());
        assert_eq!(after.limited.get(), before.limited.get());
        assert_eq!(after.unavailable.get(), before.unavailable.get());
        assert!(input.bytes <= original.bytes);
        assert!(input.seeks <= original.seeks);
        if actual.0 == "verified" {
            assert!(input.reads < original.reads / 4);
        }
    }
}

#[test]
fn msi_cache_charges_the_original_caps_even_on_a_cache_hit() {
    let meter = Meter::default();
    let mut data = Counted::new(FIXTURE);
    let mut cache = ReadCache::new(&mut data, &meter.bytes);
    let mut reader = Bounded {
        inner: &mut cache,
        meter: &meter,
    };
    let mut header = [0; 8];
    reader.read_exact(&mut header).unwrap();
    meter.seeks.set(MAX_SEEKS - 1);
    reader.seek(SeekFrom::Start(0)).unwrap();
    meter.bytes.set(MAX_BYTES_CHECKED - 3);
    assert_eq!(reader.read(&mut header).unwrap(), 3);
    assert!(reader.read(&mut header).is_err());
    assert!(reader.seek(SeekFrom::Start(0)).is_err());
    assert_eq!(meter.bytes.get(), MAX_BYTES_CHECKED);
    assert_eq!(meter.seeks.get(), MAX_SEEKS);
    assert_eq!(data.bytes, 8);
    assert_eq!(data.seeks, 0);
}

#[test]
fn msi_cache_retries_a_failed_speculative_read_at_the_exact_size() {
    let meter = Meter::default();
    let mut file = Counted::new(FIXTURE);
    file.reject_large_read_at = Some(16);
    let mut cache = ReadCache::new(&mut file, &meter.bytes);
    let mut reader = Bounded {
        inner: &mut cache,
        meter: &meter,
    };
    let mut header = [0; 16];
    reader.read_exact(&mut header).unwrap();
    reader.seek(SeekFrom::Start(0)).unwrap();
    reader.read_exact(&mut header).unwrap();
    let mut exact = [0; 4];
    reader.read_exact(&mut exact).unwrap();
    assert_eq!(exact, FIXTURE[16..20]);
    assert_eq!(meter.bytes.get(), 36);
    assert!(!meter.unavailable.get());
    assert_eq!(file.reads, 3);
    assert_eq!(file.bytes, 20);
}

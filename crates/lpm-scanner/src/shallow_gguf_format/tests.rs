use super::*;
use std::io::Cursor;

const FIXTURE: &[u8] = include_bytes!("fixture/basic.gguf");

struct MetadataOnly<'a> {
    inner: Cursor<&'a [u8]>,
    payload: u64,
}

impl Read for MetadataOnly<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        assert!(
            self.inner.position() + out.len() as u64 <= self.payload,
            "tensor data read"
        );
        self.inner.read(out)
    }
}

impl Seek for MetadataOnly<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.inner.seek(position)
    }
}

fn check_without_payload(bytes: &[u8]) -> FormatCheck {
    let size = bytes.len() as u64;
    let mut file = MetadataOnly {
        inner: Cursor::new(bytes),
        payload: size - 64,
    };
    check(&mut file, size)
}

fn inspect(bytes: &[u8]) -> FormatCheck {
    check(&mut Cursor::new(bytes), bytes.len() as u64)
}

#[test]
fn s2a_independent_gguf_v3_and_v2_headers_leave_tensor_data_unread() {
    assert!(
        matches!(check_without_payload(FIXTURE), FormatCheck::Verified(n) if n < FIXTURE.len() as u64)
    );
    let mut v2 = FIXTURE.to_vec();
    v2[4..8].copy_from_slice(&2u32.to_le_bytes());
    assert!(matches!(
        check_without_payload(&v2),
        FormatCheck::Verified(_)
    ));
}

#[test]
fn s2a_magic_is_not_enough_and_unreadable_bounds_stay_pending() {
    assert!(matches!(inspect(b"renamed file"), FormatCheck::Rejected(_)));
    assert!(matches!(
        inspect(b"GGUF"),
        FormatCheck::Pending("gguf_structure_unconfirmed")
    ));
    assert!(matches!(
        inspect(&FIXTURE[..FIXTURE.len() - 1]),
        FormatCheck::Pending("gguf_structure_unconfirmed")
    ));

    let mut unsupported = FIXTURE.to_vec();
    unsupported[4..8].copy_from_slice(&3u32.to_be_bytes());
    assert!(matches!(
        inspect(&unsupported),
        FormatCheck::Pending("gguf_structure_unsupported")
    ));
    let mut budget = FIXTURE.to_vec();
    budget[16..24].copy_from_slice(&(MAX_ENTRIES + 1).to_le_bytes());
    assert!(matches!(
        inspect(&budget),
        FormatCheck::Pending("gguf_metadata_budget")
    ));
    let mut adapter = FIXTURE.to_vec();
    let offset = adapter
        .windows(5)
        .position(|part| part == b"model")
        .unwrap();
    adapter[offset..offset + 5].copy_from_slice(b"adapt");
    assert!(matches!(
        inspect(&adapter),
        FormatCheck::Pending("gguf_structure_unsupported")
    ));
}

#[test]
fn s2a_tokenizer_array_uses_bounded_reads_without_touching_tensor_payload() {
    fn string(file: &mut Vec<u8>, value: &[u8]) {
        file.extend((value.len() as u64).to_le_bytes());
        file.extend(value);
    }
    fn tensor_with_arrays(arrays: &[(&[u8], u64, usize)]) -> Vec<u8> {
        let mut file = Vec::new();
        file.extend(b"GGUF");
        file.extend(3u32.to_le_bytes());
        file.extend(1u64.to_le_bytes());
        file.extend((1u64 + arrays.len() as u64).to_le_bytes());
        string(&mut file, b"general.architecture");
        file.extend(8u32.to_le_bytes());
        string(&mut file, b"llama");
        for (name, tokens, token_bytes) in arrays {
            string(&mut file, name);
            file.extend(9u32.to_le_bytes());
            file.extend(8u32.to_le_bytes());
            file.extend(tokens.to_le_bytes());
            let val = vec![b't'; *token_bytes];
            for _ in 0..*tokens {
                string(&mut file, &val);
            }
        }
        string(&mut file, b"weight");
        file.extend(1u32.to_le_bytes());
        file.extend(16u64.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        file.extend(0u64.to_le_bytes());
        file.resize(file.len().next_multiple_of(32) + 64, 0);
        file
    }

    assert!(matches!(
        check_without_payload(&tensor_with_arrays(&[(b"tokenizer.ggml.tokens", 1_000, 100)])),
        FormatCheck::Verified(_)
    ));
    assert!(matches!(
        check_without_payload(&tensor_with_arrays(&[(b"tokenizer.ggml.tokens", 51_000, 100)])),
        FormatCheck::Verified(n) if n > 4 * 1024 * 1024 && n <= MAX_BYTES_CHECKED
    ));
    // A real Qwen-family GGUF may have roughly 248k tokens and 247k merges.
    // Mock strings only: their contents are not needed for structural evidence.
    let dual = tensor_with_arrays(&[
        (b"tokenizer.ggml.tokens", 248_320, 12),
        (b"tokenizer.ggml.merges", 247_587, 12),
    ]);
    assert!(matches!(
        check_without_payload(&dual),
        FormatCheck::Verified(n) if n > 4 * 1024 * 1024 && n <= MAX_BYTES_CHECKED
    ));
    // A larger single string array exceeds the 16 MiB read budget even though
    // it stays below the count limit; still no tensor payload is read.
    assert!(matches!(
        check_without_payload(&tensor_with_arrays(&[(b"tokenizer.ggml.tokens", 180_000, 100)])),
        FormatCheck::Pending("gguf_metadata_budget")
    ));
    // A declared oversized array fails the independent string-count bound.
    let mut over_count = tensor_with_arrays(&[(b"tokenizer.ggml.tokens", 1, 12)]);
    let key = b"tokenizer.ggml.tokens";
    let key_start = over_count.windows(key.len()).position(|w| w == key).unwrap();
    let count_offset = key_start + key.len() + 8;
    over_count[count_offset..count_offset + 8].copy_from_slice(&(MAX_STRINGS + 1).to_le_bytes());
    assert!(matches!(check_without_payload(&over_count), FormatCheck::Pending("gguf_metadata_budget")));
}

use super::*;
use std::io::Cursor;

fn file(header: &str, payload_size: usize) -> Vec<u8> {
    let mut out = (header.len() as u64).to_le_bytes().to_vec();
    out.extend(header.as_bytes());
    out.resize(out.len() + payload_size, 0x7f);
    out
}
struct MetadataOnly<'a> { f: Cursor<&'a [u8]>, header_end: u64 }
impl Read for MetadataOnly<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        assert!(self.f.position() + out.len() as u64 <= self.header_end, "tensor payload read");
        self.f.read(out)
    }
}
impl Seek for MetadataOnly<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> { self.f.seek(pos) }
}
fn inspect(bytes: &[u8]) -> FormatCheck {
    check(&mut Cursor::new(bytes), bytes.len() as u64)
}
fn no_payload(bytes: &[u8], header_end: u64) -> FormatCheck {
    check(&mut MetadataOnly { f: Cursor::new(bytes), header_end }, bytes.len() as u64)
}
#[test]
fn s2b_safetensors_valid_scalar_zero_shape_metadata_and_unsorted_offsets() {
    let header = r#"{"later":{"dtype":"BF16","shape":[2],"data_offsets":[4,8]},"__metadata__":{"format":"pt"},"empty":{"dtype":"F32","shape":[0,17],"data_offsets":[4,4]},"scalar":{"dtype":"F32","shape":[],"data_offsets":[0,4]}}   "#;
    let bytes = file(header, 8);
    assert!(matches!(no_payload(&bytes, 8+header.len() as u64), FormatCheck::Verified(n) if n==8+header.len() as u64));
    let empty_tensor = r#"{"empty":{"dtype":"F16","shape":[0,18446744073709551615],"data_offsets":[0,0]}}"#;
    assert!(matches!(no_payload(&file(empty_tensor,0),8+empty_tensor.len() as u64), FormatCheck::Verified(_)));
}
#[test]
fn s2b_safetensors_rejects_renames_json_duplicate_keys_bad_sizes_and_tensor_gaps() {
    assert!(matches!(inspect(b"plain text not a safetensors header"), FormatCheck::Rejected(_)));
    let invalid = [
        (r#"{"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]},"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#, 1),
        (r#"{"__metadata__":{"a":"b","a":"c"},"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#, 1),
        (r#"{"x":{"dtype":"U8","dtype":"F32","shape":[1],"data_offsets":[0,1]}}"#,1),
        (r#"{"__metadata__":{"format":3},"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#,1),
        (r#"{"x":{"dtype":"F32","shape":[18446744073709551615,2],"data_offsets":[0,4]}}"#,4),
        (r#"{"x":{"dtype":"F32","shape":[2],"data_offsets":[0,4]}}"#,4),
        (r#"{"x":{"dtype":"U8","shape":[-1],"data_offsets":[0,1]}}"#,1),
        (r#"{"x":{"dtype":"U8","shape":[1.0],"data_offsets":[0,1]}}"#,1),
        (r#"{"x":{"dtype":"U8","shape":[1],"data_offsets":[1,2]}}"#,2),
        (r#"{"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#,2),
        (r#"{"x":{"dtype":"U8","shape":[2],"data_offsets":[0,2]},"y":{"dtype":"U8","shape":[1],"data_offsets":[1,2]}}"#,2),
        (r#"{"x":{"dtype":"U8","shape":[2],"data_offsets":[0,2]}}"#,1),
        (r#"{"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}} "{}""#,1),
        ("{\"x\":{\"dtype\":\"U8\",\"shape\":[1],\"data_offsets\":[0,1]}}\n",1),
        ("{",0),
    ];
    for (header,size) in invalid {
        assert!(matches!(no_payload(&file(header,size),8+header.len() as u64), FormatCheck::Rejected(_)), "{header}");
    }
}
#[test]
fn s2b_safetensors_bounded_pending_unsupported_truncated_and_metadata_only() {
    let h = r#"{"x":{"dtype":"F4","shape":[2],"data_offsets":[0,1]}}"#;
    assert!(matches!(no_payload(&file(h,1),8+h.len() as u64), FormatCheck::Pending("safetensors_structure_unsupported")));
    let meta = r#"{"__metadata__":{"format":"pt"}}"#;
    assert!(matches!(no_payload(&file(meta,0),8+meta.len() as u64), FormatCheck::Pending("safetensors_structure_unconfirmed")));
    let mut truncated = file(r#"{"x":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#,1);
    truncated.truncate(12);
    assert!(matches!(inspect(&truncated), FormatCheck::Pending("safetensors_structure_unconfirmed")));
    let header = format!(r#"{{"__metadata__":{{"x":"{}"}}}}"#,"a".repeat(MAX_HEADER_BYTES as usize));
    let bytes=file(&header,0);
    assert!(matches!(no_payload(&bytes,9), FormatCheck::Pending("safetensors_metadata_budget")));
}

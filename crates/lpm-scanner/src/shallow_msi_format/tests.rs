use super::*;
use std::io::{Cursor, Write};

const FIXTURE: &[u8] = include_bytes!("fixture/basic.msi");

fn inspect(bytes: &[u8]) -> FormatCheck {
    check(&mut Cursor::new(bytes), bytes.len() as u64)
}

#[test]
fn s1b_independent_wixl_package_and_storage_lookalikes() {
    assert!(matches!(inspect(FIXTURE), FormatCheck::Verified(bytes) if bytes <= MAX_BYTES_CHECKED));
    assert!(matches!(
        inspect(b"MZ executable"),
        FormatCheck::Rejected(_)
    ));
    assert!(matches!(
        inspect(&FIXTURE[..440]),
        FormatCheck::Pending("msi_database_unconfirmed")
    ));

    let mut office = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    office
        .create_stream("/WordDocument")
        .unwrap()
        .write_all(b"fixture")
        .unwrap();
    let office = office.into_inner().into_inner();
    assert!(matches!(inspect(&office), FormatCheck::Rejected(_)));

    let mut missing_tables = cfb::CompoundFile::open(Cursor::new(FIXTURE.to_vec())).unwrap();
    missing_tables
        .remove_stream(table_name("_Columns"))
        .unwrap();
    let missing_tables = missing_tables.into_inner().into_inner();
    assert!(matches!(
        inspect(&missing_tables),
        FormatCheck::Pending("msi_database_unconfirmed")
    ));
}

#[test]
fn s1b_conflicting_properties_and_oversized_metadata_are_pending() {
    let mut invalid = cfb::CompoundFile::open(Cursor::new(FIXTURE.to_vec())).unwrap();
    let mut string_data = Vec::new();
    invalid
        .open_stream(table_name("_StringData"))
        .unwrap()
        .read_to_end(&mut string_data)
        .unwrap();
    let original = b"{11111111-2222-4333-8444-555555555555}";
    let index = string_data
        .windows(original.len())
        .position(|part| part == original)
        .unwrap();
    string_data[index + 1] = b'Z';
    invalid
        .create_stream(table_name("_StringData"))
        .unwrap()
        .write_all(&string_data)
        .unwrap();
    assert!(matches!(
        inspect(&invalid.into_inner().into_inner()),
        FormatCheck::Pending("msi_database_unconfirmed")
    ));

    let mut large = cfb::CompoundFile::open(Cursor::new(FIXTURE.to_vec())).unwrap();
    large
        .create_stream(table_name("Property"))
        .unwrap()
        .write_all(&vec![0; 16 * 1024 + 1])
        .unwrap();
    assert!(matches!(
        inspect(&large.into_inner().into_inner()),
        FormatCheck::Pending("msi_metadata_budget")
    ));
}

#[test]
fn s1b_oversized_allocation_table_stays_pending_before_open() {
    let mut data = FIXTURE.to_vec();
    let sectors = 4096u32;
    data[64..68].copy_from_slice(&sectors.to_le_bytes());
    assert!(matches!(
        inspect(&data),
        FormatCheck::Pending("msi_metadata_budget")
    ));
}

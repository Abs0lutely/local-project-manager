use super::*;

const GUID: &str = "{ABCDEFAB-CDEF-ABCD-EFAB-CDEFABCDEFAB}";

struct Case {
    key: &'static str,
    flag: Result<Option<RawValue>, u32>,
    override_field: Option<(Field, Result<Option<RawValue>, u32>)>,
}

struct Fixture {
    keys: Vec<Case>,
    slots: Vec<(RegistryHive, RegistryView)>,
    fields: Vec<Field>,
}

impl RegistryProvider for Fixture {
    type View = ();
    type Key = usize;

    fn open_view(&mut self, hive: RegistryHive, view: RegistryView) -> Result<(), u32> {
        self.slots.push((hive, view));
        Ok(())
    }

    fn next_key(&mut self, _: &(), index: u32) -> Result<Option<Vec<u16>>, u32> {
        Ok(self
            .keys
            .get(index as usize)
            .map(|case| case.key.encode_utf16().collect()))
    }

    fn open_key(&mut self, _: &(), name: &[u16]) -> Result<usize, u32> {
        self.keys
            .iter()
            .position(|case| case.key.encode_utf16().eq(name.iter().copied()))
            .ok_or(FILE_NOT_FOUND)
    }

    fn value(&mut self, key: &usize, field: Field) -> Result<Option<RawValue>, u32> {
        self.fields.push(field);
        let case = &self.keys[*key];
        if let Some((_, value)) = case
            .override_field
            .as_ref()
            .filter(|(expected, _)| *expected == field)
        {
            return value.clone();
        }
        Ok(match field {
            Field::WindowsInstaller => return case.flag.clone(),
            Field::InstallLocation => Some(sz(r"C:\Synthetic")),
            Field::DisplayName => Some(sz("Synthetic tool")),
            Field::Publisher => Some(sz("Example publisher")),
            Field::DisplayVersion => Some(sz("1.2")),
            _ => None,
        })
    }
}

fn sz(text: &str) -> RawValue {
    RawValue {
        kind: REG_SZ_KIND,
        bytes: text
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect(),
    }
}

fn dword(value: u32) -> Option<RawValue> {
    Some(RawValue {
        kind: REG_DWORD_KIND,
        bytes: value.to_le_bytes().to_vec(),
    })
}

fn observe(case: Case) -> InstallationSnapshot {
    let mut fixture = Fixture {
        keys: vec![case],
        slots: Vec::new(),
        fields: Vec::new(),
    };
    let result = collect_installations(&mut fixture, 8);
    assert_eq!(fixture.slots.len(), 4);
    assert!(fixture.fields.chunks_exact(8).all(|chunk| {
        chunk.len() == 8 && chunk.iter().collect::<std::collections::HashSet<_>>().len() == 8
    }));
    result
}

#[test]
fn valid_traditional_slots_normalize_ascii_without_changing_legacy_guid_digests() {
    for flag in [None, dword(0)] {
        let names = ["Tool-Zulu_is1", "tool-zULU_IS1"];
        let observed = names.map(|key| {
            observe(Case {
                key,
                flag: Ok(flag.clone()),
                override_field: None,
            })
        });
        assert!(observed
            .iter()
            .all(|snap| snap.complete && snap.field_errors == 0));
        assert_eq!(
            observed[0].traditional_digests,
            observed[1].traditional_digests
        );
        assert_eq!(observed[0].traditional_digests.len(), 4);
        assert_eq!(
            observed[0].counts["eligible_traditional_uninstall_registration"],
            4
        );
        assert!(observed[0].observations.iter().all(|entry| entry
            .product
            .as_ref()
            .is_some_and(|p| observed[0].traditional_digests.contains(&p.key_digest))));
    }
    let msi = observe(Case {
        key: GUID,
        flag: Ok(dword(1)),
        override_field: None,
    });
    assert!(msi.traditional_digests.is_empty());
    assert_eq!(msi.counts["eligible_msi_guid"], 4);
    let mut old = Sha256::new();
    old.update(b"Pandian Uninstall subkey v1\0");
    old.update([0, 32]);
    for word in GUID.encode_utf16() {
        old.update(
            if (65..=70).contains(&word) {
                word + 32
            } else {
                word
            }
            .to_le_bytes(),
        );
    }
    assert_eq!(
        msi.observations[0].product.as_ref().unwrap().key_digest,
        format!("{:x}", old.finalize())
    );
}

#[test]
fn invalid_keys_flags_fields_and_exclusions_retain_only_allowed_conflict_hints() {
    for (key, flag, reason) in [
        ("Tool", Ok(dword(1)), "unverified_main_registration"),
        (GUID, Ok(None), "unverified_main_registration"),
        (GUID, Ok(dword(0)), "unverified_main_registration"),
        (
            "abcdefab-cdef-abcd-efab-cdefabcdefab",
            Ok(None),
            "unverified_main_registration",
        ),
        ("工具", Ok(None), "unverified_main_registration"),
        ("Bad/Name", Ok(None), "unverified_main_registration"),
        ("Bad\tName", Ok(None), "unverified_main_registration"),
        ("  ", Ok(None), "unverified_main_registration"),
        ("Tool", Err(5), "registration_read_error"),
        ("Tool", Ok(dword(2)), "registration_read_error"),
        ("Tool", Ok(Some(sz("0"))), "registration_read_error"),
    ] {
        let observed = observe(Case {
            key,
            flag,
            override_field: None,
        });
        assert!(observed.traditional_digests.is_empty(), "{key}");
        assert_eq!(observed.counts[reason], 4, "{key}");
        assert_eq!(observed.observations.len(), 4);
        assert!(observed
            .observations
            .iter()
            .all(|entry| entry.product.is_none()));
    }
    for (field, value, reason, positions) in [
        (Field::InstallLocation, Ok(None), "position_missing", 0),
        (
            Field::InstallLocation,
            Ok(Some(RawValue {
                kind: REG_EXPAND_SZ_KIND,
                ..sz(r"C:\Example")
            })),
            "registration_read_error",
            0,
        ),
        (Field::Publisher, Err(5), "registration_read_error", 4),
        (
            Field::DisplayVersion,
            Ok(None),
            "unverified_main_registration",
            4,
        ),
        (
            Field::SystemComponent,
            Ok(dword(1)),
            "component_or_update",
            4,
        ),
        (
            Field::ParentKeyName,
            Ok(Some(sz("Synthetic parent"))),
            "component_or_update",
            4,
        ),
        (
            Field::ReleaseType,
            Ok(Some(sz("Update"))),
            "component_or_update",
            4,
        ),
        (
            Field::DisplayName,
            Ok(Some(sz("Synthetic Desktop Runtime"))),
            "component_or_update",
            4,
        ),
    ] {
        let observed = observe(Case {
            key: "Normal software",
            flag: Ok(None),
            override_field: Some((field, value)),
        });
        assert!(observed.complete);
        assert_eq!(observed.counts[reason], 4);
        assert_eq!(observed.observations.len(), positions);
        assert!(observed
            .observations
            .iter()
            .all(|entry| entry.product.is_none()));
    }
    for name in ["", ".", "..", "child\\nested", "embedded\0null"] {
        assert!(!traditional_key(&name.encode_utf16().collect::<Vec<_>>()));
    }
    assert!(!traditional_key(&vec![u16::from(b'A'); 256]));
}

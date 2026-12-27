use super::*;

#[derive(Default)]
struct Fixture {
    opened: Vec<(RegistryHive, RegistryView)>,
    queried: Vec<Field>,
    reverse: bool,
    malformed: bool,
    broken_field: Option<Field>,
}

impl RegistryProvider for Fixture {
    type View = (RegistryHive, RegistryView);
    type Key = Vec<u16>;
    fn open_view(&mut self, hive: RegistryHive, view: RegistryView) -> Result<Self::View, u32> {
        self.opened.push((hive, view));
        if self.malformed && view == RegistryView::Wow32 {
            return Err(5);
        }
        Ok((hive, view))
    }
    fn next_key(&mut self, _: &Self::View, index: u32) -> Result<Option<Vec<u16>>, u32> {
        let keys = [
            "{11111111-2222-3333-4444-555555555555}",
            "{11111111-2222-3333-4444-666666666666}",
        ];
        Ok(keys.get(index as usize).map(|_| {
            keys[if self.reverse {
                1 - index as usize
            } else {
                index as usize
            }]
            .encode_utf16()
            .collect()
        }))
    }
    fn open_key(&mut self, _: &Self::View, name: &[u16]) -> Result<Self::Key, u32> {
        Ok(name.to_vec())
    }
    fn value(&mut self, key: &Self::Key, field: Field) -> Result<Option<RawValue>, u32> {
        self.queried.push(field);
        if self.broken_field == Some(field) && key[36] == u16::from(b'6') {
            return Err(5);
        }
        let text = |s: &str| RawValue {
            kind: REG_SZ_KIND,
            bytes: s
                .encode_utf16()
                .chain(Some(0))
                .flat_map(u16::to_le_bytes)
                .collect(),
        };
        Ok(match field {
            Field::InstallLocation => Some(text(r"C:\Example")),
            Field::DisplayName if self.malformed => Some(text("Example Runtime")),
            Field::DisplayName => Some(text("Example")),
            Field::Publisher => Some(text("Publisher")),
            Field::DisplayVersion => Some(text("1.1")),
            Field::WindowsInstaller => Some(RawValue {
                kind: REG_DWORD_KIND,
                bytes: vec![1, 0, 0, 0],
            }),
            _ => None,
        })
    }
}

#[test]
fn actual_four_slot_intake_has_stable_nonordinal_digests_and_fixed_fields() {
    let mut fixture = Fixture::default();
    let a = collect_installations(&mut fixture, 4);
    assert_eq!(fixture.opened.len(), 4);
    assert_eq!(a.counts["views_attempted"], 4);
    assert_eq!(a.counts["views_opened"], 4);
    assert_eq!(a.counts["eligible_metadata"], 8);
    assert!(a.complete);
    assert_eq!(fixture.queried.len(), 8 * 8);
    let mut alternate = Fixture {
        reverse: true,
        ..Default::default()
    };
    let b = collect_installations(&mut alternate, 4);
    let keys = |s: InstallationSnapshot| {
        s.observations
            .into_iter()
            .map(|o| o.product.unwrap().key_digest)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let a = keys(a);
    assert_eq!(a.len(), 8);
    assert_eq!(keys(b), a);
    assert!(a.iter().all(|k| k.len() == 64));
}

#[test]
fn runtime_unavailable_views_and_budget_are_explicit() {
    let mut fixture = Fixture {
        malformed: true,
        ..Default::default()
    };
    let result = collect_installations(&mut fixture, 1);
    assert!(!result.complete);
    assert_eq!(result.counts["views_unavailable"], 2);
    assert_eq!(result.counts["enumerate_budget"], 2);
    assert_eq!(result.counts["component_or_update"], 2);
    assert!(result.observations.iter().all(|row| row.product.is_none()));
}

#[test]
fn field_failures_are_separate_from_view_coverage_and_preserve_known_conflicts() {
    for broken_field in [Field::InstallLocation, Field::Publisher] {
        let mut fixture = Fixture { broken_field: Some(broken_field), ..Default::default() };
        let result = collect_installations(&mut fixture, 4);
        assert!(result.complete);
        assert_eq!(result.field_errors, 4);
        assert_eq!(result.counts["registration_read_error"], 4);
        assert_eq!(result.observations.iter().filter(|o| o.product.is_some()).count(), 4);
        let known_conflicts = result.observations.iter().filter(|o| o.location == r"C:\Example" && o.product.is_none()).count();
        assert_eq!(known_conflicts, if broken_field == Field::InstallLocation { 0 } else { 4 });
    }
}

#[test]
fn guid_digest_is_ascii_case_stable_but_slot_specific() {
    let lower: Vec<_> = "{abcdefab-cdef-abcd-efab-cdefabcdefab}".encode_utf16().collect();
    let upper: Vec<_> = "{ABCDEFAB-CDEF-ABCD-EFAB-CDEFABCDEFAB}".encode_utf16().collect();
    assert!(guid(&lower) && guid(&upper));
    let slot=(RegistryHive::CurrentUser, RegistryView::Wow32);
    let base=key_digest(slot,&lower);
    assert_eq!(base,key_digest(slot,&upper));
    assert_ne!(base,key_digest((RegistryHive::LocalMachine, RegistryView::Wow32),&upper));
    assert_ne!(base,key_digest((RegistryHive::CurrentUser, RegistryView::Wow64),&upper));
}

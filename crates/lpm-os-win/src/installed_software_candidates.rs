//! Candidate projection of the existing read-only Uninstall registry source.
//! A registration observation is not an independently installed product.
use super::{
    read_uninstall_registry, ProbeError, RegistryIssue, UninstallInventory, UninstallRecord,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentHint {
    /// Only the source's SystemComponent flag, not verified ownership.
    DeclaredSystemComponent,
    /// Explicit false is not evidence of an independent product.
    ExplicitlyNotFlagged,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocationHint {
    /// Raw registry declaration only: not normalized, expanded or inspected.
    DeclaredUnverified,
    /// Missing, blank, malformed and inaccessible values were not recoverable
    /// from the existing source; its separate issue list preserves read errors.
    MissingOrUnreadable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PatchHint {
    /// The existing allowlist does not read dedicated patch/update evidence.
    /// WindowsInstaller is not a patch classification.
    NotDetermined,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistrationIdentity {
    /// Existing source does not retain a registry subkey identity. Equal
    /// names, versions, locations or even all fields prove no duplicate.
    KeyIdentityUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceCoverage {
    /// The four requested hive/view enumeration outcomes had no issues.
    NoReportedIssues,
    /// The source explicitly reported only missing registry views.
    MissingViewsOnly,
    /// At least one access, enumeration, key or field read/format issue.
    Partial,
}

#[derive(Debug, Eq, PartialEq)]
pub struct InstalledSoftwareCandidate {
    /// 1-based row position within this report only; not a stable identity.
    pub observation_ordinal: usize,
    /// Exact existing metadata, including actual hive and registry view.
    pub registration: UninstallRecord,
    pub component_hint: ComponentHint,
    pub location_hint: LocationHint,
    pub patch_hint: PatchHint,
    /// No independent product or ownership verification by this source alone.
    pub independent_product_verified: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub struct InstalledSoftwareInventory {
    pub source_coverage: SourceCoverage,
    pub registration_identity: RegistrationIdentity,
    pub candidates: Vec<InstalledSoftwareCandidate>,
    pub issues: Vec<RegistryIssue>,
}

/// Collect the original six-field, four-view, readonly registry inventory.
/// Non-Windows remains an explicit UnsupportedPlatform error, not empty.
pub fn read_installed_software_candidates() -> Result<InstalledSoftwareInventory, ProbeError> {
    read_uninstall_registry().map(project_installed_software_candidates)
}

/// Pure projection of the existing typed observation stream. Intentionally
/// retain *every* returned source row, even if all exposed fields coincide:
/// no retained subkey identity is available to justify a deduplication. Does
/// not open paths or registry keys, infer identity, launch or modify anything.
pub fn project_installed_software_candidates(
    inventory: UninstallInventory,
) -> InstalledSoftwareInventory {
    let source_coverage = if inventory.issues.is_empty() {
        SourceCoverage::NoReportedIssues
    } else if inventory
        .issues
        .iter()
        .all(|issue| issue.phase == "view_missing" && matches!(issue.status, 2 | 3))
    {
        SourceCoverage::MissingViewsOnly
    } else {
        SourceCoverage::Partial
    };
    let candidates = inventory
        .records
        .into_iter()
        .enumerate()
        .map(|(index, registration)| {
            let component_hint = match registration.system_component {
                Some(true) => ComponentHint::DeclaredSystemComponent,
                Some(false) => ComponentHint::ExplicitlyNotFlagged,
                None => ComponentHint::Unknown,
            };
            let location_hint = if registration.install_location.is_some() {
                LocationHint::DeclaredUnverified
            } else {
                LocationHint::MissingOrUnreadable
            };
            InstalledSoftwareCandidate {
                observation_ordinal: index + 1,
                registration,
                component_hint,
                location_hint,
                patch_hint: PatchHint::NotDetermined,
                independent_product_verified: false,
            }
        })
        .collect();
    InstalledSoftwareInventory {
        source_coverage,
        registration_identity: RegistrationIdentity::KeyIdentityUnavailable,
        candidates,
        issues: inventory.issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RegistryHive, RegistryView};

    fn row(hive: RegistryHive, view: RegistryView) -> UninstallRecord {
        UninstallRecord {
            hive,
            view,
            display_name: "同名示例 Utility".into(),
            publisher: Some("Example".into()),
            display_version: Some("1.2.3".into()),
            install_location: Some(r"C:\Program Files\Example".into()),
            system_component: Some(false),
            windows_installer: Some(true),
        }
    }

    #[test]
    fn identical_rows_same_path_and_multiple_versions_ascertained_only_as_observations() {
        use RegistryHive::{CurrentUser, LocalMachine};
        use RegistryView::{Wow32, Wow64};
        let mut version = row(LocalMachine, Wow64);
        version.display_version = Some("2.0".into());
        let mut publisher = row(LocalMachine, Wow32);
        publisher.publisher = Some("Another".into());
        let mut missing_meta = row(CurrentUser, Wow64);
        missing_meta.publisher = None;
        missing_meta.display_version = None;
        missing_meta.install_location = None;
        let data = project_installed_software_candidates(UninstallInventory {
            records: vec![
                row(CurrentUser, Wow32),
                row(CurrentUser, Wow32), // indistinguishable exposed fields
                row(CurrentUser, Wow64),
                row(LocalMachine, Wow32),
                row(LocalMachine, Wow64),
                version,
                publisher,
                missing_meta,
            ],
            issues: vec![],
        });
        assert_eq!(data.source_coverage, SourceCoverage::NoReportedIssues);
        assert_eq!(
            data.registration_identity,
            RegistrationIdentity::KeyIdentityUnavailable
        );
        assert_eq!(data.candidates.len(), 8);
        assert_eq!(
            data.candidates[0].registration,
            data.candidates[1].registration
        );
        assert_eq!(
            data.candidates
                .iter()
                .map(|r| r.observation_ordinal)
                .collect::<Vec<_>>(),
            (1..=8).collect::<Vec<_>>()
        );
        assert_eq!(data.candidates[2].registration.view, Wow64);
        assert_eq!(data.candidates[3].registration.hive, LocalMachine);
        assert_eq!(
            data.candidates[5].registration.display_version.as_deref(),
            Some("2.0")
        );
        assert_eq!(
            data.candidates[6].registration.publisher.as_deref(),
            Some("Another")
        );
        assert_eq!(
            data.candidates[7].location_hint,
            LocationHint::MissingOrUnreadable
        );
        assert!(data
            .candidates
            .iter()
            .all(|r| !r.independent_product_verified && r.patch_hint == PatchHint::NotDetermined));
    }

    #[test]
    fn preserve_flags_and_raw_location_without_path_or_patch_guesses() {
        use RegistryHive::LocalMachine;
        use RegistryView::Wow64;
        let mut comp = row(LocalMachine, Wow64);
        comp.system_component = Some(true);
        comp.display_name = "Component".into();
        comp.install_location = Some(r"%ProgramFiles%\Example".into());
        let mut unknown = row(LocalMachine, Wow64);
        unknown.system_component = None;
        unknown.windows_installer = None;
        unknown.display_name = "KB123456 Example Update".into();
        unknown.install_location = Some(r"\\host\share\not-inspected".into());
        let mut not_component = row(LocalMachine, Wow64);
        not_component.install_location = Some("not-a-verified-path".into());
        let out = project_installed_software_candidates(UninstallInventory {
            records: vec![comp, unknown, not_component],
            issues: vec![],
        });
        assert_eq!(
            out.candidates[0].component_hint,
            ComponentHint::DeclaredSystemComponent
        );
        assert_eq!(out.candidates[1].component_hint, ComponentHint::Unknown);
        assert_eq!(
            out.candidates[2].component_hint,
            ComponentHint::ExplicitlyNotFlagged
        );
        assert_eq!(
            out.candidates[0].registration.install_location.as_deref(),
            Some(r"%ProgramFiles%\Example")
        );
        assert_eq!(
            out.candidates[1].registration.install_location.as_deref(),
            Some(r"\\host\share\not-inspected")
        );
        assert_eq!(
            out.candidates[2].registration.install_location.as_deref(),
            Some("not-a-verified-path")
        );
        assert_eq!(out.candidates[0].registration.windows_installer, Some(true));
        assert_eq!(out.candidates[1].registration.windows_installer, None);
        assert!(out
            .candidates
            .iter()
            .all(|r| r.location_hint == LocationHint::DeclaredUnverified
                && r.patch_hint == PatchHint::NotDetermined
                && !r.independent_product_verified));
    }

    fn issue(phase: &'static str, status: u32) -> RegistryIssue {
        RegistryIssue {
            hive: RegistryHive::CurrentUser,
            view: RegistryView::Wow32,
            phase,
            status,
        }
    }

    #[test]
    fn empty_missing_views_and_partial_read_are_distinct_and_keep_positive_rows() {
        let empty = project_installed_software_candidates(UninstallInventory::default());
        assert_eq!(empty.source_coverage, SourceCoverage::NoReportedIssues);
        assert!(empty.candidates.is_empty() && empty.issues.is_empty());
        let missing = project_installed_software_candidates(UninstallInventory {
            records: vec![],
            issues: vec![issue("view_missing", 2), issue("view_missing", 3)],
        });
        assert_eq!(missing.source_coverage, SourceCoverage::MissingViewsOnly);
        assert_eq!(missing.issues.len(), 2);
        let issues = vec![
            issue("view_missing", 2),
            issue("view_unavailable", 5),
            issue("enumerate", 123),
            issue("key_open", 5),
            issue("value_read", 5),
            issue("value_invalid", 13),
        ];
        let mut record = row(RegistryHive::LocalMachine, RegistryView::Wow64);
        record.system_component = None;
        record.install_location = None;
        let partial = project_installed_software_candidates(UninstallInventory {
            records: vec![record],
            issues: issues.clone(),
        });
        assert_eq!(partial.source_coverage, SourceCoverage::Partial);
        assert_eq!(partial.issues, issues);
        assert_eq!(partial.candidates.len(), 1);
        assert_eq!(
            partial.candidates[0].location_hint,
            LocationHint::MissingOrUnreadable
        );
        assert_eq!(partial.candidates[0].component_hint, ComponentHint::Unknown);
        let no_positive = project_installed_software_candidates(UninstallInventory {
            records: vec![],
            issues: vec![issue("value_invalid", 13)],
        });
        assert!(no_positive.candidates.is_empty());
        assert_eq!(no_positive.source_coverage, SourceCoverage::Partial);
        assert_eq!(
            project_installed_software_candidates(UninstallInventory {
                records: vec![],
                issues: vec![issue("view_missing", 5)]
            })
            .source_coverage,
            SourceCoverage::Partial
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn actual_nonwindows_not_false_empty_registry() {
        assert!(matches!(
            read_installed_software_candidates(),
            Err(ProbeError::UnsupportedPlatform)
        ));
    }
}

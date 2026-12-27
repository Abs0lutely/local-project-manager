//! Bounded, non-serializable intake for the normal product batch.
use super::ProbeError;
#[cfg(any(windows, test))]
use super::*;
#[cfg(any(windows, test))]
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Debug, Eq, PartialEq)]
pub struct ProductRegistration {
    pub key_digest: String,
    pub display_name: String,
    pub publisher: String,
    pub version: String,
}

pub struct InstallationObservation {
    pub location: String,
    pub product: Option<ProductRegistration>,
}

#[derive(Default)]
pub struct InstallationSnapshot {
    pub observations: Vec<InstallationObservation>,
    pub counts: BTreeMap<&'static str, usize>,
    /// Completeness of enumerating the four requested registry views.
    pub complete: bool,
    /// A field was unreadable or malformed in this observed key. An unknown
    /// location cannot identify a conflict at a particular directory.
    pub field_errors: usize,
}

pub fn read_installation_registry() -> Result<InstallationSnapshot, ProbeError> {
    #[cfg(windows)]
    {
        Ok(collect_installations(&mut native::Native, 1024))
    }
    #[cfg(not(windows))]
    {
        Err(ProbeError::UnsupportedPlatform)
    }
}

#[cfg(any(windows, test))]
fn guid(name: &[u16]) -> bool {
    name.len() == 38
        && name[0] == u16::from(b'{')
        && name[37] == u16::from(b'}')
        && name[1..37]
            .iter()
            .enumerate()
            .all(|(i, w)| match u8::try_from(*w) {
                Ok(b) if [8, 13, 18, 23].contains(&i) => b == b'-',
                Ok(b) => b.is_ascii_hexdigit(),
                _ => false,
            })
}

#[cfg(any(windows, test))]
fn key_digest((hive, view): (RegistryHive, RegistryView), name: &[u16]) -> String {
    let mut sha = Sha256::new();
    sha.update(b"Pandian Uninstall subkey v1\0");
    sha.update([
        match hive {
            RegistryHive::CurrentUser => 0,
            RegistryHive::LocalMachine => 1,
        },
        match view {
            RegistryView::Wow32 => 32,
            RegistryView::Wow64 => 64,
        },
    ]);
    for word in name {
        // Accepted keys are ASCII GUIDs; the registry is case-insensitive.
        let canonical = if (u16::from(b'A')..=u16::from(b'F')).contains(word) {
            *word + 32
        } else {
            *word
        };
        sha.update(canonical.to_le_bytes());
    }
    format!("{:x}", sha.finalize())
}

#[cfg(any(windows, test))]
fn auxiliary(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.split(|c: char| !c.is_alphanumeric()).any(|piece| {
        matches!(
            piece,
            "runtime"
                | "redistributable"
                | "component"
                | "patch"
                | "update"
                | "hotfix"
                | "languagepack"
        )
    }) || [
        "运行库",
        "运行时",
        "组件",
        "补丁",
        "语言包",
        "language pack",
        "visual c++",
        "framework",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

#[cfg(any(windows, test))]
fn bounded(v: Option<String>) -> Option<String> {
    v.filter(|s| s.len() <= 256).map(|s| s.trim().to_owned())
}

#[cfg(any(windows, test))]
fn collect_installations<P: RegistryProvider>(
    provider: &mut P,
    limit: u32,
) -> InstallationSnapshot {
    let mut views = BTreeMap::new();
    let mut counts = BTreeMap::new();
    let mut observations = Vec::new();
    visit(
        provider,
        limit,
        |issue| {
            *views.entry(issue.phase).or_insert(0) += 1;
        },
        |provider, key, slot, name, _| {
            let mut errors = false;
            let mut invalid = |_: &'static str, _: u32| errors = true;
            let location = field(
                provider,
                key,
                Field::InstallLocation,
                |raw| {
                    if raw.kind != REG_SZ_KIND {
                        return Err(INVALID_DATA);
                    }
                    text(raw)
                },
                &mut invalid,
            );
            let display = bounded(field(provider, key, Field::DisplayName, text, &mut invalid));
            let publisher = bounded(field(provider, key, Field::Publisher, text, &mut invalid));
            let version = bounded(field(
                provider,
                key,
                Field::DisplayVersion,
                text,
                &mut invalid,
            ));
            let component = field(provider, key, Field::SystemComponent, boolean, &mut invalid);
            let msi = field(
                provider,
                key,
                Field::WindowsInstaller,
                boolean,
                &mut invalid,
            );
            let parent = field(provider, key, Field::ParentKeyName, text, &mut invalid);
            let release = field(provider, key, Field::ReleaseType, text, &mut invalid);
            let reason = if errors {
                "registration_read_error"
            } else if component == Some(true)
                || parent.is_some()
                || release.as_deref().is_some_and(|r| {
                    !r.eq_ignore_ascii_case("product") && !r.eq_ignore_ascii_case("application")
                })
                || display.as_deref().is_some_and(auxiliary)
            {
                "component_or_update"
            } else if location.is_none() {
                "position_missing"
            } else if location.as_ref().is_some_and(|path| path.len() > 4096) {
                "position_too_long"
            } else if msi != Some(true)
                || !guid(name)
                || display.is_none()
                || publisher.is_none()
                || version.is_none()
            {
                "unverified_main_registration"
            } else {
                "eligible_metadata"
            };
            *counts.entry(reason).or_insert(0) += 1;
            if let Some(location) = location.filter(|p| p.len() <= 4096) {
                let product = if reason == "eligible_metadata" {
                    display.zip(publisher).zip(version).map(
                        |((display_name, publisher), version)| ProductRegistration {
                            key_digest: key_digest(slot, name),
                            display_name,
                            publisher,
                            version,
                        },
                    )
                } else {
                    None
                };
                observations.push(InstallationObservation { location, product });
            }
        },
    );
    let complete = views.keys().all(|phase| *phase == "view_missing");
    let field_errors = counts.get("registration_read_error").copied().unwrap_or(0);
    let missing = views.get("view_missing").copied().unwrap_or(0);
    let unavailable = views.get("view_unavailable").copied().unwrap_or(0);
    counts.insert("views_attempted", 4);
    counts.insert("views_missing", missing);
    counts.insert("views_unavailable", unavailable);
    counts.insert("views_opened", 4 - missing - unavailable);
    counts.extend(views);
    InstallationSnapshot {
        observations,
        counts,
        complete,
        field_errors,
    }
}

#[cfg(test)]
#[path = "registry_installation_tests.rs"]
mod tests;

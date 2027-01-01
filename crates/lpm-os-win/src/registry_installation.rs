//! Bounded, non-serializable intake for the normal product batch.
use super::ProbeError;
#[cfg(any(windows, test))]
use super::*;
#[cfg(any(windows, test))]
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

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
    /// Positive traditional sources, indexed only by the normalized slot/key digest.
    pub traditional_digests: BTreeSet<String>,
    /// MSI uninstall records whose missing ARP location was recovered from a
    /// same-machine literal product key, with a matching MSI version.
    pub named_location_digests: BTreeSet<String>,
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
        && guid_body(&name[1..37])
}

#[cfg(any(windows, test))]
fn guid_body(name: &[u16]) -> bool {
    name.len() == 36
        && name
            .iter()
            .enumerate()
            .all(|(i, w)| match u8::try_from(*w) {
                Ok(b) if [8, 13, 18, 23].contains(&i) => b == b'-',
                Ok(b) => b.is_ascii_hexdigit(),
                _ => false,
            })
}

#[cfg(any(windows, test))]
fn traditional_key(name: &[u16]) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name.iter().any(|word| *word != u16::from(b' '))
        && name.iter().all(|word| {
            matches!(u8::try_from(*word), Ok(b' '..=b'~'))
                && *word != u16::from(b'/')
                && *word != u16::from(b'\\')
        })
        && !matches!(name, [46] | [46, 46])
        && !guid(name)
        && !guid_body(name)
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
        // The registry is case-insensitive. GUIDs contain only A–F.
        let canonical = if (u16::from(b'A')..=u16::from(b'Z')).contains(word) {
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

// MSI uses only major.minor.build. Accept the documented omitted zero fourth
// label (some installers persist all four fields in their private key) but
// refuse different nonzero labels or other vague/prefix version matches.
#[cfg(any(windows,test))]
fn same_msi_version(a:&str,b:&str)->bool{
    if a==b{return true}
    fn without_zero_label(s:&str)->Option<&str>{
        let prefix=s.strip_suffix(".0")?;
        let parts=prefix.split('.').collect::<Vec<_>>();
        if parts.len()!=3||!parts.iter().zip([255u32,255,65535]).all(|(p,cap)|
            !p.is_empty()&&p.bytes().all(|b|b.is_ascii_digit())&&p.parse::<u32>().is_ok_and(|n|n<=cap)){
            return None;
        }
        Some(prefix)
    }
    without_zero_label(a)==Some(b)||without_zero_label(b)==Some(a)
}
// Fallback for machine MSI registrations whose ARP InstallLocation is absent.
// Some MSI installers expose a literal product key with Path and Version
// instead. Both Windows registry views must be readable/unambiguous, and the
// exact MSI version (apart from an omitted zero label) must match the uninstall registration.
#[cfg(any(windows, test))]
fn recover_named_msi_path<P: RegistryProvider>(
    provider:&mut P, product:&str, version:&str,
)->Option<String>{
    if product.is_empty()||product.len()>128||!product.chars().any(char::is_alphanumeric)
        ||product.trim()!=product||!product.chars().all(|c|c.is_alphanumeric()||matches!(c,' '|'-'|'_'|'.')){
        return None;
    }
    let mut selected:Option<String>=None;
    for view in [RegistryView::Wow32,RegistryView::Wow64]{
        let Some((path,observed_version))=provider.named_msi_location(product,view).ok()? else{continue};
        let path=path.trim_end_matches('\\');
        let b=path.as_bytes();
        if !same_msi_version(&observed_version,version)||path.len()>4096||b.len()<=3||!b[0].is_ascii_alphabetic()
            ||b[1]!=b':'||b[2]!=b'\\'||path[3..].split('\\').any(|part|
                part.is_empty()||part=="."||part==".."||part.ends_with(['.',' '])||
                part.chars().any(|c|c.is_control()||matches!(c,'/'|':'|'%'|'*'|'?'|'<'|'>'|'|'|'"'))){
            return None;
        }
        if selected.as_ref().is_some_and(|p|!p.eq_ignore_ascii_case(path)){return None}
        selected=Some(path.to_owned());
    }
    selected
}

#[cfg(any(windows, test))]
fn collect_installations<P: RegistryProvider>(
    provider: &mut P,
    limit: u32,
) -> InstallationSnapshot {
    let mut views = BTreeMap::new();
    let mut counts = BTreeMap::new();
    let mut observations = Vec::new();
    let mut traditional_digests = BTreeSet::new();
    let mut named_location_digests = BTreeSet::new();
    let mut named_location_attempts=0usize;
    visit(
        provider,
        limit,
        |issue| {
            *views.entry(issue.phase).or_insert(0) += 1;
        },
        |provider, key, slot, name, _| {
            let mut errors = false;
            let mut invalid = |_: &'static str, _: u32| errors = true;
            let mut location = field(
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
            let traditional = msi != Some(true) && traditional_key(name);
            let msi_guid = msi == Some(true) && guid(name);
            let eligible=!errors && component!=Some(true)&&parent.is_none()&&
                release.as_deref().is_none_or(|r|r.eq_ignore_ascii_case("product")||r.eq_ignore_ascii_case("application"))&&
                display.as_deref().is_some_and(|name|!auxiliary(name))&&publisher.is_some()&&version.is_some();
            let mut named_location=false;
            // Do not replace a present/invalid location or guess for a
            // component, user-scope key, or arbitrary traditional product.
            if eligible&&location.is_none()&&msi_guid&&slot.0==RegistryHive::LocalMachine{
                if named_location_attempts<64{
                    named_location_attempts+=1;
                    location=recover_named_msi_path(provider,display.as_deref().unwrap(),version.as_deref().unwrap());
                    named_location=location.is_some();
                    *counts.entry(if named_location{"named_msi_location_recovered"}else{"named_msi_location_unconfirmed"}).or_default()+=1;
                }else{*counts.entry("named_msi_location_budget").or_default()+=1;}
            }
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
            } else if !(traditional || msi_guid)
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
                        |((display_name, publisher), version)| {
                            let key_digest = key_digest(slot, name);
                            if named_location { named_location_digests.insert(key_digest.clone()); }
                            let source = if traditional {
                                traditional_digests.insert(key_digest.clone());
                                "eligible_traditional_uninstall_registration"
                            } else {
                                "eligible_msi_guid"
                            };
                            *counts.entry(source).or_insert(0) += 1;
                            ProductRegistration {
                                key_digest,
                                display_name,
                                publisher,
                                version,
                            }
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
        traditional_digests,
        named_location_digests,
    }
}

#[cfg(test)]
#[path = "registry_installation_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "registry_traditional_tests.rs"]
mod traditional_tests;

#[cfg(test)]
#[path = "registry_named_position_p1_tests.rs"]
mod named_position_p1_tests;

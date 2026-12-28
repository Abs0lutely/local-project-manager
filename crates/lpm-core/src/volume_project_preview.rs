//! Session-owned fixed-volume identity for the isolated qualification host.
//! Optional saving uses only a host-bound catalogue and a freshly verified report.
use crate::{err, volume_preview::preview_with, shallow_project_preview::TrustedShallowReport, QualificationCatalog, CoreError};
use pandian_m1_scopes::{self as scopes, Directory, DriveKind, Platform, Windows};
use serde_json::{json, Value};
use std::collections::BTreeMap;
pub use pandian_scanner::shallow_inventory::ScanCancellation;

pub(crate) fn scan_canceled()->CoreError{err("ERR_SCAN_CANCELED","本次盘点已停止；未完成的盘未提交。")}
pub(crate) fn scan_requested(stop:Option<&ScanCancellation>)->bool{stop.is_some_and(ScanCancellation::is_requested)}
pub(crate) fn check_scan(stop:Option<&ScanCancellation>)->Result<(),CoreError>{if scan_requested(stop){Err(scan_canceled())}else{Ok(())}}

#[derive(Default)]
pub struct VolumeProjectSession {
    offered: BTreeMap<char, Directory>,
    installations: Option<lpm_os_win::InstallationSnapshot>,
}

fn changed() -> CoreError {
    err(
        "ERR_STALE_REVISION",
        "盘符状态或身份已变化，请重新读取本机盘符。",
    )
}

fn fixed_root(platform: &impl Platform, letter: char) -> Option<Directory> {
    if !letter.is_ascii_uppercase() || platform.drive_kind(letter) != DriveKind::Fixed {
        return None;
    }
    let path = format!("{letter}:\\");
    let mut chain = platform.chain(&path).ok()?;
    if chain.len() != 1 || platform.drive_kind(letter) != DriveKind::Fixed {
        return None;
    }
    let root = chain.pop()?;
    (root.path == path
        && !root.identity.volume_id.is_empty()
        && !root.identity.file_id.is_empty()
        && root
            .identity
            .volume_instance
            .as_deref()
            .is_some_and(|s| !s.is_empty()))
    .then_some(root)
}

fn snapshot(platform: &impl Platform) -> BTreeMap<char, Directory> {
    platform
        .drive_letters()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|letter| {
            let letter = letter.to_ascii_uppercase();
            fixed_root(platform, letter).map(|root| (letter, root))
        })
        .collect()
}

fn observed_identity(root: &Directory) -> Value {
    json!({"volume_id":root.identity.volume_id,"file_id":root.identity.file_id})
}

impl VolumeProjectSession {
    pub fn read_volumes(&mut self) -> Result<Value, CoreError> {
        self.installations = None;
        self.read_with(&Windows)
    }

    /// Only the normal product explicitly starts a registered-installation batch.
    pub fn begin_classified(&mut self) -> Result<Value, CoreError> {
        let data = self.read_volumes()?;
        if !self.offered.is_empty() {
            self.installations = Some(lpm_os_win::read_installation_registry().unwrap_or_default());
        }
        Ok(data)
    }

    fn read_with(&mut self, platform: &impl Platform) -> Result<Value, CoreError> {
        self.offered.clear();
        let before = snapshot(platform);
        let data = preview_with(platform)?;
        let after = snapshot(platform);
        for row in data["volumes"].as_array().into_iter().flatten() {
            if row["kind"] != "fixed" || row["available"] != true {
                continue;
            }
            let Some(letter) = row["letter"].as_str().and_then(|s| s.chars().next()) else {
                continue;
            };
            if let Some(root) = before.get(&letter) {
                if after.get(&letter) == Some(root)
                    && row["volume_id"] == root.identity.volume_id
                    && row["path"] == root.path
                {
                    self.offered.insert(letter, root.clone());
                }
            }
        }
        Ok(data)
    }

    pub fn preview_projects(&mut self, letter: char, volume_id: &str) -> Result<Value, CoreError> {
        self.preview_with(&Windows, letter, volume_id, |root| scan_native(root).map(TrustedShallowReport::into_json))
    }

    /// One real scan, then post-scan physical identity verification, then
    /// one R17 transaction into the already bound catalogue. No renderer
    /// report, path, or re-scan can enter this path.
    pub fn import_projects(&mut self, letter: char, volume_id: &str, catalog: &QualificationCatalog) -> Result<Value, CoreError> {
        catalog.ensure_current()?;
        let report = self.verified_with(&Windows, letter, volume_id, scan_native, TrustedShallowReport::as_json)?;
        let saved = catalog.save(&report)?;
        Ok(json!({"report":report.into_json(),"saved":saved}))
    }

    /// Normal product only: bounded source verification remains inside the
    /// same physical volume lease and precedes the existing final identity
    /// check and catalogue transaction.
    pub fn import_projects_classified(&mut self, letter:char, volume_id:&str, catalog:&QualificationCatalog)->Result<Value,CoreError>{
        self.import_projects_classified_inner(letter,volume_id,catalog,None)
    }
    pub fn import_projects_classified_stoppable(&mut self,letter:char,volume_id:&str,catalog:&QualificationCatalog,stop:&ScanCancellation)->Result<Value,CoreError>{
        self.import_projects_classified_inner(letter,volume_id,catalog,Some(stop))
    }
    fn import_projects_classified_inner(&mut self, letter:char, volume_id:&str, catalog:&QualificationCatalog, stop:Option<&ScanCancellation>)->Result<Value,CoreError>{
        check_scan(stop)?;
        catalog.ensure_current()?;
        check_scan(stop)?;
        let installations = self.installations.take().ok_or_else(changed)?;
        let scanned = self.verified_with(&Windows, letter, volume_id,
            |root| scan_native_with(root, Some(&installations),stop), TrustedShallowReport::as_json);
        self.installations = Some(installations);
        let report = scanned?;
        check_scan(stop)?;
        let saved=match stop{Some(stop)=>catalog.save_stoppable(&report, stop)?,None=>catalog.save(&report)?};
        Ok(json!({"report":report.into_json(),"saved":saved}))
    }

    fn preview_with(
        &mut self,
        platform: &impl Platform,
        letter: char,
        volume_id: &str,
        scan: impl FnOnce(&Directory) -> Result<Value, CoreError>,
    ) -> Result<Value, CoreError> {
        self.verified_with(platform, letter, volume_id, scan, |report| report)
    }

    fn verified_with<T>(
        &mut self,
        platform: &impl Platform,
        letter: char,
        volume_id: &str,
        scan: impl FnOnce(&Directory) -> Result<T, CoreError>,
        view: impl for<'a> Fn(&'a T) -> &'a Value,
    ) -> Result<T, CoreError> {
        let selected = self
            .offered
            .get(&letter)
            .filter(|root| root.identity.volume_id == volume_id)
            .cloned()
            .ok_or_else(changed)?;
        let volumes = scopes::enumerate_volumes(platform).map_err(|_| changed())?;
        let still_available = volumes.iter().any(|v| {
            v.letter == letter
                && v.path == selected.path
                && v.kind == DriveKind::Fixed
                && v.available
                && v.volume_id.as_deref() == Some(volume_id)
        });
        if !still_available || fixed_root(platform, letter).as_ref() != Some(&selected) {
            self.offered.remove(&letter);
            return Err(changed());
        }
        let report = scan(&selected);
        if report.as_ref().is_err_and(|err|err.code=="ERR_SCAN_CANCELED"){return report;}
        if fixed_root(platform, letter).as_ref() != Some(&selected) {
            self.offered.remove(&letter);
            return Err(changed());
        }
        let report = report?;
        let value = view(&report);
        if value["root_path"] != selected.path
            || value["inventory"]["root_identity"] != observed_identity(&selected)
            || value["projects"]["root_identity"] != observed_identity(&selected)
        {
            self.offered.remove(&letter);
            return Err(changed());
        }
        Ok(report)
    }
}

#[cfg(windows)]
fn scan_native(root: &Directory) -> Result<TrustedShallowReport, CoreError> {
    scan_native_with(root, None,None)
}

#[cfg(windows)]
fn scan_native_with(root: &Directory, installations: Option<&lpm_os_win::InstallationSnapshot>,stop:Option<&ScanCancellation>) -> Result<TrustedShallowReport, CoreError> {
    check_scan(stop)?;
    // Hold the existing physical GUID lease while the guarded R4 entry
    // establishes its root, then recheck the letter/identity after the walk.
    // The scanner's existing Windows path-based enumeration is not atomic
    // against transient DOS mapping changes; see the qualification contract.
    let lease = scopes::lease(&root.path).map_err(|_| changed())?;
    if lease.directories.as_slice() != [root.clone()] {
        return Err(changed());
    }
    let instance = root
        .identity
        .volume_instance
        .as_deref()
        .ok_or_else(changed)?;
    let instance = format!("\\\\?\\Volume{{{instance}}}\\");
    let path=std::path::Path::new(&root.path);
    let Some(installations) = installations else {
        return crate::shallow_project_preview::observe_expected_root(path, &observed_identity(root), &instance);
    };
    check_scan(stop)?;
    let pinned = crate::automatic_installed_classification::pin_stoppable(installations, root, stop, |location| {
        let lease = scopes::lease(location).ok()?;
        Some((lease.directories.clone(), lease))
    });
    check_scan(stop)?;
    let mut witnessed = BTreeMap::<String, Value>::new();
    let mut report = crate::shallow_project_preview::observe_expected_root_with_archives_stoppable(
        path, &observed_identity(root), &instance, &mut |relative, identity| {
            if pinned.wants(relative) {
                if let Some(prior) = witnessed.get_mut(relative) {
                    if prior != identity { *prior = Value::Null; }
                } else {
                    witnessed.insert(relative.into(), identity.clone());
                }
            }
        },stop,
    )?;
    report.classify_python_stoppable(path, Some(&instance),stop)?;
    report.classify_rust_stoppable(path,&instance,stop)?;
    check_scan(stop)?;
    let mut installed = pinned.classify_stoppable(report.as_json(), &witnessed,stop, |location| {
        scopes::lease(location).ok().map(|lease| lease.directories)
    });
    check_scan(stop)?;
    crate::automatic_independent_entry::classify_stoppable(path,&instance,report.as_json(),&mut installed,stop);
    check_scan(stop)?;
    report.attach_installed_classification(installed);
    report.classify_node_stoppable(path,&instance,stop)?;
    check_scan(stop)?;
    Ok(report)
}

#[cfg(not(windows))]
fn scan_native(_: &Directory) -> Result<TrustedShallowReport, CoreError> {
    Err(err("ERR_IO", "当前平台不支持原生 Windows 固定盘预览。"))
}
#[cfg(not(windows))]
fn scan_native_with(root:&Directory,_:Option<&lpm_os_win::InstallationSnapshot>,stop:Option<&ScanCancellation>)->Result<TrustedShallowReport,CoreError>{
    check_scan(stop)?;
    scan_native(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scopes::{Capacity, Identity, R};
    use std::cell::{Cell, RefCell};

    struct Fake {
        root: RefCell<Directory>,
        kind: Cell<DriveKind>,
        accessible: Cell<bool>,
    }
    impl Fake {
        fn new() -> Self {
            Self {
                root: RefCell::new(Directory {
                    path: "C:\\".into(),
                    identity: Identity {
                        volume_id: "win-12345678".into(),
                        file_id: "0000000000000012".into(),
                        volume_instance: Some("aabb".into()),
                    },
                }),
                kind: Cell::new(DriveKind::Fixed),
                accessible: Cell::new(true),
            }
        }
    }
    impl Platform for Fake {
        fn drive_letters(&self) -> R<Vec<char>> {
            Ok(vec!['C'])
        }
        fn drive_kind(&self, _: char) -> DriveKind {
            self.kind.get()
        }
        fn chain(&self, _: &str) -> R<Vec<Directory>> {
            if self.accessible.get() {
                Ok(vec![self.root.borrow().clone()])
            } else {
                Err(scopes::Error::AccessDenied)
            }
        }
        fn capacity(&self, _: &str) -> Capacity {
            Capacity {
                label: None,
                free: None,
                total: None,
            }
        }
    }
    fn report(root: &Directory) -> Value {
        json!({"root_path":root.path,"inventory":{"root_identity":observed_identity(root)},"projects":{"root_identity":observed_identity(root)}})
    }
    #[test]
    fn only_offered_fixed_identity_and_recheck_before_scan() {
        let fake = Fake::new();
        let mut session = VolumeProjectSession::default();
        let id = "win-12345678";
        assert!(session
            .preview_with(&fake, 'C', id, |_| panic!("never scanned"))
            .is_err());
        let volumes = session.read_with(&fake).unwrap();
        assert_eq!(volumes["volumes"][0]["volume_id"], id);
        assert!(session
            .preview_with(&fake, 'D', id, |_| panic!("never scanned"))
            .is_err());
        assert!(session
            .preview_with(&fake, 'C', "wrong", |_| panic!("never scanned"))
            .is_err());
        assert!(session
            .preview_with(&fake, 'C', id, |root| Ok(report(root)))
            .is_ok());
        for field in ["guid", "file"] {
            session.read_with(&fake).unwrap();
            if field == "guid" {
                fake.root.borrow_mut().identity.volume_instance = Some("different".into());
            } else {
                fake.root.borrow_mut().identity.file_id = "different".into();
            }
            assert!(session
                .preview_with(&fake, 'C', id, |_| panic!("never scanned"))
                .is_err());
        }
        session.read_with(&fake).unwrap();
        fake.kind.set(DriveKind::Removable);
        assert!(session
            .preview_with(&fake, 'C', id, |_| panic!("never scanned"))
            .is_err());
        session.read_with(&fake).unwrap();
        assert!(session
            .preview_with(&fake, 'C', id, |_| panic!("never scanned"))
            .is_err());
        fake.kind.set(DriveKind::Fixed);
        session.read_with(&fake).unwrap();
        fake.accessible.set(false);
        assert!(session
            .preview_with(&fake, 'C', id, |_| panic!("never scanned"))
            .is_err());
    }
    #[test]
    fn changed_during_scan_or_wrong_result_never_displayed() {
        let fake = Fake::new();
        let mut session = VolumeProjectSession::default();
        session.read_with(&fake).unwrap();
        let error = session
            .preview_with(&fake, 'C', "win-12345678", |root| {
                fake.root.borrow_mut().identity.volume_instance = Some("flipped".into());
                Ok(report(root))
            })
            .unwrap_err();
        assert_eq!(error.code, "ERR_STALE_REVISION");
        assert!(session
            .preview_with(&fake, 'C', "win-12345678", |_| panic!("never scanned"))
            .is_err());
        session.read_with(&fake).unwrap();
        let error = session
            .preview_with(&fake, 'C', "win-12345678", |_| {
                Ok(json!({"root_path":"D:\\"}))
            })
            .unwrap_err();
        assert_eq!(error.code, "ERR_STALE_REVISION");
    }
    #[cfg(not(windows))]
    #[test]
    fn unsupported_platform_never_offers_scan() {
        let mut session = VolumeProjectSession::default();
        assert_eq!(session.read_volumes().unwrap()["state"], "unsupported");
        assert!(session.preview_projects('C', "win-12345678").is_err());
    }
}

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

/// A native picker-authorized local fixed-drive directory. The renderer
/// receives only a session token; the full ordinary directory chain is
/// captured here and independently rechecked immediately before and after
/// the selected-root observation, while the actual lease is held.
#[derive(Clone)]
pub struct SelectedOrdinaryFolder { chain:Vec<Directory> }
impl SelectedOrdinaryFolder {
    #[cfg(windows)]
    pub fn choose(path:&str)->Result<Self,CoreError>{
        let path=scopes::normalize(path).map_err(|_|err("ERR_VALIDATION","请选择本机普通目录。"))?;
        let letter=path.chars().next().ok_or_else(changed)?;
        if Windows.drive_kind(letter)!=DriveKind::Fixed{return Err(err("ERR_IO_PERMISSION","请选择可用的本机固定盘目录。"));}
        let lease=scopes::lease(&path).map_err(|_|err("ERR_IO_PERMISSION","目录或其身份无法核对；没有开始盘点。"))?;
        let root=lease.directories.last().ok_or_else(changed)?;
        if !root.path.eq_ignore_ascii_case(&path)||root.identity.volume_instance.is_none()||root.identity.file_id.is_empty(){return Err(changed());}
        lease.recheck_volume().map_err(|_|changed())?;
        Ok(Self{chain:lease.directories.clone()})
    }
    #[cfg(not(windows))]
    pub fn choose(_:&str)->Result<Self,CoreError>{Err(err("ERR_IO_PERMISSION","当前平台不支持本机固定盘目录盘点。"))}
    pub fn receipt(&self)->Value{
        let root=self.chain.last().expect("validated selection");
        json!({"path":root.path,"root_identity":observed_identity(root),"depth":3,"scope":"directory"})
    }
    #[cfg(windows)]
    pub fn import_stoppable(&self,catalog:&QualificationCatalog,stop:&ScanCancellation)->Result<Value,CoreError>{
        check_scan(Some(stop))?;catalog.ensure_current()?;
        let root=self.chain.last().ok_or_else(changed)?;
        let letter=root.path.chars().next().ok_or_else(changed)?;
        if Windows.drive_kind(letter)!=DriveKind::Fixed{return Err(changed());}
        let lease=scopes::lease(&root.path).map_err(|_|changed())?;
        if lease.directories!=self.chain{return Err(changed());}
        lease.recheck_volume().map_err(|_|changed())?;
        check_scan(Some(stop))?;
        let installations=lpm_os_win::read_installation_registry().unwrap_or_default();
        let report=scan_observation(root,Some(&installations),Some(stop))?;
        check_scan(Some(stop))?;
        lease.recheck_volume().map_err(|_|changed())?;
        if Windows.drive_kind(letter)!=DriveKind::Fixed||Windows.chain(&root.path).ok().as_ref()!=Some(&self.chain){
            return Err(changed());
        }
        let observed=report.as_json();
        if observed["root_path"]!=root.path||observed["inventory"]["root_identity"]!=observed_identity(root)||
           observed["projects"]["root_identity"]!=observed_identity(root){return Err(changed());}
        let saved=catalog.save_stoppable(&report,stop)?;
        Ok(json!({"report":report.into_json(),"saved":saved}))
    }
    #[cfg(not(windows))]
    pub fn import_stoppable(&self,_:&QualificationCatalog,_:&ScanCancellation)->Result<Value,CoreError>{
        Err(err("ERR_IO_PERMISSION","当前平台不支持本机固定盘目录盘点。"))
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
    scan_observation(root,installations,stop)
}

// Both fixed-disk and explicitly selected directory scans use the same
// classifier, bounded observation, and saved report contract.
#[cfg(windows)]
fn scan_observation(root:&Directory,installations:Option<&lpm_os_win::InstallationSnapshot>,stop:Option<&ScanCancellation>)->Result<TrustedShallowReport,CoreError>{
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
    report.classify_portable_stoppable(path,&instance,stop)?;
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

#[cfg(all(test,windows))]
mod selected_ordinary_scope_tests{
    use super::*;
    use std::fs;
    #[test]
    fn selected_parent_child_merge_physical_but_preserve_old_manual_and_different_file(){
        let t=tempfile::tempdir().unwrap();let root=t.path().join("root");let child=root.join("child");
        let other=root.join("other");let db=t.path().join("data");
        fs::create_dir_all(&child).unwrap();fs::create_dir_all(&other).unwrap();fs::create_dir(&db).unwrap();
        let fixture=include_bytes!("../../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf");
        fs::write(child.join("model.gguf"),fixture).unwrap();
        fs::hard_link(child.join("model.gguf"),child.join("alias.gguf")).unwrap();
        fs::write(other.join("model.gguf"),fixture).unwrap();
        let project=child.join("SampleNode");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("package.json"),br#"{"name":"scope-fixture","version":"1.0.0","main":"src/index.js","scripts":{"start":"node src/index.js"}}"#).unwrap();
        fs::write(project.join("README.md"),b"fixture").unwrap();
        fs::write(project.join("src/index.js"),b"console.log('fixture');").unwrap();
        crate::initialize(&db).unwrap();let cat=QualificationCatalog::open(&db).unwrap();
        let parent=SelectedOrdinaryFolder::choose(root.to_str().unwrap()).unwrap();
        let selected=SelectedOrdinaryFolder::choose(child.to_str().unwrap()).unwrap();
        assert_eq!(selected.receipt()["depth"],3);
        let scan=|s:&SelectedOrdinaryFolder|s.import_stoppable(&cat,&ScanCancellation::default()).unwrap();
        scan(&parent);let first=cat.list_normal_roles().unwrap();
        let model_rows=|v:&Value|v["items"].as_array().unwrap().iter().filter(|r|r["source_family"]=="model_files").count();
        assert_eq!(model_rows(&first),2);
        let one=first["items"].as_array().unwrap().iter().find(|r|r["source_family"]=="model_files"&&r["file_evidence"]["aliases"].as_array().unwrap().len()==2).unwrap();
        let id=one["provisional_id"].as_str().unwrap();
        cat.change_candidate_category(id,"resource",first["global_revision"].as_i64().unwrap()).unwrap();
        scan(&selected);let two=cat.list_normal_roles().unwrap();
        assert_eq!(model_rows(&two),2,"{two}");
        let projects:Vec<_>=two["items"].as_array().unwrap().iter().filter(|r|r["source_family"]=="project_names"&&
            r["relative_group_path"].as_str().is_some_and(|p|p.ends_with("SampleNode"))).collect();
        assert_eq!(projects.len(),1,"{projects:?}");
        assert_eq!(projects[0]["other_scope_observations"].as_array().unwrap().len(),1);
        let same=two["items"].as_array().unwrap().iter().find(|r|r["provisional_id"]==id).unwrap();
        assert_eq!(same["manual_category"],"resource");
        assert_eq!(same["other_scope_observations"].as_array().unwrap().len(),1);
        let different=two["items"].as_array().unwrap().iter().find(|r|r["source_family"]=="model_files"&&r["provisional_id"]!=id).unwrap();
        assert_ne!(same["file_evidence"]["proof"]["file_identity"],different["file_evidence"]["proof"]["file_identity"]);
        scan(&selected);let again=cat.list_normal_roles().unwrap();assert_eq!(model_rows(&again),2);
        let c=crate::connection(&db,false).unwrap();assert_eq!(c.query_row("SELECT count(*) FROM provisional_shallow_file_candidates",[],|r|r.get::<_,i64>(0)).unwrap(),3);
        let rev=again["global_revision"].clone();drop(c);
        let stop=ScanCancellation::default();stop.request_stop();
        assert_eq!(selected.import_stoppable(&cat,&stop).unwrap_err().code,"ERR_SCAN_CANCELED");
        assert_eq!(cat.list_normal_roles().unwrap()["global_revision"],rev);
        // A replacement at the same path is a different physical object;
        // historical identity must not be silently absorbed by its name.
        let old_other=different["file_evidence"]["proof"]["file_identity"].clone();
        fs::remove_file(other.join("model.gguf")).unwrap();
        fs::write(other.join("model.gguf"),fixture).unwrap();
        scan(&parent);let replaced=cat.list_normal_roles().unwrap();
        assert_eq!(model_rows(&replaced),3);
        let same_name:Vec<_>=replaced["items"].as_array().unwrap().iter().filter(|r|r["relative_file_path"]=="other/model.gguf").collect();
        assert_eq!(same_name.len(),2);
        assert!(same_name.iter().any(|r|r["file_evidence"]["proof"]["file_identity"]==old_other));
        assert!(same_name.iter().any(|r|r["file_evidence"]["proof"]["file_identity"]!=old_other));
        drop(cat);let reopened=QualificationCatalog::open(&db).unwrap();
        assert_eq!(model_rows(&reopened.list_normal_roles().unwrap()),3);
        println!("SELECTED_OVERLAP_OK primary={id} durable_scope_observations=3 visible_files=2");
    }
    #[test]
    fn selected_active_scan_stop_keeps_catalog_revision_and_observations(){
        use std::{thread,time::{Duration,Instant}};
        let t=tempfile::tempdir().unwrap();let root=t.path().join("root");let db=t.path().join("data");
        fs::create_dir(&root).unwrap();fs::create_dir(&db).unwrap();
        for n in 0..600{
            let child=root.join(format!("d{n:04}"));fs::create_dir(&child).unwrap();
            fs::write(child.join("README.md"),b"fixture").unwrap();
        }
        crate::initialize(&db).unwrap();let cat=QualificationCatalog::open(&db).unwrap();
        let folder=SelectedOrdinaryFolder::choose(root.to_str().unwrap()).unwrap();
        let before=cat.list_normal_roles().unwrap();let stop=ScanCancellation::default();
        thread::scope(|scope|{
            let worker=scope.spawn(||folder.import_stoppable(&cat,&stop));
            let deadline=Instant::now()+Duration::from_secs(20);
            while stop.enumerated()==0&&!worker.is_finished()&&Instant::now()<deadline{thread::sleep(Duration::from_millis(1));}
            assert!(stop.enumerated()>0&&!worker.is_finished(),"actual scan did not reach active enumeration");
            stop.request_stop();let result=worker.join().unwrap();
            assert_eq!(result.unwrap_err().code,"ERR_SCAN_CANCELED");
        });
        assert_eq!(cat.list_normal_roles().unwrap(),before);
        println!("SELECTED_STOP_ACTIVE entries_at_request={:?} entries_final={}",stop.stop_entries(),stop.enumerated());
    }

}

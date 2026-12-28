//! Per-entry working directory decisions. The renderer never supplies a path.
use super::{current_catalog, digest, launch, list_snapshot, manual_entry, open_location, QualificationCatalog, R};
use crate::{err, migration, CoreError};
use pandian_m1_scopes::{normalize, Identity};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const CONFIRMATION_LIFETIME: Duration = Duration::from_secs(300);

fn stale() -> CoreError {
    err("ERR_STALE_REVISION", "台账、入口或目录选择已变化，请重新打开当前入口并选择工作目录。")
}

fn unsuitable() -> CoreError {
    err("ERR_WORKING_DIRECTORY", "请选择此对象内可核对的本机普通目录。单文件入口只能使用 EXE 的父目录。")
}

fn cwd_changed() -> CoreError {
    err("ERR_WORKING_DIRECTORY", "工作目录已无法核对或已更换，请重新选择或恢复默认目录。")
}

#[derive(PartialEq, Eq)]
pub(super) struct Binding {
    candidate: String,
    object: String,
    entry: String,
}

impl Binding {
    pub(super) fn new(candidate: &str, location: &open_location::Location, entry: &str) -> Self {
        Self { candidate: candidate.into(), object: manual_entry::owner_key(location), entry: entry.into() }
    }
}

pub(super) struct SavedDirectory {
    path: String,
    proof: String,
}

pub(super) fn read(tx: &Transaction<'_>, binding: &Binding) -> R<Option<SavedDirectory>> {
    let latest: Option<(Option<String>, Option<String>)> = tx.query_row(
        "SELECT directory_path,directory_identity_json FROM provisional_launch_cwd_events
         WHERE candidate_id=?1 AND object_key=?2 AND entry_id=?3 ORDER BY revision DESC LIMIT 1",
        params![binding.candidate,binding.object,binding.entry], |r| Ok((r.get(0)?,r.get(1)?)),
    ).optional()?;
    match latest {
        Some((Some(path),Some(proof))) => Ok(Some(SavedDirectory{path,proof})),
        Some((None,None)) | None => Ok(None),
        _ => Err(cwd_changed()),
    }
}

pub(super) fn decorate(tx: &Transaction<'_>, candidate: &str, object: &str, entry: &mut Value) -> R<()> {
    let id=entry["entry_id"].as_str().ok_or_else(stale)?;
    let binding=Binding{candidate:candidate.into(),object:object.into(),entry:id.into()};
    if let Some(saved)=read(tx,&binding)? {
        entry["custom_cwd"]=json!(saved.path);
    }
    Ok(())
}

fn scoped_path(owner: &open_location::Location, parent: &str, path: &str) -> R<String> {
    let path=normalize(path).map_err(|_|unsuitable())?;
    if path.len()<=3 {return Err(unsuitable());}
    let valid=if owner.file {
        path.eq_ignore_ascii_case(parent)
    } else {
        path.eq_ignore_ascii_case(&owner.path) ||
            path.get(..owner.path.len()).is_some_and(|prefix|prefix.eq_ignore_ascii_case(&owner.path)) &&
            path.as_bytes().get(owner.path.len())==Some(&b'\\')
    };
    if valid {Ok(path)} else {Err(unsuitable())}
}

struct DirectoryLease {
    path: String,
    identity: Identity,
    #[cfg(windows)]
    lease: pandian_m1_scopes::RootLease,
}

impl DirectoryLease {
    fn recheck(&self)->R<()> {
        #[cfg(windows)]
        self.lease.recheck_volume().map_err(|_|cwd_changed())?;
        Ok(())
    }
}

#[cfg(windows)]
fn observe(target: &launch::Prepared, path: &str) -> R<DirectoryLease> {
    let scope=&target.location;
    let path=scoped_path(scope,&target.default_cwd,path)?;
    let (lease,directory)=pandian_m1_scopes::lease_for_browse(&path,false).map_err(|_|cwd_changed())?;
    let within=if scope.file {
        target.lease.directories.last().is_some_and(|parent|parent==&directory)
    } else {
        lease.directories.iter().any(|part|part.path.eq_ignore_ascii_case(&scope.path)&&part.identity==scope.target_id)
    };
    if !within ||
        !directory.path.eq_ignore_ascii_case(&path) ||
        directory.identity.volume_id!=scope.target_id.volume_id ||
        directory.identity.volume_instance!=scope.target_id.volume_instance ||
        !lease.directories.iter().any(|part|part.path.eq_ignore_ascii_case(&scope.root)&&part.identity==scope.root_id)
    {
        return Err(cwd_changed());
    }
    Ok(DirectoryLease{path:directory.path,identity:directory.identity,lease})
}

#[cfg(not(windows))]
fn observe(_: &launch::Prepared, _: &str) -> R<DirectoryLease> {Err(unsuitable())}

pub(super) fn start(target: &launch::Prepared, custom: Option<&SavedDirectory>) -> R<u32> {
    #[cfg(windows)]
    {
        let working=custom.map(|saved| {
            let current=observe(target,&saved.path).map_err(|_|cwd_changed())?;
            let identity: Identity=serde_json::from_str(&saved.proof).map_err(|_|cwd_changed())?;
            if current.identity!=identity {return Err(cwd_changed());}
            Ok(current)
        }).transpose()?;
        if let Some(directory)=&working {directory.recheck()?;}
        target.recheck()?;
        let cwd=working.as_ref().map_or(target.default_cwd.as_str(),|directory|directory.path.as_str());
        // Keep both leases through the single explicit CreateProcess call.
        launch::spawn_direct(&target.exe,cwd,target.console)
    }
    #[cfg(not(windows))]
    {let _=(target,custom);Err(unsuitable())}
}

/// Native-only, one-use selection held by the desktop host, with no path in
/// the renderer's confirmation request.
pub struct LaunchCwdSelection {
    binding: Binding,
    path: String,
    identity: Identity,
    revision: i64,
    token: String,
    created: Instant,
}

impl LaunchCwdSelection {
    pub fn matches(&self, candidate: &str, entry: &str, token: &str, rev: i64) -> bool {
        self.binding.candidate==candidate && self.binding.entry==entry && self.token==token &&
            self.revision==rev && self.created.elapsed()<CONFIRMATION_LIFETIME
    }

    pub fn has_token(&self, token: &str) -> bool {self.token==token}

    pub fn preview(&self) -> Value {
        json!({"status":"ready","candidate_id":self.binding.candidate,"entry_id":self.binding.entry,
            "selection_token":self.token,"path":self.path,"expected_revision":self.revision})
    }
}

fn prepare(tx: &Transaction<'_>, candidate: &str, entry: &str, revision: i64) -> R<launch::Prepared> {
    if !open_location::stable_id(candidate)||!open_location::stable_id(entry)||revision<=0 {
        return Err(err("ERR_VALIDATION","候选、入口或修订号无效。"));
    }
    let listing=list_snapshot(tx,true)?;
    if listing["global_revision"].as_i64()!=Some(revision) {return Err(stale());}
    let row=open_location::unique(&listing["items"],"provisional_id",candidate).map_err(|_|stale())?;
    let choice=open_location::unique(&row["launch_choices"],"entry_id",entry).map_err(|_|stale())?;
    launch::prepare_choice(tx,&listing,row,candidate,choice)
}

fn record(tx: &Transaction<'_>, binding: &Binding, expected: i64, directory: Option<&DirectoryLease>) -> R<Value> {
    let next=expected.checked_add(1).ok_or_else(stale)?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                   WHERE id=1 AND global_revision=?2",params![next,expected])?!=1 {
        return Err(stale());
    }
    let path=directory.map(|d|d.path.as_str());
    let proof=directory.map(|d|json!(d.identity).to_string());
    tx.execute("INSERT INTO provisional_launch_cwd_events VALUES(?1,?2,?3,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![next,binding.candidate,binding.object,binding.entry,path,proof])?;
    Ok(json!({"candidate_id":binding.candidate,"entry_id":binding.entry,"custom_cwd":path,"global_revision":next}))
}

impl QualificationCatalog {
    pub fn check_launch_cwd_entry(&self, candidate: &str, entry: &str, revision: i64) -> R<()> {
        self.ensure_current()?;
        let mut connection=current_catalog(&self.data,false)?;
        let tx=connection.transaction()?;
        prepare(&tx,candidate,entry,revision)?.recheck()?;
        tx.commit()?;
        migration::verify_path(&self.data,&self.guard)
    }

    pub fn preview_launch_cwd(&self, candidate: &str, entry: &str, revision: i64, selected: &str) -> R<LaunchCwdSelection> {
        self.ensure_current()?;
        let mut connection=current_catalog(&self.data,false)?;
        let tx=connection.transaction()?;
        let target=prepare(&tx,candidate,entry,revision)?;
        let binding=Binding::new(candidate,&target.location,entry);
        let directory=observe(&target,selected)?;
        let token=digest(json!(["ordinary_cwd_selection_v1",migration::fresh_id()?,
            binding.candidate,binding.object,binding.entry,revision,directory.path,directory.identity]).to_string().as_bytes());
        directory.recheck()?;
        target.recheck()?;
        tx.commit()?;
        migration::verify_path(&self.data,&self.guard)?;
        Ok(LaunchCwdSelection{binding,path:directory.path,identity:directory.identity,revision,token,created:Instant::now()})
    }

    pub fn confirm_launch_cwd(&self, selection: LaunchCwdSelection) -> R<Value> {
        if selection.created.elapsed()>=CONFIRMATION_LIFETIME {return Err(stale());}
        self.change_launch_cwd(&selection.binding.candidate,&selection.binding.entry,selection.revision,Some(&selection))
    }

    pub fn reset_launch_cwd(&self, candidate: &str, entry: &str, revision: i64) -> R<Value> {
        self.change_launch_cwd(candidate,entry,revision,None)
    }

    fn change_launch_cwd(&self, candidate: &str, entry: &str, revision: i64, selection: Option<&LaunchCwdSelection>) -> R<Value> {
        self.ensure_current()?;
        let mut connection=current_catalog(&self.data,true)?;
        let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        let target=prepare(&tx,candidate,entry,revision)?;
        let binding=Binding::new(candidate,&target.location,entry);
        let directory=selection.map(|selected| {
            if selected.binding!=binding || selected.created.elapsed()>=CONFIRMATION_LIFETIME {return Err(stale());}
            let current=observe(&target,&selected.path)?;
            if current.path!=selected.path||current.identity!=selected.identity {return Err(cwd_changed());}
            Ok(current)
        }).transpose()?;
        let result=record(&tx,&binding,revision,directory.as_ref())?;
        if let Some(directory)=&directory {directory.recheck()?;}
        target.recheck()?;
        migration::verify_path(&self.data,&self.guard)?;
        if selection.is_some_and(|s|s.created.elapsed()>=CONFIRMATION_LIFETIME) {return Err(stale());}
        tx.commit()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(file: &str) -> Identity {
        Identity {
            volume_id: "win-00000001".into(),
            file_id: file.into(),
            volume_instance: Some("11111111-2222-3333-4444-555555555555".into()),
        }
    }

    fn scope(path: &str,file:bool) -> open_location::Location {
        open_location::Location{root:r"G:\".into(),path:path.into(),root_id:identity("0001"),target_id:identity("0002"),file}
    }

    #[test]
    fn lexical_boundary_rejects_external_paths_before_observation() {
        let owner=scope(r"G:\Tool",false);
        for accepted in [r"G:\Tool",r"G:\Tool\Runtime",r"g:/tool/Nested/Notes/"] {
            assert!(scoped_path(&owner,r"G:\Tool",accepted).is_ok(),"{accepted}");
        }
        for denied in [r"G:\",r"G:\Toolbox",r"G:\Other\Tool",r"G:\Tool\..\Other",
            r"D:\Tool",r"\\server\share\Tool",r"G:Tool",r"\\?\G:\Tool",r"G:\Tool\A:B"] {
            assert!(scoped_path(&owner,r"G:\Tool",denied).is_err(),"{denied}");
        }
        let file=scope(r"G:\Tool\Launch.exe",true);
        assert_eq!(scoped_path(&file,r"G:\Tool",r"G:\Tool").unwrap(),r"G:\Tool");
        assert!(scoped_path(&file,r"G:\Tool",r"G:\Tool\Runtime").is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn sqlite_events_reopen_isolate_entries_and_preserve_reset_history() {
        let data=tempfile::tempdir().unwrap();
        crate::initialize(data.path()).unwrap();
        let candidate="a".repeat(64);
        let owner=scope(r"G:\Tool",false);
        let first=Binding::new(&candidate,&owner,&"b".repeat(64));
        let second=Binding::new(&candidate,&owner,&"c".repeat(64));
        let replacement=Binding::new(&candidate,&owner,&"d".repeat(64));
        let other_candidate=Binding::new(&"e".repeat(64),&owner,&first.entry);
        let mut altered_owner=owner.clone();
        altered_owner.target_id=identity("0005");
        let rebound=Binding::new(&candidate,&altered_owner,&first.entry);
        let choice=DirectoryLease{path:r"G:\Tool\Runtime".into(),identity:identity("0004")};
        let mut conn=current_catalog(data.path(),true).unwrap();
        let tx=conn.transaction().unwrap();
        assert_eq!(record(&tx,&first,1,Some(&choice)).unwrap()["global_revision"],2);
        assert!(record(&tx,&second,1,Some(&choice)).is_err());
        tx.commit().unwrap();
        drop(conn);
        let mut conn=current_catalog(data.path(),true).unwrap();
        let tx=conn.transaction().unwrap();
        let stored=read(&tx,&first).unwrap().unwrap();
        assert_eq!(stored.path,choice.path);
        assert_eq!(serde_json::from_str::<Identity>(&stored.proof).unwrap(),choice.identity);
        for other in [&second,&replacement,&other_candidate,&rebound] {assert!(read(&tx,other).unwrap().is_none());}
        assert_eq!(record(&tx,&second,2,Some(&choice)).unwrap()["global_revision"],3);
        assert_eq!(record(&tx,&first,3,None).unwrap()["global_revision"],4);
        assert!(read(&tx,&first).unwrap().is_none());
        assert_eq!(read(&tx,&second).unwrap().unwrap().path,choice.path);
        assert_eq!(tx.query_row("SELECT count(*) FROM provisional_launch_cwd_events",[],|r|r.get::<_,i64>(0)).unwrap(),3);
        assert_eq!(tx.query_row("SELECT directory_path FROM provisional_launch_cwd_events WHERE revision=2",[],|r|r.get::<_,String>(0)).unwrap(),choice.path);
        tx.commit().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn native_directory_confirmation_and_reset_preserve_independent_entries() {
        let tmp=tempfile::tempdir().unwrap();
        let data=tmp.path().join("catalog");
        let owner=tmp.path().join("Tool");
        let other=tmp.path().join("Toolbox");
        let runtime=owner.join("Runtime");
        let other_entry_dir=owner.join("OtherEntry");
        for dir in [&data,&owner,&other,&runtime,&other_entry_dir] {std::fs::create_dir(dir).unwrap();}
        crate::initialize(&data).unwrap();
        let mut bytes=vec![0u8;512];bytes[..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[70..72].copy_from_slice(&1u16.to_le_bytes());
        bytes[84..86].copy_from_slice(&112u16.to_le_bytes());
        bytes[86..88].copy_from_slice(&0x22u16.to_le_bytes());
        bytes[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        bytes[156..158].copy_from_slice(&2u16.to_le_bytes());
        let first=owner.join("Daily.exe");
        let second=other_entry_dir.join("Alternate.exe");
        for exe in [&first,&second] {std::fs::write(exe,&bytes).unwrap();}
        let catalog=QualificationCatalog::open(&data).unwrap();
        let p=catalog.preview_manual_item(owner.to_str().unwrap(),false).unwrap();
        let item=catalog.add_manual_item(p["path"].as_str().unwrap(),false,p["selection_token"].as_str().unwrap(),"Fixture","independent",p["expected_revision"].as_i64().unwrap()).unwrap();
        let candidate=item["candidate_id"].as_str().unwrap();
        for exe in [&first,&second] {
            let p=catalog.preview_manual_entry(candidate,exe.to_str().unwrap()).unwrap();
            catalog.confirm_manual_entry(candidate,p["path"].as_str().unwrap(),p["selection_token"].as_str().unwrap(),p["expected_revision"].as_i64().unwrap()).unwrap();
        }
        let listing=catalog.list_normal_roles().unwrap();
        let choices=&listing["items"][0]["launch_choices"];
        let first_id=choices[0]["entry_id"].as_str().unwrap();
        let second_id=choices[1]["entry_id"].as_str().unwrap();
        let rev=listing["global_revision"].as_i64().unwrap();
        assert!(catalog.preview_launch_cwd(candidate,first_id,rev,other.to_str().unwrap()).is_err());
        assert!(catalog.preview_launch_cwd(candidate,first_id,rev-1,runtime.to_str().unwrap()).is_err());
        assert!(catalog.preview_launch_cwd(candidate,&"0".repeat(64),rev,runtime.to_str().unwrap()).is_err());
        let mut expired=catalog.preview_launch_cwd(candidate,first_id,rev,runtime.to_str().unwrap()).unwrap();
        expired.created=Instant::now()-CONFIRMATION_LIFETIME;
        assert!(catalog.confirm_launch_cwd(expired).is_err());
        assert_eq!(catalog.list_normal_roles().unwrap(),listing);
        let before_replace=catalog.preview_launch_cwd(candidate,first_id,rev,runtime.to_str().unwrap()).unwrap();
        assert!(!before_replace.matches(candidate,second_id,&before_replace.token,rev));
        std::fs::rename(&runtime,owner.join("PreviousDirectory")).unwrap();
        std::fs::create_dir(&runtime).unwrap();
        assert!(catalog.confirm_launch_cwd(before_replace).is_err());
        let pending=catalog.preview_launch_cwd(candidate,first_id,rev,runtime.to_str().unwrap()).unwrap();
        let saved=catalog.confirm_launch_cwd(pending).unwrap();
        assert_eq!(saved["global_revision"],rev+1);
        drop(catalog);
        let cat=QualificationCatalog::open(&data).unwrap();
        let reopened=cat.list_normal_roles().unwrap();
        assert_eq!(reopened["items"][0]["launch_choices"][0]["custom_cwd"],runtime.to_str().unwrap());
        assert_eq!(reopened["items"][0]["launch_choices"][1],choices[1]);
        assert_eq!(reopened["items"][0]["launch_choices"][0]["cwd"],owner.to_str().unwrap());
        std::fs::rename(&runtime,owner.join("RetiredDirectory")).unwrap();
        assert_eq!(cat.launch_candidate_entry(candidate,first_id,rev+1).unwrap_err().code,"ERR_WORKING_DIRECTORY");
        std::fs::create_dir(&runtime).unwrap();
        assert_eq!(cat.launch_candidate_entry(candidate,first_id,rev+1).unwrap_err().code,"ERR_WORKING_DIRECTORY");
        let reset=cat.reset_launch_cwd(candidate,first_id,rev+1).unwrap();
        assert!(reset["custom_cwd"].is_null());
        assert_eq!(cat.list_normal_roles().unwrap()["items"][0]["launch_choices"],*choices);
        // The inert fixtures are never submitted for a successful launch.
    }
}

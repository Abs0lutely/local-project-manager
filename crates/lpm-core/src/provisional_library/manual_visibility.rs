//! Identity-bound visibility decisions; ignoring is neither category nor deletion.
use super::{current_catalog, list_snapshot, manual_category, open_location, report_snapshot, QualificationCatalog};
use crate::{err, migration, R};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::{BTreeMap,BTreeSet};

pub(super) fn latest(tx: &Transaction<'_>, id: &str, key: &str) -> R<Option<bool>> {
    Ok(tx.query_row(
        "SELECT ignored FROM provisional_visibility_decisions
         WHERE candidate_id=?1 AND object_key=?2 AND NOT EXISTS (SELECT 1 FROM provisional_undo_events u WHERE u.target_revision=provisional_visibility_decisions.revision AND u.target_kind='visibility' AND u.candidate_id=provisional_visibility_decisions.candidate_id AND u.object_key=provisional_visibility_decisions.object_key) ORDER BY revision DESC LIMIT 1",
        params![id,key], |r| r.get(0)).optional()?)
}

pub(super) fn project(tx: &Transaction<'_>, items: &mut [Value], summaries: &[Value]) -> R<()> {
    let ids: BTreeSet<String> = tx.prepare("SELECT DISTINCT candidate_id FROM provisional_visibility_decisions")?
        .query_map([],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?;
    if ids.is_empty() { return Ok(()) }
    let mut originals = BTreeMap::new();
    for row in items {
        let Some(id)=row["provisional_id"].as_str() else { continue };
        if !ids.contains(id) { continue }
        let Some(report)=row["last_report_digest"].as_str() else { continue };
        if !originals.contains_key(report) {
            originals.insert(report.to_owned(),report_snapshot(tx, report)?);
        }
        if let Some(key)=manual_category::current(row,summaries,&originals[report]) {
            let history:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM provisional_visibility_decisions WHERE candidate_id=?1 AND object_key=?2)",params![id,key],|r|r.get(0))?;
            let decision=latest(tx,id,&key)?;
            if history { row["manual_decision_history"]=json!(true); }
            if let Some(ignored)=decision {
                row["manual_ignored"]=json!(ignored);
            }
        }
    }
    Ok(())
}

impl QualificationCatalog {
    /// Idempotent, append-only user action, with the same trusted physical
    /// identity and global revision guard as manual categorization.
    pub fn set_candidate_ignored(&self,id:&str,ignored:bool,expected_revision:i64)->R<Value> {
        if !open_location::stable_id(id) || expected_revision<1 {
            return Err(err("ERR_VALIDATION","人工忽略决定无效。"))
        }
        self.ensure_current()?;
        let mut connection=current_catalog(&self.data,true)?;
        let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;
        let revision:i64=tx.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
        if revision!=expected_revision {
            return Err(err("ERR_STALE_REVISION","项目库已有更新，请刷新后再更改。"))
        }
        let listing=list_snapshot(&tx,true)?;
        let row=open_location::unique(&listing["items"],"provisional_id",id)?;
        if row["source_family"]=="manual_items"{
            let result=super::manual_items::edit(&tx,id,"visibility",if ignored{"1"}else{"0"},revision)?;
            migration::verify_path(&self.data,&self.guard)?;
            tx.commit()?;
            return Ok(result);
        }
        let report=row["last_report_digest"].as_str().ok_or_else(manual_category::unsupported_identity)?;
        let original=report_snapshot(&tx,report)?;
        let summaries=listing["reports"].as_array().ok_or_else(manual_category::unsupported_identity)?;
        let key=manual_category::current(row,summaries,&original).ok_or_else(manual_category::unsupported_identity)?;
        let previous=latest(&tx,id,&key)?;
        if previous.unwrap_or(false)==ignored {
            return Ok(json!({"manual_ignored":ignored,"global_revision":revision}))
        }
        let next=revision.checked_add(1).ok_or_else(||err("ERR_DB_INCOMPATIBLE","台账修订号越界。"))?;
        tx.execute(
            "INSERT INTO provisional_visibility_decisions
             (revision,candidate_id,object_key,report_digest,ignored,previous_ignored,decided_at)
             VALUES(?1,?2,?3,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            params![next,id,key,report,ignored,previous])?;
        if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                        WHERE id=1 AND global_revision=?2",params![next,revision])?!=1 {
            return Err(err("ERR_STALE_REVISION","项目库已有更新，请刷新后再更改。"))
        }
        migration::verify_path(&self.data,&self.guard)?;
        tx.commit()?;
        Ok(json!({"manual_ignored":ignored,"global_revision":next}))
    }
}

#[cfg(all(test,any(target_os="linux",windows)))]
mod tests {
    use super::*;
    use std::{fs,path::Path};
    #[cfg(target_os="linux")]
    use std::os::fd::AsRawFd;

    fn save(catalog:&QualificationCatalog, root:&Path) {
        let id=pandian_scanner::observe_item_identity(root).unwrap();
        #[cfg(target_os="linux")]
        let instance={
            let file=fs::File::open(root).unwrap();
            let info=fs::read_to_string(format!("/proc/self/fdinfo/{}",file.as_raw_fd())).unwrap();
            format!("mount-{}",info.lines().find_map(|line|line.strip_prefix("mnt_id:")).unwrap().trim())
        };
        #[cfg(windows)]
        let instance={
            let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
            let output=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();
            assert!(output.status.success());
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        };
        let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();
        catalog.save(&report).unwrap();
    }
    fn row<'a>(v:&'a Value,field:&str,value:&str)->&'a Value {
        open_location::unique(&v["items"],field,value).unwrap()
    }
    fn rev(v:&Value)->i64 { v["global_revision"].as_i64().unwrap() }
    fn fixtures()->(tempfile::TempDir,std::path::PathBuf,std::path::PathBuf) {
        let t=tempfile::tempdir().unwrap();
        let root=t.path().join("scan");
        let db=t.path().join("catalog");
        fs::create_dir_all(&root).unwrap();fs::create_dir(&db).unwrap();
        crate::initialize(&db).unwrap();
        (t,root,db)
    }
    #[test]
    fn ignore_restore_preserves_category_rescan_and_does_not_follow_replacement() {
        let (tmp,root,db)=fixtures();
        for name in ["a/Same","b/Same"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("package.json"),b"name-only observation").unwrap();
        }
        let cat=QualificationCatalog::open(&db).unwrap();save(&cat,&root);
        let first=cat.list_normal_roles().unwrap();
        let before=row(&first,"relative_group_path","a/Same");let id=before["provisional_id"].as_str().unwrap();
        let altered=cat.change_candidate_category(id,"resource",rev(&first)).unwrap();
        let unchanged=cat.set_candidate_ignored(id,false,rev(&altered)).unwrap();
        assert_eq!(rev(&unchanged),rev(&altered));
        assert!(cat.set_candidate_ignored(&"0".repeat(64),true,rev(&altered)).is_err());
        assert_eq!(cat.set_candidate_ignored(id,true,rev(&first)).unwrap_err().code,"ERR_STALE_REVISION");
        let ignored=cat.set_candidate_ignored(id,true,rev(&altered)).unwrap();
        assert_eq!(cat.set_candidate_ignored(id,true,rev(&ignored)).unwrap(),ignored);
        drop(cat);
        let cat=QualificationCatalog::open(&db).unwrap();let reopen=cat.list_normal_roles().unwrap();
        let edited=row(&reopen,"provisional_id",id);
        assert_eq!(edited["manual_ignored"],true);assert_eq!(edited["manual_category"],"resource");
        assert_eq!(edited["group_evidence"],before["group_evidence"]);
        assert!(row(&reopen,"relative_group_path","b/Same").get("manual_ignored").is_none());
        fs::write(root.join("note.txt"),b"marker").unwrap();save(&cat,&root);
        let next=cat.list_normal_roles().unwrap();assert_eq!(row(&next,"provisional_id",id)["manual_ignored"],true);
        let restored=cat.set_candidate_ignored(id,false,rev(&next)).unwrap();
        assert_eq!(cat.set_candidate_ignored(id,false,rev(&restored)).unwrap(),restored);
        let next=cat.list_normal_roles().unwrap();assert_eq!(row(&next,"provisional_id",id)["manual_ignored"],false);
        assert_eq!(row(&next,"provisional_id",id)["manual_category"],"resource");
        cat.set_candidate_ignored(id,true,rev(&next)).unwrap();
        fs::rename(root.join("a/Same"),tmp.path().join("old-physical")).unwrap();
        fs::create_dir(root.join("a/Same")).unwrap();fs::write(root.join("a/Same/package.json"),b"new occupant").unwrap();
        save(&cat,&root);
        let next=cat.list_normal_roles().unwrap();let replacement=row(&next,"provisional_id",id);
        assert!(replacement.get("manual_ignored").is_none());assert!(replacement.get("manual_category").is_none());
        let c=current_catalog(&db,false).unwrap();
        let history=c.prepare("SELECT ignored,previous_ignored FROM provisional_visibility_decisions ORDER BY revision").unwrap()
            .query_map([],|r|Ok((r.get::<_,bool>(0)?,r.get::<_,Option<bool>>(1)?))).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
        assert_eq!(history,vec![(true,None),(false,Some(true)),(true,Some(false))]);
        assert_eq!(c.query_row("SELECT count(*) FROM provisional_category_decisions",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
    #[test]
    fn ignored_name_group_absorbed_by_new_vault_remains_recoverable_once() {
        let (_tmp,root,db)=fixtures();let vault=root.join("ManualVault");fs::create_dir(&vault).unwrap();
        fs::write(vault.join("package.json"),b"name-only observation").unwrap();
        let cat=QualificationCatalog::open(&db).unwrap();save(&cat,&root);
        let before=cat.list_normal_roles().unwrap();let original=row(&before,"relative_group_path","ManualVault");
        let id=original["provisional_id"].as_str().unwrap();
        cat.set_candidate_ignored(id,true,rev(&before)).unwrap();
        fs::create_dir(vault.join(".obsidian")).unwrap();fs::write(vault.join(".obsidian/app.json"),b"{}").unwrap();
        fs::write(vault.join("note.md"),b"CONTROLLED TEST NOTE").unwrap();save(&cat,&root);
        let after=cat.list_normal_roles().unwrap();let saved=row(&after,"provisional_id",id);
        assert_eq!(saved["manual_ignored"],true);
        assert_eq!(saved["manual_category_current_collection"]["category"],"resource");
        assert_eq!(saved["group_evidence"],original["group_evidence"]);
        assert_eq!(after["items"].as_array().unwrap().iter().filter(|v|v["relative_group_path"]=="ManualVault").count(),1);
        cat.set_candidate_ignored(id,false,rev(&after)).unwrap();
        drop(cat);let cat=QualificationCatalog::open(&db).unwrap();
        let after=cat.list_normal_roles().unwrap();let saved=row(&after,"provisional_id",id);
        assert_eq!(saved["manual_ignored"],false);
        assert!(saved.get("manual_category").is_none());
        assert_eq!(saved["normal_effective_collection_category"],"resource");
        assert_eq!(saved["manual_category_current_collection"]["category"],"resource");
        assert_eq!(after["items"].as_array().unwrap().iter().filter(|v|v["relative_group_path"]=="ManualVault").count(),1);
    }
    #[test]
    fn ignored_file_survives_cross_family_rename_same_identity() {
        let (_tmp,root,db)=fixtures();let file=root.join("old.zip");
        fs::write(&file,[0x50,0x4b,0x05,0x06,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]).unwrap();
        let cat=QualificationCatalog::open(&db).unwrap();save(&cat,&root);
        let before=cat.list_normal_roles().unwrap();let original=row(&before,"relative_file_path","old.zip");let id=original["provisional_id"].as_str().unwrap();
        cat.set_candidate_ignored(id,true,rev(&before)).unwrap();
        let next=root.join("new.gguf");fs::rename(file,&next).unwrap();
        fs::write(&next,include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf"))).unwrap();
        save(&cat,&root);let after=cat.list_normal_roles().unwrap();
        let edited=row(&after,"provisional_id",id);
        assert_eq!(edited["relative_file_path"],"new.gguf");assert_eq!(edited["category"],"model");
        assert_eq!(edited["manual_ignored"],true);assert_eq!(after["items"].as_array().unwrap().len(),1);
        cat.set_candidate_ignored(id,false,rev(&after)).unwrap();
        let after=cat.list_normal_roles().unwrap();assert_eq!(row(&after,"provisional_id",id)["manual_ignored"],false);
    }
}

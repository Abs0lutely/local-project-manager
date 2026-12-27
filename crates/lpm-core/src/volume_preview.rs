//! Catalogue-independent, metadata-only suggestions for a future first-run UI.
//! The legacy saved-scope contract and its defaults remain separate.
use super::{err, R};
use pandian_m1_scopes::{self as scopes, DriveKind, Error, Platform};
use serde_json::{json, Value};

pub fn preview_volumes(params: &Value) -> R<Value> {
    if params != &json!({}) {
        return Err(err("ERR_VALIDATION", "盘符预览不接受参数。"));
    }
    preview_with(&scopes::Windows)
}

pub(super) fn preview_with(platform: &impl Platform) -> R<Value> {
    let volumes = match scopes::enumerate_volumes(platform) {
        Ok(volumes) => volumes,
        Err(Error::Unsupported) => {
            return Ok(json!({
                "supported": false,
                "state": "unsupported",
                "reason": "windows_volume_preview_only",
                "suggested_depth": 3,
                "volumes": []
            }));
        }
        Err(_) => return Err(err("ERR_IO_PERMISSION", "无法获取本机盘符列表。")),
    };
    let state = if volumes.is_empty() {
        "empty"
    } else if !volumes.iter().any(|volume| volume.available) {
        "unavailable"
    } else {
        "ready"
    };
    let volumes = volumes
        .into_iter()
        .map(|volume| {
            let suggested = volume.available && volume.kind == DriveKind::Fixed;
            let mut row = serde_json::to_value(volume)
                .map_err(|_| err("ERR_INTERNAL", "盘符预览格式无效。"))?;
            row["suggested_selected"] = json!(suggested);
            Ok(row)
        })
        .collect::<R<Vec<_>>>()?;
    Ok(json!({
        "supported": true,
        "state": state,
        "suggested_depth": 3,
        "volumes": volumes
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use scopes::{Capacity, Directory, Identity};
    use std::{cell::RefCell, collections::BTreeMap};

    struct Fake {
        letters: scopes::R<Vec<char>>,
        probes: RefCell<Vec<String>>,
        changes: RefCell<usize>,
    }
    impl Fake {
        fn new(letters: scopes::R<Vec<char>>) -> Self {
            Self {
                letters,
                probes: RefCell::new(Vec::new()),
                changes: RefCell::new(0),
            }
        }
    }
    impl Platform for Fake {
        fn drive_letters(&self) -> scopes::R<Vec<char>> {
            self.letters.clone()
        }
        fn drive_kind(&self, letter: char) -> DriveKind {
            match letter {
                'C' | 'H' | 'I' | 'K' | 'L' => DriveKind::Fixed,
                'D' => DriveKind::Removable,
                'E' => DriveKind::Optical,
                'F' => DriveKind::RamDisk,
                'G' => DriveKind::Network,
                'M' => DriveKind::NoRoot,
                _ => DriveKind::Unknown,
            }
        }
        fn chain(&self, path: &str) -> scopes::R<Vec<Directory>> {
            assert_eq!(path.len(), 3);
            self.probes.borrow_mut().push(path.into());
            let letter = path.chars().next().unwrap();
            match letter {
                'G' | 'J' | 'M' => panic!("non-local root must not be probed"),
                'H' => return Err(Error::AccessDenied),
                'K' => return Err(Error::NoMedia),
                'L' => return Err(Error::NotReady),
                _ => {}
            }
            let mut file_id = format!("file-{letter}");
            if letter == 'I' {
                let mut changes = self.changes.borrow_mut();
                *changes += 1;
                file_id.push_str(&changes.to_string());
            }
            Ok(vec![Directory {
                path: path.into(),
                identity: Identity {
                    volume_id: format!("volume-{letter}"),
                    file_id,
                    volume_instance: None,
                },
            }])
        }
        fn capacity(&self, path: &str) -> Capacity {
            self.probes.borrow_mut().push(format!("cap:{path}"));
            assert_eq!(path.len(), 3);
            if path.starts_with('C') {
                Capacity {
                    label: Some("Synthetic".into()),
                    free: None,
                    total: None,
                }
            } else {
                Capacity {
                    label: None,
                    free: Some(4),
                    total: Some(9),
                }
            }
        }
    }

    #[test]
    fn r1_metadata_only_suggestions_and_legacy_defaults() {
        let letters = vec![
            'm', 'L', 'K', 'j', 'i', 'H', 'g', 'f', 'e', 'd', 'C', 'c', '1',
        ];
        let provider = Fake::new(Ok(letters.clone()));
        let result = preview_with(&provider).unwrap();
        assert_eq!(result["supported"], true);
        assert_eq!(result["state"], "ready");
        assert_eq!(result["suggested_depth"], 3);
        let rows = result["volumes"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|v| v["letter"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M"]
        );
        assert_eq!(
            rows.iter()
                .filter(|v| v["suggested_selected"] == true)
                .count(),
            1
        );
        assert_eq!(rows[0]["path"], "C:\\");
        assert_eq!(rows[0]["kind"], "fixed");
        assert_eq!(rows[0]["volume_id"], "volume-C");
        assert_eq!(rows[0]["label"], "Synthetic");
        assert_eq!(rows[0]["free_bytes"], Value::Null);
        assert_eq!(rows[0]["total_bytes"], Value::Null);
        assert_eq!(rows[0]["suggested_selected"], true);
        assert_eq!(rows[1]["kind"], "removable");
        assert_eq!(rows[1]["default_selected"], true);
        assert_eq!(rows[1]["suggested_selected"], false);
        assert_eq!(rows[1]["free_bytes"], 4);
        assert_eq!(rows[1]["total_bytes"], 9);
        assert_eq!(rows[2]["kind"], "optical");
        assert_eq!(rows[3]["kind"], "ram_disk");
        assert_eq!(rows[4]["kind"], "network");
        assert_eq!(rows[4]["unavailable_reason"], "network");
        assert_eq!(rows[5]["unavailable_reason"], "access_denied");
        assert_eq!(rows[6]["unavailable_reason"], "volume_changed");
        assert_eq!(rows[6]["volume_id"], Value::Null);
        assert_eq!(rows[6]["free_bytes"], Value::Null);
        assert_eq!(rows[7]["kind"], "unknown");
        assert_eq!(rows[8]["unavailable_reason"], "no_media");
        assert_eq!(rows[9]["unavailable_reason"], "not_ready");
        assert_eq!(rows[10]["kind"], "no_root");
        assert!(rows[4..]
            .iter()
            .all(|v| v["available"] == false && v["suggested_selected"] == false));
        let before = provider.probes.borrow().clone();
        assert!(before
            .iter()
            .all(|p| p.len() == 3 || (p.starts_with("cap:") && p.len() == 7)));
        for unwanted in ["G:\\", "J:\\", "M:\\"] {
            assert!(!before.iter().any(|p| p.ends_with(unwanted)));
        }

        // Legacy view and enumeration use the original semantics independently.
        let legacy = Fake::new(Ok(letters));
        let db = rusqlite::Connection::open_in_memory().unwrap();
        let old = scopes::view(&db, &legacy).unwrap();
        assert_eq!(
            old.selected
                .iter()
                .map(|v| (&*v.path, v.depth))
                .collect::<Vec<_>>(),
            [("C:\\", 8), ("D:\\", 8)]
        );
        assert_eq!(old.revision, 0);
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn r1_unsupported_empty_unavailable_and_error_are_distinct() {
        let unsupported = preview_with(&Fake::new(Err(Error::Unsupported))).unwrap();
        assert_eq!(unsupported["supported"], false);
        assert_eq!(unsupported["state"], "unsupported");
        assert_eq!(unsupported["reason"], "windows_volume_preview_only");
        let empty = preview_with(&Fake::new(Ok(vec![]))).unwrap();
        assert_eq!(empty["supported"], true);
        assert_eq!(empty["state"], "empty");
        assert_eq!(empty["volumes"], json!([]));
        let unavailable = preview_with(&Fake::new(Ok(vec!['H', 'G']))).unwrap();
        assert_eq!(unavailable["supported"], true);
        assert_eq!(unavailable["state"], "unavailable");
        assert_eq!(unavailable["volumes"].as_array().unwrap().len(), 2);
        let error = preview_with(&Fake::new(Err(Error::Unavailable))).unwrap_err();
        assert_eq!(error.code, "ERR_IO_PERMISSION");
    }

    #[test]
    fn r1_rejects_all_nonempty_parameters() {
        for params in [
            Value::Null,
            json!([]),
            json!(""),
            json!({"path":"C:\\"}),
            json!({"actor":"gui"}),
            json!({"data_dir":"C:\\"}),
            json!({"depth":3}),
        ] {
            assert_eq!(preview_volumes(&params).unwrap_err().code, "ERR_VALIDATION");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn r1_actual_core_dispatch_without_catalog_or_mutation() {
        use crate::{invoke, invoke_from, ActorKind};
        fn snapshot(path: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
            std::fs::read_dir(path)
                .unwrap()
                .map(|r| {
                    let r = r.unwrap();
                    (
                        r.file_name().into_string().unwrap(),
                        std::fs::read(r.path()).unwrap(),
                    )
                })
                .collect()
        }
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        let out = invoke(&missing, "scope.preview_volumes", json!({})).unwrap();
        assert_eq!(out["state"], "unsupported");
        assert_eq!(out["supported"], false);
        assert!(!missing.exists());
        let noncatalog = root.path().join("not-a-catalog");
        std::fs::create_dir(&noncatalog).unwrap();
        std::fs::write(noncatalog.join("marker"), b"synthetic").unwrap();
        let before = snapshot(&noncatalog);
        assert_eq!(
            invoke_from(
                &noncatalog,
                "scope.preview_volumes",
                json!({}),
                ActorKind::Gui
            )
            .unwrap(),
            out
        );
        assert_eq!(snapshot(&noncatalog), before);
        let catalog = root.path().join("catalog");
        std::fs::create_dir(&catalog).unwrap();
        crate::initialize(&catalog).unwrap();
        let before = snapshot(&catalog);
        assert!(before.contains_key("catalog.sqlite3"));
        assert_eq!(
            invoke(&catalog, "scope.preview_volumes", json!({})).unwrap(),
            out
        );
        assert_eq!(snapshot(&catalog), before);
        let c = rusqlite::Connection::open_with_flags(
            catalog.join("catalog.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let revision: i64 = c
            .query_row(
                "SELECT global_revision FROM catalog_meta WHERE id=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(revision >= 1);
        for table in ["scan_roots", "tasks", "assets", "scan_sessions"] {
            let count: i64 = c
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0);
        }
    }
}

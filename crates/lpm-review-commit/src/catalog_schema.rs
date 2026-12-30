//! Compatibility witness for the review crate's additive native schema era.
//! These probes read the supplied connection; the reference migrations run
//! only in a separate in-memory SQLite instance.
use super::{Connection, R};
use std::{collections::BTreeMap, sync::OnceLock};

const MIGRATIONS: [&str; 25] = [
    include_str!("../../../migrations/001.sql"),
    include_str!("../../../migrations/002.sql"),
    include_str!("../../../migrations/003.sql"),
    include_str!("../../../migrations/004.sql"),
    include_str!("../../../migrations/005.sql"),
    include_str!("../../../migrations/006.sql"),
    include_str!("../../../migrations/007.sql"),
    include_str!("../../../migrations/008.sql"),
    include_str!("../../../migrations/009.sql"),
    include_str!("../../../migrations/010.sql"),
    include_str!("../../../migrations/011.sql"),
    include_str!("../../../migrations/012.sql"),
    include_str!("../../../migrations/013.sql"),
    include_str!("../../../migrations/014.sql"),
    include_str!("../../../migrations/015.sql"),
    include_str!("../../../migrations/016.sql"),
    include_str!("../../../migrations/017.sql"),
    include_str!("../../../migrations/018.sql"),
    include_str!("../../../migrations/019.sql"),
    include_str!("../../../migrations/020.sql"),
    include_str!("../../../migrations/021.sql"),
    include_str!("../../../migrations/022.sql"),
    include_str!("../../../migrations/023.sql"),
    include_str!("../../../migrations/024.sql"),
    include_str!("../../../migrations/025.sql"),
];

const FORMAL_REVIEW_TABLES: &[&str] = &[
    "assets", "backup_records", "catalog_meta", "deployments",
    "discovery_candidates", "entrypoints", "operation_journal",
    "recognition_rule_packs", "restore_points", "review_batches",
    "scan_coverage", "scan_roots", "scan_sessions", "schema_migrations",
    "tasks", "user_overrides",
];

struct Reference {
    history: Vec<(i64, String, bool)>,
    tables: BTreeMap<String, String>,
}

fn history(c: &Connection) -> rusqlite::Result<Vec<(i64, String, bool)>> {
    let mut statement = c.prepare(
        "SELECT version,name,applied_at FROM main.schema_migrations ORDER BY version LIMIT 26",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, !row.get::<_, String>(2)?.trim().is_empty()))
    })?;
    rows.collect()
}

fn tables(c: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut statement = c.prepare(
        "SELECT name,sql FROM main.sqlite_schema WHERE type='table' AND sql IS NOT NULL",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get(0)?, row.get::<_, String>(1)?.replace("\r\n", "\n")))
    })?;
    rows.collect()
}

fn reference() -> rusqlite::Result<Reference> {
    let c = Connection::open_in_memory()?;
    c.pragma_update(None, "foreign_keys", true)?;
    for sql in MIGRATIONS {
        c.execute_batch(sql)?;
    }
    Ok(Reference { history: history(&c)?, tables: tables(&c)? })
}

pub(super) fn verify(c: &Connection, version: i64) -> R<()> {
    static REFERENCE: OnceLock<Option<Reference>> = OnceLock::new();
    let incompatible = || "ERR_DB_INCOMPATIBLE".to_owned();
    if !(11..=25).contains(&version) {
        return Err(incompatible());
    }
    let reference = REFERENCE.get_or_init(|| reference().ok()).as_ref().ok_or_else(incompatible)?;
    let expected_history = reference.history.get(..version as usize).ok_or_else(incompatible)?;
    if history(c).map_err(|_| incompatible())? != expected_history {
        return Err(incompatible());
    }
    let actual = tables(c).map_err(|_| incompatible())?;
    // Migrations 011–025 add sidecar tables, not formal-review columns.
    // Each new migration names a table; v14 also adds the decisions table.
    let required = FORMAL_REVIEW_TABLES.iter().copied()
        .chain(expected_history[10..].iter().map(|(_, name, _)| name.as_str()))
        .chain((version >= 14).then_some("provisional_manual_item_decisions"));
    for name in required {
        if reference.tables.get(name).is_none_or(|ddl| actual.get(name) != Some(ddl)) {
            return Err(incompatible());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply, preview, undo};

    fn fixture(version: usize) -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        for sql in &MIGRATIONS[..version] {
            c.execute_batch(sql).unwrap();
        }
        c
    }

    #[test]
    fn genuine_migrations_preserve_review_preview_without_writes() {
        for version in 2..=23 {
            let c = fixture(version);
            c.execute_batch(
                "INSERT INTO tasks(id,task_type,status,started_at) VALUES('t','scan','completed','x');
                 INSERT INTO scan_sessions(id,task_id,status,mode,rule_engine_hash,started_at)
                   VALUES('s','t','completed','full','r','x');
                 INSERT INTO scan_roots(id,path,volume_id,created_at) VALUES('r','/qa','vol','x');
                 INSERT INTO scan_coverage(id,scan_id,root_id,target_path,status,reason_code)
                   VALUES('v','s','r','/qa','completed','observed');
                 INSERT INTO discovery_candidates(id,scan_id,candidate_key,change_type,proposed_asset_json,confidence,tier,evidence_json,created_at)
                   VALUES('c','s','c','new','{}',0.8,'pending_review','[]','x');",
            ).unwrap();
            let changes = c.total_changes();
            let result = preview(&c, "s", &["c".into()], "reject", 1)
                .unwrap_or_else(|error| panic!("schema {version}: {error}"));
            assert_eq!(result["selected_count"], 1);
            assert_eq!(result["eligible_before_disk_check"], 1);
            assert_eq!(c.total_changes(), changes);
        }
    }

    #[test]
    fn incompatible_shapes_are_rejected_before_review_transactions_can_write() {
        let cases = [
            (0, ""),
            (1, ""),
            (23, "PRAGMA user_version=24"),
            (10, "PRAGMA user_version=23"),
            (22, "PRAGMA user_version=23"),
            (23, "PRAGMA foreign_keys=OFF"),
            (23, "DELETE FROM schema_migrations WHERE version=11"),
            (23, "UPDATE schema_migrations SET name='provisional_not_the_migration' WHERE version=22"),
            (23, "UPDATE schema_migrations SET applied_at=char(9) WHERE version=23"),
            (23, "DROP TABLE provisional_independent_pin_events"),
            (23, "DROP TABLE provisional_manual_item_decisions"),
            (23, "ALTER TABLE entrypoints RENAME COLUMN requires_review TO wrong_lock"),
        ];
        for (version, alteration) in cases {
            let mut c = fixture(version);
            c.execute_batch(alteration).unwrap();
            let changes = c.total_changes();
            let ids = ["c".into()];
            assert_eq!(preview(&c, "s", &ids, "accept", 1).unwrap_err(), "ERR_DB_INCOMPATIBLE", "{version}: {alteration}");
            assert_eq!(apply(&mut c, "s", &ids, "accept", 1, "digest", "point", |_| panic!("unexpected observation")).unwrap_err(), "ERR_DB_INCOMPATIBLE", "{version}: {alteration}");
            assert_eq!(undo(&mut c, "batch", 1).unwrap_err(), "ERR_DB_INCOMPATIBLE", "{version}: {alteration}");
            assert_eq!(c.total_changes(), changes);
        }
    }
}

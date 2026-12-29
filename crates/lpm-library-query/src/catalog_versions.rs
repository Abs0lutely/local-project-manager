use super::*;
use std::{fs, path::Path};

fn migrate(c: &Connection, version: i64) {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../migrations/{version:03}.sql"));
    c.execute_batch(&fs::read_to_string(file).unwrap()).unwrap();
}

#[test]
fn search_preserves_the_same_asset_across_real_migrations() {
    let c = Connection::open_in_memory().unwrap();
    migrate(&c, 1);
    c.execute_batch(
        "INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at)
                     VALUES('a','a','Example','app','preserved','t','t')",
    )
    .unwrap();
    assert_eq!(search(&c, &json!({})).unwrap_err(), "ERR_DB_INCOMPATIBLE");
    for version in 2..=23 {
        migrate(&c, version);
        let changes = c.total_changes();
        let result = search(&c, &json!({"query":"Example"})).unwrap();
        assert_eq!(result["total_assets"], 1, "schema {version}");
        assert_eq!(result["items"][0]["id"], "a");
        assert_eq!(c.total_changes(), changes);
    }
    let note: String = c
        .query_row("SELECT quick_note FROM assets WHERE id='a'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(note, "preserved");
}

#[test]
fn future_version_or_missing_migration_is_rejected() {
    let c = Connection::open_in_memory().unwrap();
    for version in 1..=23 {
        migrate(&c, version);
    }
    for sql in [
        "PRAGMA user_version=24",
        "DELETE FROM schema_migrations WHERE version=23",
        "DROP TABLE provisional_independent_pin_events",
        "DROP TABLE entrypoints",
        "ALTER TABLE deployments RENAME COLUMN label TO broken_label",
    ] {
        c.execute_batch("SAVEPOINT damage").unwrap();
        c.execute_batch(sql).unwrap();
        let changes = c.total_changes();
        let expected = if sql.contains("entrypoints") || sql.contains("deployments") {
            "ERR_LIBRARY_STORAGE"
        } else {
            "ERR_DB_INCOMPATIBLE"
        };
        assert_eq!(search(&c, &json!({})).unwrap_err(), expected, "{sql}");
        assert_eq!(c.total_changes(), changes);
        c.execute_batch("ROLLBACK TO damage; RELEASE damage")
            .unwrap();
    }
}

#[test]
fn saved_size_filter_counts_physical_files_and_keeps_unknowns_separate() {
    let c = Connection::open_in_memory().unwrap();
    assert_eq!(search(&c, &json!({})).unwrap_err(), "ERR_DB_INCOMPATIBLE");
    migrate(&c, 1);
    c.execute_batch(r#"
        INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at) VALUES
            ('a','a','App','app','t','t'), ('b','b','Other','app','t','t'),
            ('c','c','Addon','app','t','t');
        INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,created_by,created_at)
            VALUES('edge','a','c','bundled_component','user','t');
        INSERT INTO deployments(id,asset_id,label,canonical_path,root_dir_file_id,volume_id,
            delivery_form,health_status,created_at,updated_at) VALUES
            ('one','a','First','/one','r1','v','portable','likely_usable','t','t'),
            ('two','a','Second','/two','r2','v','portable','likely_usable','t','t'),
            ('unknown','b','Other','/other','r3','v','portable','unknown','t','t');
        INSERT INTO saved_views(id,name,filter_json,created_at)
            VALUES('size','Size','{"kinds":["app"],"min_size_bytes":42,"max_size_bytes":42}','t');
    "#).unwrap();
    for version in 2..=23 {
        migrate(&c, version);
        if version == 5 {
            // Two deployments reference one physical file with two links.
            c.execute_batch("
                INSERT INTO deployment_size_observations
                    SELECT id,canonical_path,root_dir_file_id,volume_id,delivery_form,revision,
                        last_seen_scan_id,'t','complete',NULL,42,1,1,1 FROM deployments WHERE asset_id='a';
                INSERT INTO deployment_size_members VALUES ('one','v','f',42,2,1),('two','v','f',42,2,1);
            ").unwrap();
        }
        let changes = c.total_changes();
        let child = search(&c, &json!({"query":"Addon"})).unwrap();
        assert_eq!(child["total_assets"], 1);
        assert_eq!(child["items"][0]["id"], "a");
        let filtered = search(&c, &json!({"saved_view_id":"size"}));
        if version < 5 {
            assert_eq!(filtered.unwrap_err(), "ERR_LIBRARY_SIZE_SOURCE_UNAVAILABLE");
        } else {
            let result = filtered.unwrap();
            assert_eq!(result["total_assets"], 1);
            assert_eq!(result["items"][0]["id"], "a");
            assert!(result["unknown_size_assets"].as_u64().unwrap() >= 1);
            assert_eq!(
                search(&c, &json!({"min_size_bytes":43})).unwrap()["total_assets"],
                0
            );
        }
        assert_eq!(c.total_changes(), changes);
    }
    c.pragma_update(None, "user_version", 99).unwrap();
    assert_eq!(search(&c, &json!({})).unwrap_err(), "ERR_DB_INCOMPATIBLE");
}

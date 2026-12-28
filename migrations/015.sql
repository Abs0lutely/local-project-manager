CREATE TABLE provisional_undo_events (
    revision INTEGER PRIMARY KEY CHECK(revision > target_revision),
    target_revision INTEGER NOT NULL UNIQUE CHECK(target_revision > 0),
    target_kind TEXT NOT NULL CHECK(target_kind IN ('category','visibility','manual_add','manual_category','manual_visibility')),
    candidate_id TEXT NOT NULL CHECK(length(candidate_id)=64),
    object_key TEXT NOT NULL CHECK(length(object_key)=64),
    undone_at TEXT NOT NULL
);
INSERT INTO schema_migrations VALUES(15,'provisional_undo_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 15;

CREATE TABLE provisional_manual_entrypoints (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    candidate_id TEXT NOT NULL CHECK(length(candidate_id)=64),
    object_key TEXT NOT NULL CHECK(length(object_key)=64),
    owner_path TEXT NOT NULL CHECK(length(owner_path)>0),
    entry_path TEXT NOT NULL CHECK(length(entry_path)>0),
    entry_json TEXT NOT NULL CHECK(length(entry_json)>0 AND length(entry_json)<=32768 AND json_valid(entry_json)),
    chosen_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_manual_entrypoints_object ON provisional_manual_entrypoints(candidate_id,object_key,revision DESC);
INSERT INTO schema_migrations VALUES(16,'provisional_manual_entrypoints',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 16;

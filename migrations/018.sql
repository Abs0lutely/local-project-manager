CREATE TABLE provisional_launch_cwd_events (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    candidate_id TEXT NOT NULL CHECK(length(candidate_id) = 64),
    object_key TEXT NOT NULL CHECK(length(object_key) = 64),
    entry_id TEXT NOT NULL CHECK(length(entry_id) = 64),
    directory_path TEXT,
    directory_identity_json TEXT,
    chosen_at TEXT NOT NULL,
    CHECK((directory_path IS NULL AND directory_identity_json IS NULL) OR
          (directory_path IS NOT NULL AND length(directory_path) BETWEEN 4 AND 32760 AND
           directory_identity_json IS NOT NULL AND length(directory_identity_json) <= 4096 AND json_valid(directory_identity_json)))
);
CREATE INDEX idx_provisional_launch_cwd_entry ON provisional_launch_cwd_events(candidate_id,object_key,entry_id,revision DESC);
INSERT INTO schema_migrations VALUES(18,'provisional_launch_cwd_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 18;

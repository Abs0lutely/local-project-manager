CREATE TABLE provisional_active_launch_entries (
    confirmation_revision INTEGER PRIMARY KEY REFERENCES provisional_manual_entrypoints(revision),
    preferred INTEGER NOT NULL CHECK(preferred IN (0,1))
);
INSERT INTO provisional_active_launch_entries(confirmation_revision, preferred)
SELECT max(revision), 1
FROM provisional_manual_entrypoints
GROUP BY candidate_id, object_key;
INSERT INTO schema_migrations VALUES(17,'provisional_active_launch_entries',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 17;

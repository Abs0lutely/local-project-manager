CREATE TABLE provisional_visibility_decisions (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    candidate_id TEXT NOT NULL CHECK(length(candidate_id) = 64),
    object_key TEXT NOT NULL CHECK(length(object_key) = 64),
    report_digest TEXT NOT NULL REFERENCES provisional_shallow_reports(report_digest),
    ignored INTEGER NOT NULL CHECK(ignored IN (0,1)),
    previous_ignored INTEGER CHECK(previous_ignored IN (0,1)),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_visibility_decisions_object ON provisional_visibility_decisions(candidate_id,object_key,revision);
INSERT INTO schema_migrations VALUES(13,'provisional_visibility_decisions',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 13;

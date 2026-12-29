-- Explicit identity-bound ordinary independent lock. Separate from category and formal assets.
CREATE TABLE provisional_independent_pin_events (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    object_key TEXT NOT NULL CHECK(length(object_key)=64),
    candidate_id TEXT NOT NULL CHECK(length(candidate_id)=64),
    action TEXT NOT NULL CHECK(action IN ('pin','release')),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json) AND length(CAST(evidence_json AS BLOB))<=65536),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_independent_pin_object ON provisional_independent_pin_events(object_key,revision DESC);
INSERT INTO schema_migrations VALUES(23,'provisional_independent_pin_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 23;

-- Append-only ordinary library exclusive component decisions.
CREATE TABLE provisional_exclusive_component_events (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    child_key TEXT NOT NULL CHECK(length(child_key)=64),
    parent_key TEXT NOT NULL CHECK(length(parent_key)=64 AND parent_key<>child_key),
    child_candidate_id TEXT NOT NULL CHECK(length(child_candidate_id)=64),
    parent_candidate_id TEXT NOT NULL CHECK(length(parent_candidate_id)=64 AND parent_candidate_id<>child_candidate_id),
    action TEXT NOT NULL CHECK(action IN ('assign','revoke')),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json) AND length(CAST(evidence_json AS BLOB))<=163840),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_exclusive_component_child ON provisional_exclusive_component_events(child_key,revision DESC);
INSERT INTO schema_migrations VALUES(19,'provisional_exclusive_component_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 19;

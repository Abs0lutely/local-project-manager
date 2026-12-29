-- Append-only ordinary library model reference decisions.
CREATE TABLE provisional_shared_resource_events (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    resource_key TEXT NOT NULL CHECK(length(resource_key)=64),
    consumer_key TEXT NOT NULL CHECK(length(consumer_key)=64 AND consumer_key<>resource_key),
    resource_candidate_id TEXT NOT NULL CHECK(length(resource_candidate_id)=64),
    consumer_candidate_id TEXT NOT NULL CHECK(length(consumer_candidate_id)=64 AND consumer_candidate_id<>resource_candidate_id),
    action TEXT NOT NULL CHECK(action IN ('assign','revoke')),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json) AND length(CAST(evidence_json AS BLOB))<=163840),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_shared_resource_pair ON provisional_shared_resource_events(resource_key,consumer_key,revision DESC);
INSERT INTO schema_migrations VALUES(20,'provisional_shared_resource_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 20;

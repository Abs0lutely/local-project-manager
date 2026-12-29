-- Explicit user-confirmed software project / website delivery. A relation never merges physical records.
CREATE TABLE provisional_project_delivery_events (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    main_key TEXT NOT NULL CHECK(length(main_key)=64),
    website_key TEXT NOT NULL CHECK(length(website_key)=64 AND website_key<>main_key),
    main_candidate_id TEXT NOT NULL CHECK(length(main_candidate_id)=64),
    website_candidate_id TEXT NOT NULL CHECK(length(website_candidate_id)=64 AND website_candidate_id<>main_candidate_id),
    action TEXT NOT NULL CHECK(action IN ('assign','revoke')),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json) AND length(CAST(evidence_json AS BLOB))<=163840),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_project_delivery_pair ON provisional_project_delivery_events(main_key,website_key,revision DESC);
INSERT INTO schema_migrations VALUES(21,'provisional_project_delivery_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 21;

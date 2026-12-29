-- Ordinary software version/location merge: explicit two-endpoint event, never a foreign-key asset rewrite.
CREATE TABLE provisional_same_software_merge_events (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    main_key TEXT NOT NULL CHECK(length(main_key)=64),
    member_key TEXT NOT NULL CHECK(length(member_key)=64 AND member_key<>main_key),
    main_candidate_id TEXT NOT NULL CHECK(length(main_candidate_id)=64),
    member_candidate_id TEXT NOT NULL CHECK(length(member_candidate_id)=64 AND member_candidate_id<>main_candidate_id),
    action TEXT NOT NULL CHECK(action IN ('assign','revoke')),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json) AND length(CAST(evidence_json AS BLOB))<=163840),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_same_software_pair ON provisional_same_software_merge_events(main_key,member_key,revision DESC);
INSERT INTO schema_migrations VALUES(22,'provisional_same_software_merge_events',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 22;

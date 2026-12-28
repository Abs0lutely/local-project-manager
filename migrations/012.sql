CREATE TABLE provisional_category_decisions (
    revision INTEGER PRIMARY KEY CHECK(revision > 0),
    candidate_id TEXT NOT NULL CHECK(length(candidate_id) = 64),
    object_key TEXT NOT NULL CHECK(length(object_key) = 64),
    report_digest TEXT NOT NULL REFERENCES provisional_shallow_reports(report_digest),
    category TEXT NOT NULL CHECK(category IN ('independent','project','archive','model','resource','bundle','unclassified')),
    previous_manual_category TEXT CHECK(previous_manual_category IN ('independent','project','archive','model','resource','bundle','unclassified')),
    decided_at TEXT NOT NULL
);
CREATE INDEX idx_provisional_category_decisions_object ON provisional_category_decisions(candidate_id,object_key,revision);
INSERT INTO schema_migrations VALUES(12,'provisional_category_decisions',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 12;

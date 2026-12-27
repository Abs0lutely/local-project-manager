-- Additional file-based observations; preserve the original name-group contract.
CREATE TABLE provisional_shallow_file_candidates (
    provisional_id TEXT UNIQUE NOT NULL,
    root_volume_id TEXT NOT NULL,
    root_file_id TEXT NOT NULL,
    volume_instance TEXT NOT NULL,
    file_id TEXT NOT NULL,
    source_family TEXT NOT NULL CHECK(length(source_family) BETWEEN 1 AND 64),
    relative_file_path TEXT NOT NULL,
    file_evidence_json TEXT NOT NULL,
    last_report_digest TEXT NOT NULL,
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    last_seen_revision INTEGER NOT NULL,
    PRIMARY KEY(root_volume_id,root_file_id,volume_instance,file_id,source_family),
    FOREIGN KEY(last_report_digest,root_volume_id,root_file_id)
        REFERENCES provisional_shallow_reports(report_digest,root_volume_id,root_file_id)
);
INSERT INTO schema_migrations VALUES(11,'provisional_shallow_file_candidates',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 11;

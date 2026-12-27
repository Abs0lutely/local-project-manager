-- Name-only shallow discovery observations, not formal assets/deployments/entries.
-- Retain distinct original reports (exact content digest) and a separate stable
-- path-and-source provisional group. No cascade into the formal catalogue.
CREATE TABLE provisional_shallow_reports (
    report_digest TEXT PRIMARY KEY NOT NULL,
    root_volume_id TEXT NOT NULL,
    root_file_id TEXT NOT NULL,
    root_path TEXT NOT NULL,
    report_json TEXT NOT NULL,
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    last_seen_revision INTEGER NOT NULL,
    UNIQUE(report_digest, root_volume_id, root_file_id)
);
CREATE INDEX idx_provisional_shallow_reports_root ON provisional_shallow_reports(root_volume_id,root_file_id,last_seen_revision);

CREATE TABLE provisional_shallow_candidates (
    provisional_id TEXT UNIQUE NOT NULL,
    root_volume_id TEXT NOT NULL,
    root_file_id TEXT NOT NULL,
    source_family TEXT NOT NULL CHECK(source_family IN ('project_names','software_names')),
    relative_group_path TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'unclassified' CHECK(category='unclassified'),
    group_evidence_json TEXT NOT NULL,
    last_report_digest TEXT NOT NULL,
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    last_seen_revision INTEGER NOT NULL,
    PRIMARY KEY(root_volume_id,root_file_id,source_family,relative_group_path),
    FOREIGN KEY(last_report_digest,root_volume_id,root_file_id)
        REFERENCES provisional_shallow_reports(report_digest,root_volume_id,root_file_id)
);
INSERT INTO schema_migrations VALUES(10,'provisional_shallow_library',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 10;

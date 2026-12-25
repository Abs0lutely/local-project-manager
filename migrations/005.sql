-- v5: explicit complete metadata receipts, linked logical bytes only.
CREATE TABLE deployment_size_observations (
 deployment_id TEXT PRIMARY KEY REFERENCES deployments(id) ON DELETE CASCADE,
 canonical_path TEXT,
 root_file_id TEXT,
 volume_id TEXT,
 delivery_form TEXT NOT NULL,
 deployment_revision INTEGER NOT NULL,
 last_seen_scan_id TEXT,
 observed_at TEXT NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('complete','unknown')),
 reason_code TEXT,
 logical_bytes INTEGER CHECK(logical_bytes BETWEEN 0 AND 9007199254740991),
 unique_files INTEGER CHECK(unique_files>=0),
 file_alias_count INTEGER CHECK(file_alias_count>=0),
 entries_checked INTEGER NOT NULL CHECK(entries_checked>=0),
 CHECK((state='complete' AND reason_code IS NULL AND logical_bytes IS NOT NULL AND unique_files IS NOT NULL AND file_alias_count IS NOT NULL)
   OR (state='unknown' AND reason_code IS NOT NULL AND logical_bytes IS NULL AND unique_files IS NULL AND file_alias_count IS NULL))
);
CREATE TABLE deployment_size_members (
 deployment_id TEXT NOT NULL REFERENCES deployment_size_observations(deployment_id) ON DELETE CASCADE,
 volume_id TEXT NOT NULL,
 file_index TEXT NOT NULL,
 size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 0 AND 9007199254740991),
 link_count INTEGER NOT NULL CHECK(link_count>=1),
 alias_count INTEGER NOT NULL CHECK(alias_count>=1 AND alias_count<=link_count),
 PRIMARY KEY(deployment_id,volume_id,file_index)
);
INSERT INTO schema_migrations VALUES(5,'deployment_size_observations',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=5;

-- v3: physical resource identities and observed aliases; never alters legacy data.
CREATE TABLE resource_file_identities (
 resource_id TEXT PRIMARY KEY REFERENCES shared_resources(id) ON DELETE CASCADE,
 volume_id TEXT NOT NULL,
 file_index TEXT NOT NULL,
 root_id TEXT NOT NULL REFERENCES scan_roots(id),
 root_file_index TEXT NOT NULL,
 source_scan_id TEXT NOT NULL REFERENCES scan_sessions(id),
 size_bytes INTEGER NOT NULL CHECK(size_bytes>=0),
 observed_link_count INTEGER NOT NULL CHECK(observed_link_count>=1),
 UNIQUE(volume_id,file_index)
);
CREATE TABLE resource_file_aliases (
 resource_id TEXT NOT NULL REFERENCES resource_file_identities(resource_id) ON DELETE CASCADE,
 canonical_path TEXT NOT NULL UNIQUE,
 relative_path TEXT NOT NULL,
 PRIMARY KEY(resource_id,relative_path)
);
INSERT INTO schema_migrations VALUES(3,'physical_resource_identity',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=3;

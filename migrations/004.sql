-- v4: archival resource health and an exact deployment association.
-- Archive bytes remain on disk and are never an executable deployment.
CREATE TABLE archive_package_details (
 resource_id TEXT PRIMARY KEY REFERENCES resource_file_identities(resource_id) ON DELETE CASCADE,
 archive_format TEXT NOT NULL CHECK(archive_format IN ('zip','7z','rar')),
 health_status TEXT NOT NULL CHECK(health_status IN ('complete','partial_missing','unknown')),
 integrity_basis TEXT NOT NULL,
 payload_verified INTEGER NOT NULL CHECK(payload_verified IN (0,1)),
 linked_deployment_id TEXT REFERENCES deployments(id) ON DELETE SET NULL,
 receipt_json TEXT NOT NULL
);
INSERT INTO schema_migrations VALUES(4,'archive_package_health',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=4;

-- Dedicated confirmation receipts for logical removal of a single registered asset.
-- Existing confirmation tables and outstanding receipts remain intact.
CREATE TABLE remove_catalog_tokens (
    token_hash TEXT PRIMARY KEY NOT NULL CHECK(length(token_hash)=64),
    actor_kind TEXT NOT NULL CHECK(actor_kind IN ('gui','cli')),
    actor_pid INTEGER NOT NULL,
    catalog_key TEXT NOT NULL CHECK(length(catalog_key)=64),
    asset_id TEXT NOT NULL,
    payload_hash TEXT NOT NULL CHECK(length(payload_hash)=64),
    preview_revision INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT
);
INSERT INTO schema_migrations VALUES(25,'remove_catalog_tokens',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=25;

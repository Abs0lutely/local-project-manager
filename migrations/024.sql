-- Dedicated to assign_parent. Keep existing confirm_tokens and all outstanding
-- confirmations for other operations untouched.
CREATE TABLE assign_parent_tokens (
    token_hash TEXT PRIMARY KEY NOT NULL CHECK(length(token_hash)=64),
    actor_kind TEXT NOT NULL CHECK(actor_kind IN ('gui','cli')),
    actor_pid INTEGER NOT NULL,
    request_hash TEXT NOT NULL CHECK(length(request_hash)=64),
    payload_hash TEXT NOT NULL CHECK(length(payload_hash)=64),
    preview_revision INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT
);
INSERT INTO schema_migrations VALUES(24,'assign_parent_tokens',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=24;

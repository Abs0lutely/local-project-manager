-- Dedicated explicit deployment split preview token: all previous operations preserved.
ALTER TABLE confirm_tokens RENAME TO confirm_tokens_v8;
CREATE TABLE confirm_tokens (
 token_hash TEXT PRIMARY KEY,
 operation_type TEXT NOT NULL CHECK (operation_type IN ('cleanup','registry_cleanup','relocate','relink_offline','restore','git_fast_forward','quarantine_purge','user_output_backup','merge_assets','split_deployment')),
 actor_kind TEXT NOT NULL CHECK (actor_kind IN ('gui','cli')),
 actor_pid INTEGER NOT NULL,
 payload_hash TEXT NOT NULL,
 preview_revision INTEGER NOT NULL,
 preview_summary_json TEXT NOT NULL,
 expires_at TEXT NOT NULL,
 consumed_at TEXT,
 created_at TEXT NOT NULL
);
INSERT INTO confirm_tokens(token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,consumed_at,created_at)
 SELECT token_hash,operation_type,actor_kind,actor_pid,payload_hash,preview_revision,preview_summary_json,expires_at,consumed_at,created_at FROM confirm_tokens_v8;
DROP TABLE confirm_tokens_v8;
INSERT INTO schema_migrations VALUES(9,'deployment_split_token',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=9;

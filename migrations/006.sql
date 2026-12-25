-- Preserve binding intent even when the nullable FK is cleared; a historical
-- binding is not equivalent to an explicit reviewed no-environment executable.
CREATE TABLE entry_runtime_intent (
 entrypoint_id TEXT PRIMARY KEY REFERENCES entrypoints(id) ON DELETE CASCADE,
 expected_env_id TEXT,
 expected_env_name TEXT,
 review_json TEXT,
 reviewed_at TEXT
);
INSERT INTO entry_runtime_intent(entrypoint_id,expected_env_id,expected_env_name)
 SELECT e.id,e.env_id,n.name FROM entrypoints e LEFT JOIN environments n ON e.env_id=n.id WHERE e.env_id IS NOT NULL;
CREATE TRIGGER retain_runtime_binding_before_fk_null BEFORE UPDATE OF env_id ON entrypoints
 WHEN OLD.env_id IS NOT NULL AND NEW.env_id IS NULL
 BEGIN
 INSERT INTO entry_runtime_intent(entrypoint_id,expected_env_id,expected_env_name)
 SELECT OLD.id,OLD.env_id,(SELECT name FROM environments WHERE id=OLD.env_id)
 WHERE NOT EXISTS(SELECT 1 FROM entry_runtime_intent WHERE entrypoint_id=OLD.id);
 END;
CREATE TRIGGER retain_runtime_binding_on_insert AFTER INSERT ON entrypoints
 WHEN NEW.env_id IS NOT NULL
 BEGIN
 INSERT INTO entry_runtime_intent(entrypoint_id,expected_env_id,expected_env_name)
 SELECT NEW.id,NEW.env_id,(SELECT name FROM environments WHERE id=NEW.env_id)
 WHERE NOT EXISTS(SELECT 1 FROM entry_runtime_intent WHERE entrypoint_id=NEW.id);
 END;
CREATE TRIGGER retain_runtime_binding_on_assign AFTER UPDATE OF env_id ON entrypoints
 WHEN NEW.env_id IS NOT NULL
 BEGIN
 INSERT INTO entry_runtime_intent(entrypoint_id,expected_env_id,expected_env_name)
 SELECT NEW.id,NEW.env_id,(SELECT name FROM environments WHERE id=NEW.env_id)
 WHERE NOT EXISTS(SELECT 1 FROM entry_runtime_intent WHERE entrypoint_id=NEW.id);
 END;
INSERT INTO schema_migrations VALUES(6,'entry_runtime_intent',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=6;

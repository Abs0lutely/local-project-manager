CREATE TABLE provisional_manual_items (
    manual_id TEXT PRIMARY KEY CHECK(length(manual_id)=64),
    volume_id TEXT NOT NULL,
    volume_instance TEXT NOT NULL,
    file_id TEXT NOT NULL,
    root_path TEXT NOT NULL,
    root_file_id TEXT NOT NULL,
    object_path TEXT NOT NULL,
    is_file INTEGER NOT NULL CHECK(is_file IN (0,1)),
    display_name TEXT NOT NULL CHECK(length(display_name) BETWEEN 1 AND 120),
    initial_category TEXT NOT NULL CHECK(initial_category IN ('independent','project','archive','model','resource','bundle','unclassified')),
    created_revision INTEGER NOT NULL UNIQUE CHECK(created_revision>0),
    created_at TEXT NOT NULL,
    UNIQUE(volume_id,volume_instance,file_id,is_file)
);
CREATE TABLE provisional_manual_item_decisions (
    revision INTEGER PRIMARY KEY CHECK(revision>0),
    manual_id TEXT NOT NULL REFERENCES provisional_manual_items(manual_id),
    action TEXT NOT NULL CHECK(action IN ('category','visibility')),
    value TEXT NOT NULL,
    previous_value TEXT,
    decided_at TEXT NOT NULL,
    CHECK((action='category' AND value IN ('independent','project','archive','model','resource','bundle','unclassified')
          AND (previous_value IS NULL OR previous_value IN ('independent','project','archive','model','resource','bundle','unclassified')))
       OR (action='visibility' AND value IN ('0','1') AND (previous_value IS NULL OR previous_value IN ('0','1'))))
);
CREATE INDEX idx_provisional_manual_item_decisions_object ON provisional_manual_item_decisions(manual_id,action,revision);
INSERT INTO schema_migrations VALUES(14,'provisional_manual_items',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version = 14;

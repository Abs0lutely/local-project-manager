-- v2: active library listing is the hot search/sort path; skip archived rows.
-- Do not alter asset, deployment, entrypoint, note, or token data.
CREATE INDEX idx_assets_active_display_name ON assets(display_name,id) WHERE archive_status='active';
INSERT INTO schema_migrations VALUES(2,'active_asset_search_index',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=2;

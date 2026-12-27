-- Per-entity, per-plugin semistructured inputs (IDs/permalinks) & resolved metadata.
-- Isolated by plugin_name so each plugin only ever receives its own input_json.
CREATE TABLE IF NOT EXISTS entity_plugin_data (
    entity_type TEXT NOT NULL CHECK (entity_type IN ('artist', 'album', 'track')),
    entity_id INTEGER NOT NULL,
    plugin_name TEXT NOT NULL,
    input_json TEXT NOT NULL DEFAULT '{}',
    resolved_json TEXT NOT NULL DEFAULT '{}',
    permalink TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (entity_type, entity_id, plugin_name)
);
CREATE INDEX IF NOT EXISTS idx_entity_plugin_data_entity
    ON entity_plugin_data(entity_type, entity_id);

-- Enriched artist metadata populated by plugins
ALTER TABLE artists ADD COLUMN bio TEXT;
ALTER TABLE artists ADD COLUMN country TEXT;
ALTER TABLE artists ADD COLUMN active_years TEXT;
ALTER TABLE artists ADD COLUMN genres TEXT; -- JSON array of strings

-- Enriched album metadata populated by plugins
ALTER TABLE albums ADD COLUMN description TEXT;
ALTER TABLE albums ADD COLUMN label TEXT;
ALTER TABLE albums ADD COLUMN release_date TEXT;
ALTER TABLE albums ADD COLUMN genres TEXT; -- JSON array of strings

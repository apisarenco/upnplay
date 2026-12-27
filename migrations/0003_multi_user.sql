-- Multi-user support: per-user sessions, playlist ownership + secret share tokens,
-- and per-user favorites. Existing playlists and favorites are assigned to 'anonymous'
-- so UPnP/DLNA continues seeing them seamlessly.

ALTER TABLE admin_sessions RENAME TO user_sessions;

ALTER TABLE playlists ADD COLUMN owner_username TEXT NOT NULL DEFAULT 'anonymous';
ALTER TABLE playlists ADD COLUMN share_token TEXT;
CREATE INDEX IF NOT EXISTS idx_playlists_owner ON playlists(owner_username);
CREATE UNIQUE INDEX IF NOT EXISTS idx_playlists_share_token
    ON playlists(share_token) WHERE share_token IS NOT NULL;

CREATE TABLE favorites_new (
    username TEXT NOT NULL DEFAULT 'anonymous',
    entity_type TEXT NOT NULL CHECK (entity_type IN ('track', 'album', 'artist', 'playlist')),
    entity_id INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (username, entity_type, entity_id)
);

INSERT OR IGNORE INTO favorites_new (username, entity_type, entity_id, created_at)
SELECT 'anonymous', entity_type, entity_id, created_at FROM favorites;

DROP TABLE favorites;
ALTER TABLE favorites_new RENAME TO favorites;
CREATE INDEX IF NOT EXISTS idx_favorites_user ON favorites(username, entity_type);

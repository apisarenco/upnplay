-- Core application state (persistent UDN, system update ID, etc.)
CREATE TABLE IF NOT EXISTS app_state (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- Art assets stored on filesystem cache, referenced by content hash
CREATE TABLE IF NOT EXISTS art_assets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    xxhash64 TEXT NOT NULL UNIQUE,
    mime_type TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('admin', 'plugin', 'folder', 'embedded', 'collage')),
    original_path TEXT NOT NULL,
    thumb_path TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Artists (two-layer: cached vs. web UI override)
CREATE TABLE IF NOT EXISTS artists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cached_name TEXT NOT NULL,
    override_name TEXT,
    normalized_name TEXT NOT NULL,
    art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    override_art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_artists_normalized ON artists(normalized_name);

-- Albums (two-layer: cached vs. web UI override)
CREATE TABLE IF NOT EXISTS albums (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    album_artist_id INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    cached_title TEXT NOT NULL,
    override_title TEXT,
    cached_year INTEGER,
    override_year INTEGER,
    is_compilation INTEGER NOT NULL DEFAULT 0,
    art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    override_art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    folder_key TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_albums_artist ON albums(album_artist_id);
CREATE INDEX IF NOT EXISTS idx_albums_folder_key ON albums(folder_key);

-- Physical audio files and .upnplay placeholder files
CREATE TABLE IF NOT EXISTS media_files (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    media_folder_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    is_placeholder INTEGER NOT NULL DEFAULT 0,
    target_file_id INTEGER REFERENCES media_files(id) ON DELETE SET NULL,
    target_media_folder_id TEXT,
    target_relative_path TEXT,
    target_xxhash64 TEXT,
    dangling INTEGER NOT NULL DEFAULT 0,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    mtime_ns INTEGER NOT NULL DEFAULT 0,
    inode INTEGER NOT NULL DEFAULT 0,
    xxhash64 TEXT NOT NULL DEFAULT '',
    codec TEXT NOT NULL DEFAULT 'unknown',
    sample_rate INTEGER,
    bit_depth INTEGER,
    bitrate_kbps INTEGER,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    encoding_override TEXT,
    missing INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(media_folder_id, relative_path)
);
CREATE INDEX IF NOT EXISTS idx_media_files_xxhash64 ON media_files(xxhash64);
CREATE INDEX IF NOT EXISTS idx_media_files_target ON media_files(target_file_id);

-- Tracks (two-layer: cached_* vs. override_* for latest-change-wins)
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    media_file_id INTEGER NOT NULL UNIQUE REFERENCES media_files(id) ON DELETE CASCADE,
    artist_id INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    album_id INTEGER REFERENCES albums(id) ON DELETE SET NULL,
    cached_title TEXT NOT NULL,
    override_title TEXT,
    cached_artist TEXT NOT NULL DEFAULT '',
    override_artist TEXT,
    cached_album TEXT NOT NULL DEFAULT '',
    override_album TEXT,
    cached_album_artist TEXT,
    override_album_artist TEXT,
    cached_year INTEGER,
    override_year INTEGER,
    cached_disc_number INTEGER,
    override_disc_number INTEGER,
    cached_disc_subtitle TEXT,
    override_disc_subtitle TEXT,
    cached_track_number INTEGER,
    override_track_number INTEGER,
    art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    override_art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    stream_count INTEGER NOT NULL DEFAULT 0,
    quality_tier INTEGER NOT NULL DEFAULT 99,
    metadata_score INTEGER NOT NULL DEFAULT 0,
    plugin_match_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album_id);
CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist_id);
CREATE INDEX IF NOT EXISTS idx_tracks_streams ON tracks(stream_count DESC);

-- Playlists
CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    override_art_id INTEGER REFERENCES art_assets(id) ON DELETE SET NULL,
    collage_key TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS playlist_tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    added_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_playlist_tracks_playlist ON playlist_tracks(playlist_id, position);

-- Favorites (tracks, albums, artists, playlists)
CREATE TABLE IF NOT EXISTS favorites (
    entity_type TEXT NOT NULL CHECK (entity_type IN ('track', 'album', 'artist', 'playlist')),
    entity_id INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (entity_type, entity_id)
);

-- Deduplication groups & members
CREATE TABLE IF NOT EXISTS duplicate_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    status TEXT NOT NULL CHECK (status IN ('candidate', 'weak', 'strong', 'dismissed', 'pruned')),
    winner_track_id INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    similarity_score REAL NOT NULL DEFAULT 0.0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS duplicate_members (
    group_id INTEGER NOT NULL REFERENCES duplicate_groups(id) ON DELETE CASCADE,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, track_id)
);

-- Scanner plugin result cache
CREATE TABLE IF NOT EXISTS plugin_cache (
    entity_type TEXT NOT NULL CHECK (entity_type IN ('album', 'track', 'artist', 'file')),
    entity_id INTEGER NOT NULL,
    plugin_name TEXT NOT NULL,
    plugin_version TEXT NOT NULL,
    input_hash TEXT NOT NULL,
    result_json TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (entity_type, entity_id, plugin_name)
);

-- Background job history / status
CREATE TABLE IF NOT EXISTS jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'completed', 'failed')),
    progress REAL NOT NULL DEFAULT 0.0,
    message TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Admin sessions
CREATE TABLE IF NOT EXISTS admin_sessions (
    token TEXT PRIMARY KEY NOT NULL,
    username TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

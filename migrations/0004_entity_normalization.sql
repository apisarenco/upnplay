-- Add Unicode-normalized album title for reliable grouping and deduplication
ALTER TABLE albums ADD COLUMN normalized_title TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS idx_albums_artist_norm_title
    ON albums(album_artist_id, normalized_title);

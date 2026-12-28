-- Sortable names for artists and albums (neglects leading articles & punctuation; overridable by admin)
ALTER TABLE artists ADD COLUMN sort_name TEXT NOT NULL DEFAULT '';
ALTER TABLE artists ADD COLUMN override_sort_name TEXT;
CREATE INDEX IF NOT EXISTS idx_artists_sort_name ON artists(sort_name);

ALTER TABLE albums ADD COLUMN sort_name TEXT NOT NULL DEFAULT '';
ALTER TABLE albums ADD COLUMN override_sort_name TEXT;
CREATE INDEX IF NOT EXISTS idx_albums_sort_name ON albums(sort_name);

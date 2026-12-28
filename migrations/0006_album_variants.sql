-- Album release / pressing variant metadata
ALTER TABLE albums ADD COLUMN release_country TEXT;
ALTER TABLE albums ADD COLUMN override_label TEXT;
ALTER TABLE albums ADD COLUMN catalog_number TEXT;
ALTER TABLE albums ADD COLUMN release_format TEXT
    CHECK (release_format IS NULL OR release_format IN ('CD', 'LP', 'Digital'));
ALTER TABLE albums ADD COLUMN is_variant INTEGER NOT NULL DEFAULT 0;

-- Optional UI-only display title for tracks (e.g. romanized/translated titles).
-- Never derived from tags or external plugins, and never written back to audio files.
ALTER TABLE tracks ADD COLUMN display_title TEXT;

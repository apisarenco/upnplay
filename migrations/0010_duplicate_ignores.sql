-- Pair-level ignore table so dismissed duplicate decisions (e.g. different masters)
-- survive full duplicate re-scans without blocking new duplicate candidates.
CREATE TABLE IF NOT EXISTS duplicate_ignores (
    track_a_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    track_b_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (track_a_id, track_b_id),
    CHECK (track_a_id < track_b_id)
);

-- Backfill existing dismissed groups into pair-level ignores.
INSERT OR IGNORE INTO duplicate_ignores (track_a_id, track_b_id)
SELECT dm1.track_id, dm2.track_id
FROM duplicate_groups dg
JOIN duplicate_members dm1 ON dm1.group_id = dg.id
JOIN duplicate_members dm2 ON dm2.group_id = dg.id
WHERE dg.status = 'dismissed'
  AND dm1.track_id < dm2.track_id;

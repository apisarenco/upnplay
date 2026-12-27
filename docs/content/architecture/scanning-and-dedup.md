+++
title = "Scanning, Tag Sync & Deduplication"
description = "How xxhash64 early-exit scanning, latest-change-wins tag merging, UTF-8 write-back, and .upnplay placeholders work."
weight = 2
+++

## `xxhash64` Early-Exit Scanning

During periodic reconciliation scans (`scanning.daily_scan_cron`) or manual Refresh, each file goes through a three-stage check in `src/scanner/mod.rs`:

1. **Stat Early-Exit:** Compare `(mtime_ns, size_bytes)` against `media_files`. If both match, skip immediately without opening the file.
2. **Content Verification (`xxhash64`):** If `mtime` or `size` changed, stream the file in 64 KiB chunks to compute `xxhash64`. If the hash matches the stored `xxhash64`, update `mtime_ns` and skip tag parsing.
3. **Offline Rename/Move Recovery:** For newly seen paths, if `xxhash64` matches an existing `missing = 1` file record, UPnPlay updates its path in place — preserving track IDs, stream counts, playlists, favorites, and UI overrides.

Live filesystem watching via `notify` (`inotify` on Linux) debounces events (`scanning.inotify_debounce_ms`) so half-copied files settle before scanning. Because `inotify` does not propagate remote changes on NFS/SMB mounts and is bounded by host `fs.inotify.max_user_watches`, the daily cron scan acts as the authoritative reconciliation pass.

## Tag-Based Album & Multi-Disc Grouping

UPnPlay groups albums strictly by embedded tags — `(album_artist_id, album_title)` (case-insensitive) — without relying on directory structure. Multi-disc releases share a single album row and are partitioned in the UI by `DISCNUMBER` (`TPOS`) and optional `DISCSUBTITLE` (`TSST`). See [Tagging & Multi-Disc Albums](/getting-started/tagging/) for exact FLAC and MP3 tag conventions.

## Two-Layer Metadata ("Latest Change Wins")

SQLite keeps **unmodified file tags** (`cached_*`) separate from **web UI overrides** (`override_*`):

- Editing a title or year in the admin UI updates only `override_*` — audio files on disk are untouched.
- If the file is later modified externally (new `xxhash64`), each parsed tag field is compared against `cached_*` (`src/scanner/merge.rs`):
  - **Field changed on disk:** `cached_*` is updated and `override_*` is cleared (`NULL`) so the newer file tag becomes the displayed value.
  - **Field unchanged on disk:** Any existing web UI `override_*` is preserved.

## Legacy Encoding Re-Scan & UTF-8 Tag Write-Back

- **Re-scan Encoding:** Legacy ID3v1 / ID3v2.3 Latin-1 frames containing KOI8-R, Windows-1251, Shift-JIS, GBK, or ISO-8859-2 can be re-decoded per track or album. The chosen label is stored in `media_files.encoding_override` so future rescans stay consistent.
- **Write Tags to File (UTF-8):** Available on Artist, Album, and Track (when `features.tag_writeback: true`). Writes all currently displayed metadata and art into the underlying audio file(s) as **UTF-8** via `lofty`, immediately recomputes `mtime`/`size`/`xxhash64`, updates `cached_*`, and clears the now-synced `override_*` columns.

## Deduplication & `.upnplay` Placeholders

### Detection & Ranking
1. **Candidates:** Physical tracks with the same normalized artist and duration within `±deduplication.duration_tolerance_secs` (default `2s`).
2. **Weak Duplicates:** Candidates whose normalized lowercase titles achieve `normalized_levenshtein >= deduplication.title_similarity_threshold` (default `0.85`).
3. **Strong Duplicates:** Promoted manually in the admin UI or by an external spectrogram analyzer.
4. **Winner Selection:** Ranked by configured `quality_tiers` (default: FLAC 44.1 kHz/16-bit CD > Hi-Res FLAC > Uncompressed > MP3 by bitrate), then `plugin_match_count`, then `metadata_score`.

### Pruning & `.upnplay` Portable Symlinks
When an admin prunes a duplicate group (`src/dedup/mod.rs`):
1. Each losing audio file is moved to `<trash_dir>/<media_folder_id>/<original_relative_path>` (appending a UTC timestamp suffix on collision and falling back to copy + `fsync` + unlink on cross-filesystem `EXDEV` errors). Trash is never auto-deleted.
2. In the pruned file's original folder, UPnPlay writes `<original_filename>.upnplay` (JSON):
   ```json
   {
     "version": 1,
     "target_media_folder_id": "main",
     "target_relative_path": "StudioAlbum/03 - Song.flac",
     "target_xxhash64": "0123456789abcdef",
     "title": "Song",
     "artist": "Artist",
     "album": "Greatest Hits",
     "album_artist": "Artist",
     "year": 2005,
     "disc_number": 2,
     "disc_subtitle": "Music for Loving",
     "track_number": 5
   }
   ```
3. Playlists, favorites, and stream counts are migrated to the winner, and the loser's `media_files` row becomes a placeholder pointing to `target_file_id`.
4. If the SQLite database is ever rebuilt from scratch, the scanner reads `.upnplay` files in pass 2, resolves audio from the target file (by path or `target_xxhash64`), and reconstructs the exact original CD tracklist.

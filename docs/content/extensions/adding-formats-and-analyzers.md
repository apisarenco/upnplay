+++
title = "Adding Audio Formats & Spectrogram Analyzers"
description = "How to extend AudioFormat beyond FLAC/MP3 and integrate external spectrogram verification for strong duplicates."
weight = 2
+++

## Extending Supported Audio Formats

Out of the box, UPnPlay focuses on **FLAC** and **MP3**, while isolating all format-specific decisions inside `src/scanner/codec.rs` (`AudioFormat`). Because `lofty` already supports ALAC, Ogg Vorbis, Opus, WAV, AIFF, WavPack, and MP4/AAC, adding a new format requires only updating `AudioFormat`:

1. **Add the variant** to `AudioFormat` in `src/scanner/codec.rs` (e.g., `Opus`, `Alac`, `Wav`).
2. **Match its extension** in `AudioFormat::from_path()` and `AudioFormat::from_str_code()`.
3. **Return its MIME type & DLNA profile** in `mime_type()` and `dlna_profile()`.
4. **Map it to a quality tier** in `quality_tier_name()` (`lossless_compressed_cd`, `lossless_compressed_hires`, `lossless_uncompressed`, or `lossy`).
5. **Advertise the MIME type** in `src/upnp/media_server.rs` (`ConnectionManager::GetProtocolInfo`).

No changes are needed in the SQLite schema, `xxhash64` scanner, `.upnplay` placeholder engine, or HTTP `Range` streamer.

## Integrating an External Spectrogram Analyzer

UPnPlay's built-in duplicate detector promotes matching tracks to `status = 'weak'` in `duplicate_groups`. External spectrogram/acoustic-fingerprint tools can plug directly into the state machine (`candidate → weak → strong | dismissed`):

### Option A: HTTP Admin API

1. Sign in via `POST /api/admin/login` to obtain a session cookie.
2. Fetch pending groups via `GET /api/admin/duplicates` — each member includes `media_folder_id`, `relative_path`, `codec`, and `duration_ms`.
3. Run your acoustic/spectrogram comparison against the member files.
4. Promote confirmed matches via:
   ```bash
   POST /api/admin/duplicates/{group_id}/mark-strong
   ```
   Or clear false positives (e.g., live vs. studio versions) via:
   ```bash
   POST /api/admin/duplicates/{group_id}/dismiss
   ```

### Option B: Direct SQLite Query (WAL Mode)

Because SQLite runs in WAL mode, an external tool on the host can read `duplicate_groups` / `duplicate_members` joined with `media_files` safely alongside the running server, and call the HTTP API above to commit state transitions and trigger live WebSocket notifications to open Web SPAs.

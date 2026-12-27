+++
title = "Software Components"
description = "Backend Rust modules, SQLite WAL dual-pool architecture, and embedded Svelte 5 SPA."
weight = 1
+++

UPnPlay compiles into a single self-contained Rust binary with the compiled Svelte 5 Web SPA embedded via `rust-embed`.

## Backend Module Map

| Module | Responsibility |
|---|---|
| `src/config.rs` | YAML config deserialization (`serde_yaml`), `UPNPLAY_*` env overrides, tab filtering by enabled features. |
| `src/signals.rs` | `SIGHUP` hot-reload via `ArcSwap<AppConfig>` and `SIGINT`/`SIGTERM` cancellation token. |
| `src/auth.rs` | Admin credential verification (Argon2 PHC or constant-time cleartext) and random 256-bit session tokens. |
| `src/db/mod.rs` | SQLite `WAL` dual-pool (`read`: 8 read-only connections, `write`: 1 serialized writer connection), embedded SQLx migrations, persistent UPnP UDN. |
| `src/db/library.rs` | Effective-metadata queries (`COALESCE(override_*, cached_*)`), sorting, multi-disc album detail, artist top-5, and search. |
| `src/scanner/` | Extensible FLAC/MP3 codec registry, streaming `xxhash64`, `lofty` tag read & UTF-8 write, `encoding_rs` legacy recoding, two-layer latest-change-wins merge, `.upnplay` placeholders, and `notify`/`inotify` watcher. |
| `src/art/` | Content-addressed art cache (`xxhash64`), 400×400 thumbnails, folder art discovery, and 7-art playlist collage compiler (`collage.rs`). |
| `src/jobs/mod.rs` | Bounded Tokio job executor (`Semaphore`), daily cron reconciliation scheduler, and `broadcast::Sender<ServerEvent>` for WebSocket clients. |
| `src/plugins/mod.rs` | External CLI plugin discovery (`--json --info`) and `stdin`/`stdout` runner (`--json --query`) in `album -> track` + `artist` order. |
| `src/dedup/mod.rs` | Candidate & weak duplicate detection, quality-tier ranking, Trash move (`EXDEV` fallback), `.upnplay` creation, and DB reference migration. |
| `src/upnp/` | Async SSDP multicast (`239.255.255.250:1900`), `MediaServer:1` (`ContentDirectory:1`, `ConnectionManager:1`, `X_MS_MediaReceiverRegistrar:1`), and `ControlPoint` (`AVTransport:1`, `RenderingControl:1`). |
| `src/api/` | Axum REST + WebSocket router, HTTP `Range` + DLNA streaming (`/stream/:track_id`), feature-flag guards, and embedded SPA fallback (`spa.rs`). |

## SQLite Concurrency & Schema Design

SQLite runs in **WAL mode** (`journal_mode = WAL`, `synchronous = NORMAL`, `busy_timeout = 5000`, `foreign_keys = ON`). Separating reads and writes into two pools (`Database.read` with 8 read-only connections and `Database.write` with 1 serialized connection) prevents `SQLITE_BUSY` contention when `inotify`, background scans, plugins, and HTTP streaming run concurrently.

### Core Tables (`migrations/0001_initial.sql`)

- **`media_files`**: Tracks physical files (`is_placeholder = 0`) and `.upnplay` placeholders (`is_placeholder = 1`, `target_file_id` pointing to the surviving file), storing `size_bytes`, `mtime_ns`, `inode`, `xxhash64`, codec properties, and `encoding_override`.
- **`tracks`, `albums`, `artists`**: Store two-layer metadata — unmodified `cached_*` columns alongside web-UI `override_*` columns. Effective display values always resolve as `COALESCE(override_*, cached_*)`.
- **`art_assets`**: Content-addressed by `xxhash64`, storing filesystem paths for original and 400×400 thumbnail images plus source (`admin`, `plugin`, `folder`, `embedded`, `collage`).
- **`playlists`, `playlist_tracks`, `favorites`**: Household playlists (with `collage_key` cache invalidation) and entity favorites.
- **`duplicate_groups`, `duplicate_members`**: State machine (`candidate`, `weak`, `strong`, `dismissed`, `pruned`) and `winner_track_id`.
- **`plugin_cache`**: Keyed by `(entity_type, entity_id, plugin_name)` with `plugin_version` and `input_hash`.

## Embedded Web SPA (`web/`)

Built with **Svelte 5 + Vite + TypeScript** and embedded into the binary via `rust-embed`:
- **Warm Light & Dark Themes:** Warm alabaster pastel Light (`#FAF6F0` / `#FFFDF9` / `#C86D3B`) and warm charcoal Dark (`#181512` / `#231F1B` / `#E59556`), respecting `prefers-color-scheme` with a manual override in the hamburger menu.
- **Offline Typography:** Self-hosted `Plus Jakarta Sans` WOFF2 bundled directly into `web/dist` via `@fontsource/plus-jakarta-sans` (zero external CDN requests on a LAN).
- **Controls & Motion:** Circular icon buttons (`.circle-btn`) for frequent actions, hamburger (`☰`) and overflow (`⋮`) menus for secondary/admin actions, spring-eased transitions, playing-track equalizer bars, and `prefers-reduced-motion` support.

+++
title = "Configuration Reference"
description = "Complete config.yaml reference, granular feature toggles, multi-user configuration, Argon2 passwords, and environment overrides."
weight = 2
+++

UPnPlay is configured via **YAML** (`config.yaml`), with optional `UPNPLAY_*` environment variable overrides.

## Full `config.yaml` Example

```yaml
server:
  listen_ip: "0.0.0.0"
  http_port: 8080
  ssdp_interface: "eth0"
  friendly_name: "UPnPlay"
  # icon_path: "/etc/upnplay/icon.png" # Optional server icon (PNG/JPEG/WebP) displayed in UPnP clients like WiiM
  # udn: "uuid:..." # Auto-generated and persisted in SQLite if omitted

paths:
  db_path: "/data/upnplay.sqlite"
  art_cache_dir: "/data/art-cache"
  trash_dir: "/data/trash"
  plugins_dir: "/data/plugins"
  media_folders:
    - id: "main"
      path: "/media/music"

features:
  upnp_media_server: true
  upnp_control_point: true
  playlists: true
  favorites: true
  search: true
  stream_counts: true
  transcoding: false
  deduplication: true
  plugins: true
  inotify: true
  admin_ui: true
  tag_writeback: true

ui:
  default_theme: "system" # system | light | dark
  default_view: "tiles"   # tiles | rows
  tabs:
    - "albums"
    - "artists"
    - "tracks"
    - "files"
    - "playlists"
    - "favorites"

users:
  - username: "admin"
    # Accepts EITHER a PHC Argon2 hash ($argon2id$...) OR cleartext
    password: '$argon2id$v=19$m=65536,t=3,p=4$c29tZXNhbHQ$RdescudvJCsgt3ub+b+dWRWJTmaaJObG'
    role: "admin"
    include_paths: []
    exclude_paths: []
  # - username: "partner"
  #   password: '$argon2id$v=19$m=65536,t=3,p=4$...'
  #   role: "user"
  #   include_paths:
  #     - "partner"
  #   exclude_paths: []

anonymous:
  include_paths: []
  exclude_paths: []

scanning:
  daily_scan_cron: "0 0 3 * * *"
  inotify_debounce_ms: 1500
  plugin_timeout_secs: 30
  plugin_max_concurrency: 4
  job_concurrency: 4

deduplication:
  duration_tolerance_secs: 2
  title_similarity_threshold: 0.85
  quality_tiers:
    - "lossless_compressed_cd"
    - "lossless_compressed_hires"
    - "lossless_uncompressed"
    - "lossy"

search:
  presets:
    - "latin"
    - "cyrillic"
  folding_files: []
  #  - "/etc/upnplay/search_folding/greek.yaml"
  # replacements:
  #   "ș": "s"
```

For full details on culture presets, diacritic folding, script transliteration, and writing custom YAML folding files, see the [Search & Culture Settings guide](../search/).

## Barebones Mode

Every optional feature can be toggled independently. Setting all optional flags to `false` produces a minimal **Artist → Album → Track** browser and local HTML5 audio player. The SPA fetches `GET /api/ui-config` on boot to hide disabled tabs and buttons, and the backend returns `404 Not Found` on disabled routes.

```yaml
features:
  upnp_media_server: false
  upnp_control_point: false
  playlists: false
  favorites: false
  search: false
  stream_counts: false
  transcoding: false
  deduplication: false
  plugins: false
  inotify: false
  admin_ui: false
  tag_writeback: false
```

## Users & Password Formats

UPnPlay supports multiple users (`admin`, `user`, and the built-in `anonymous` profile used by logged-out visitors and UPnP/DLNA clients), each with their own favorites, playlists, and optional `include_paths` / `exclude_paths`.

Each user's `password` supports two formats automatically:
1. **PHC Argon2 Salt+Hash (Recommended):** Any value starting with `$argon2` (e.g., `$argon2id$v=19$m=65536,t=3,p=4$<salt>$<hash>`) is verified using the `argon2` crate. Generate one with `upnplay --hash-password` (interactive hidden prompt or piped via stdin).
2. **Cleartext Password:** Any other non-empty string is verified using constant-time byte comparison (`subtle::ConstantTimeEq`). A startup warning is logged recommending migration to Argon2.

For full details—including path-filtering rules, playlist sharing, and commands to generate Argon2id hashes—see the [Users & Permissions guide](../users/).

## Environment Variable Overrides

| Variable | Overrides |
|---|---|
| `UPNPLAY_LISTEN_IP` | `server.listen_ip` |
| `UPNPLAY_HTTP_PORT` | `server.http_port` |
| `UPNPLAY_DB_PATH` | `paths.db_path` |
| `UPNPLAY_ICON_PATH` | `server.icon_path` |
| `RUST_LOG` | Log verbosity (default `info`, e.g., `upnplay=debug`) |

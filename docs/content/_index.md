+++
title = "UPnPlay"
description = "Rust-based, music-focused UPnP/DLNA MediaServer, Control Point, and warm-themed Web SPA."
sort_by = "weight"
+++

**UPnPlay** is a self-hosted music streaming server written in async Rust (Tokio + Axum + SQLite) with an embedded Svelte 5 Web SPA. It is built for personal FLAC & MP3 libraries and works out of the box with both web browsers and LAN UPnP/DLNA streamers such as WiiM.

## Key Capabilities

- **Dual Playback:** Stream directly in any browser (HTML5 Audio + Media Session API) or cast to LAN UPnP `MediaRenderer` devices as an Emby-style Control Point.
- **UPnP/DLNA MediaServer:** Exposes `ContentDirectory:1`, `ConnectionManager:1`, and `X_MS_MediaReceiverRegistrar:1` over SSDP multicast with HTTP `Range` streaming and DLNA headers.
- **Granular YAML Configuration:** Run a barebones `Artist -> Album -> Track` local player or enable playlists, favorites, search, stream counts, UPnP, plugins, deduplication, and admin tools individually.
- **Fast `xxhash64` Scanning & Two-Layer Metadata:** Early-exit `(mtime, size)` -> `xxhash64` change detection, SQLite `cached_*` vs. `override_*` latest-change-wins merging, legacy tag encoding re-scans (e.g., KOI8-R), and explicit **UTF-8 tag write-back**.
- **Album-Safe Deduplication (`.upnplay`):** Prunes duplicate files to Trash while leaving `<original_filename>.upnplay` portable placeholders so full library re-scans preserve exact CD/compilation tracklists.
- **Extensible by Design:** External CLI scanner plugins (`stdin`/`stdout` JSON), extensible `AudioFormat` codec registry, and a clean duplicate state machine for external spectrogram analyzers.

## Where to Start

- [Running & Deployment](@/getting-started/running.md) — Build from source or run with Docker (`macvlan` dedicated IPv4).
- [Configuration Reference](@/getting-started/configuration.md) — Full `config.yaml` schema, barebones mode, Argon2/cleartext admin passwords, and `SIGHUP` hot-reload.
- [Software Components](@/architecture/components.md) — Backend modules, SQLite WAL dual-pool schema, and Svelte 5 SPA internals.
- [Scanner Plugins](@/extensions/scanner-plugins.md) — Build custom metadata/art enrichment plugins in any language.

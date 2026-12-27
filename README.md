# UPnPlay

Rust-based, music-focused UPnP/DLNA server and web streaming application.

## Features

- UPnP/DLNA MediaServer and Control Point (cast to WiiM, Sonos, and other renderers)
- Web UI built with Svelte 5 (Albums, Artists, Tracks, Files, Playlists, Favorites)
- Multi-user support with per-user path filters (`include_paths` / `exclude_paths`), customizable tabs, private playlists, and shareable playlist links
- Plugin system for external metadata and cover art enrichment
- Live media folder watching, deduplication, tag writeback, and Media Session API integration (OS media controls & progress)

## Running

```bash
cp config.example.yaml config.yaml
docker compose up -d --build
```

See the [docs](docs/) directory for configuration, user permissions, tagging, and plugin guides.

## License

[MIT](LICENSE)

## Acknowledgements

- Inspired by [Emby](https://emby.media).
- Built with [axum](https://github.com/tokio-rs/axum), [tokio](https://tokio.rs), [sqlx](https://github.com/launchbadge/sqlx), [lofty](https://github.com/Serial-ATA/lofty-rs), and [Svelte 5](https://svelte.dev).
- Typography uses [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) (SIL Open Font License 1.1).
- Developed with assistance from Gemini (Helium / Neon) via Antigravity CLI in [Winc IDE](https://github.com/DEEIX-AI/Winc).

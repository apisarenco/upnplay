+++
title = "Running & Deployment"
description = "Build from source, run locally, handle OS signals, and deploy with Docker macvlan."
weight = 1
+++

## Prerequisites (Building from Source)

- **Rust** 1.85+ (tested on Rust 1.97)
- **Node.js** 22+ & **npm** (for building the embedded Svelte 5 SPA)
- **Docker** (optional, for containerized LAN deployment)

## Build & Run Locally

The Svelte 5 SPA in `web/` is compiled into `web/dist/` and embedded into the Rust binary via `rust-embed`.

```bash
# 1. Build the Web SPA
npm --prefix web install
npm --prefix web run build

# 2. Create your config from the example
cp config.example.yaml config.yaml
# Edit config.yaml: set paths.media_folders and admin.password

# 3. Run UPnPlay
cargo run --release -- --config config.yaml
```

By default, UPnPlay listens on `http://0.0.0.0:8080`. Open `http://localhost:8080` in a browser to access the Web SPA, or browse the server from any UPnP/DLNA client on your LAN.

### CLI Arguments

| Flag | Default | Description |
|---|---|---|
| `-c, --config <PATH>` | `config.yaml` | Path to the YAML configuration file. If missing, built-in defaults + environment overrides are used. |

## Signal Handling

- **`SIGHUP` (Hot-Reload):** Reloads `config.yaml` into an `ArcSwap<AppConfig>` without dropping connections. Feature flags, quality tiers, scan schedules, UI defaults, plugin settings, and admin credentials apply immediately. Changes to `server.listen_ip`, `server.http_port`, or `paths.db_path` log a warning indicating a restart is required.
- **`SIGINT` / `SIGTERM` (Graceful Shutdown):** Broadcasts UPnP `ssdp:byebye`, drains in-flight HTTP requests, stops the `inotify` watcher and async job executor, and checkpoints the SQLite WAL (`PRAGMA wal_checkpoint(TRUNCATE)`).

## Docker Deployment (Dedicated Virtual IPv4)

UPnP/DLNA discovery relies on **SSDP UDP multicast** (`239.255.255.250:1900`), which does not traverse standard Docker bridge networks. The repository includes a multi-stage `Dockerfile` and `docker-compose.yml` configured for Docker **`macvlan`**, giving the container its own dedicated LAN IPv4 address.

```bash
cp config.example.yaml config.yaml
# Edit docker-compose.yml (parent interface, subnet, ipv4_address, music volume path)
docker compose up -d --build
```

> **Linux `macvlan` Host Caveat:** By design in the Linux kernel, the Docker host itself cannot communicate directly with a `macvlan` container's IP unless a host-side macvlan shim interface is configured. Other devices on the LAN (phones, laptops, WiiM streamers) can reach it directly. If you do not need a dedicated IPv4 address, remove the `networks:` block in `docker-compose.yml` and set `network_mode: host`.

### Volume Mounts

| Container Path | Mode | Purpose |
|---|---|---|
| `/etc/upnplay/config.yaml` | `:ro` | YAML configuration file |
| `/data` | `:rw` | SQLite database, art/thumbnail cache, plugins directory, and Trash |
| `/media/music` | `:rw` | Media library (read-write is used for deduplication Trash moves, `.upnplay` placeholders, and explicit admin UTF-8 tag write-back; audio files are never modified automatically) |

### Healthcheck

The container exposes `GET /api/health` returning `200 OK` (`ok`), wired into the Dockerfile's `HEALTHCHECK`.

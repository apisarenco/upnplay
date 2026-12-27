+++
title = "HTTP API & UPnP/DLNA"
description = "REST endpoints, WebSocket events, HTTP Range streaming, UPnP MediaServer, and Control Point casting."
weight = 3
+++

## REST & WebSocket API

### Public LAN Endpoints

| Method & Path | Feature Gate | Purpose |
|---|---|---|
| `GET /api/health` | Always on | Healthcheck (`200 ok`) |
| `GET /api/ui-config` | Always on | Returns enabled `features`, filtered `tabs`, theme/view defaults, and `is_admin` |
| `GET /api/albums`, `GET /api/albums/{id}` | Always on | List/sort albums; get multi-disc album detail & other albums by album artist |
| `GET /api/artists`, `GET /api/artists/{id}`, `GET /api/artists/{id}/tracks` | Always on | List/sort artists; get top 5 tracks + albums; get full sortable artist tracks ("See All") |
| `GET /api/tracks` | Always on | List/sort tracks |
| `POST /api/tracks/{id}/played` | `stream_counts` | Increments stream count and triggers playlist collage refresh if top-7 arts changed |
| `GET /api/search?q=...` | `search` | Search artists, albums, tracks, and playlists |
| `GET /api/art/{id}?thumb=1` | Always on | Serves cached original or 400×400 thumbnail with immutable cache headers |
| `GET /stream/{track_id}` | Always on | Streams audio with HTTP `Range` (206 Partial Content), MIME, and DLNA headers; resolves `.upnplay` placeholders seamlessly |
| `POST /api/scan/refresh` | Always on | Enqueues an incremental/full library scan |
| `GET/POST /api/playlists`, `GET/PATCH/DELETE /api/playlists/{id}`, `POST /api/playlists/{id}/tracks`, `PUT .../order`, `DELETE .../tracks/{entry_id}` | `playlists` | Playlist CRUD, track ordering, and automatic 7-art collage generation |
| `GET /api/favorites`, `PUT/DELETE /api/favorites/{type}/{id}` | `favorites` | Manage favorites for tracks, albums, artists, and playlists |
| `GET /api/cast/renderers`, `POST /api/cast/{rid}/{play-queue,play,pause,next,prev,seek,volume,queue/next,queue/append}` | `upnp_control_point` | Control LAN UPnP `MediaRenderer` devices |
| `GET /api/ws` | Always on | WebSocket broadcasting `job_started`, `job_progress`, `job_completed`, `job_failed`, `library_updated`, and `cast_state_changed` |

### Admin Endpoints (Session Cookie Required)

| Method & Path | Feature Gate | Purpose |
|---|---|---|
| `POST /api/admin/login`, `POST /api/admin/logout` | `admin_ui` | Session authentication |
| `PATCH /api/admin/{tracks,albums,artists}/{id}` | `admin_ui` | Save non-destructive SQLite `override_*` edits |
| `POST /api/admin/{tracks,albums,artists,playlists}/{id}/art` | `admin_ui` | Multipart custom art upload |
| `POST /api/admin/{tracks,albums}/{id}/rescan-encoding` | `admin_ui` | Re-parse legacy non-UTF-8 tags and persist encoding override |
| `POST /api/admin/{tracks,albums,artists}/{id}/write-tags` | `admin_ui` & `tag_writeback` | Write displayed UTF-8 tags + art to disk and sync SQLite |
| `GET /api/admin/duplicates`, `POST /api/admin/duplicates/{group_id}/{dismiss,mark-strong,prune}` | `admin_ui` & `deduplication` | Review, confirm, dismiss, or prune duplicate groups |

## UPnP/DLNA MediaServer

When `features.upnp_media_server: true`:
- **SSDP Multicast (`239.255.255.250:1900`):** Announces `ssdp:alive` on startup and every 10 minutes, responds to `M-SEARCH`, and sends `ssdp:byebye` on shutdown.
- **Device & Service XML:** `/upnp/device.xml`, `/upnp/ContentDirectory.xml`, `/upnp/ConnectionManager.xml`, `/upnp/MediaReceiverRegistrar.xml`.
- **Server Icon:** When `server.icon_path` is configured, `/upnp/device.xml` advertises DLNA-standard 48×48 and 120×120 PNG icons in `<iconList>`, served dynamically at `/upnp/icon/48.png` and `/upnp/icon/120.png`.
- **SOAP Control:** `/upnp/control/ContentDirectory` (`Browse`, `Search`, `GetSearchCapabilities`, `GetSortCapabilities`, `GetSystemUpdateID`), `/upnp/control/ConnectionManager`, and `/upnp/control/MediaReceiverRegistrar`.
- **Virtual Browse Tree:** Root (`0`) exposes `Albums`, `Artists`, `Tracks`, plus `Playlists` and `Most Played` when enabled.

## UPnP Control Point (Casting)

When `features.upnp_control_point: true`, the SSDP task periodically sends `M-SEARCH` for `urn:schemas-upnp-org:device:MediaRenderer:1`, fetches discovered renderer device XMLs, extracts `AVTransport` and `RenderingControl` URLs, and exposes them in the Web SPA's Cast Picker.

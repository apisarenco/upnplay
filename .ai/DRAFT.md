# UPnPlay

Rust-based, music-focused **UPnP/DLNA** server and web streaming application.

---

## Architecture Overview

UPnPlay exposes two complementary surfaces backed by a single Rust service and SQLite library:

1. **UPnP/DLNA MediaServer (`ContentDirectory:1`, `ConnectionManager:1`, optional `X_MS_MediaReceiverRegistrar`):**
   - Discovered on the LAN via SSDP multicast (`239.255.255.250:1900`) with a persistent UDN (UUID), friendly name, and icon.
   - Exposes a clean virtual browse tree (Albums, Artists, Album Artists, Tracks, Playlists, Favorites, Most Played, Recently Added, Folders) and supports `ContentDirectory::Search` and `SortCriteria`.
   - Serves audio over HTTP with `Range` request support (seeking), accurate MIME types, and DLNA headers (`DLNA.ORG_OP`, `DLNA.ORG_FLAGS`).
2. **Web SPA (Streaming + UPnP Control Point + Admin Management):**
   - Delivers the custom Emby/WiiM-inspired streaming layout, transitions, search, queue, playlists, and favorites.
   - **Dual Playback Mode (like Emby):**
     - **Local Browser Playback:** Streams audio via HTML5 Audio (with Media Session API for lock-screen/media-key controls, gapless queuing where supported, and optional on-the-fly transcoding when the browser cannot decode a format natively).
     - **UPnP Control Point (Casting):** Discovers UPnP `MediaRenderer` devices on the LAN (e.g., WiiM streamers) and controls playback (`AVTransport`, `RenderingControl`), queue progression, seek, and volume directly from the SPA.
   - **Authentication Model:** Browsing, streaming, playlists, favorites, and playback are **unauthenticated** on the LAN (single shared household library). Administrative actions (metadata edits, art uploads, encoding re-scans, duplicate pruning, and admin settings) are hidden behind an **admin login** configured server-side.

---

## Features

### Friendly Layout for Streaming (Web SPA)

Similar to Emby's WiiM layout, responsive across mobile (2-column tile grid) and desktop viewports.

#### UI/UX Design Language
- **Color Palette & Themes (Warm Light & Dark):**
  - Follows system preference (`prefers-color-scheme`) by default, with a manual **Light / Dark / System** toggle in the hamburger menu (persisted in `localStorage`).
  - **Light Theme (Warm Pastel):** Avoids stark `#FFFFFF`. Uses a warm alabaster/cream canvas (e.g., `#FAF6F0`), soft warm ivory elevated surfaces (`#FFFDF9` / `#F3ECE1`), subtle warm borders (`#E6DDD0`), deep warm espresso primary text (`#26201B`), muted warm taupe secondary text (`#6E6257`), and a warm terracotta/amber accent (`#C86D3B`) with soft peach hover/active tints (`#F4E3D3`).
  - **Dark Theme (Warm Charcoal):** Avoids harsh `#000000`. Uses a deep warm charcoal/espresso canvas (e.g., `#181512`), warm dark umber elevated surfaces (`#231F1B` / `#2C2722`), subtle warm hairlines (`#38312A`), warm off-white primary text (`#F4EDE4`), warm stone secondary text (`#A89D91`), and a warm amber/apricot accent (`#E59556`).
- **Typography:**
  - Explicit geometric/humanist sans-serif font: **`Plus Jakarta Sans`** (self-hosted WOFF2 bundled with the SPA so the app runs fully offline on a LAN, with `system-ui, -apple-system, sans-serif` fallback).
  - Clear weight hierarchy: bold (`700`) for headers and `1.5x` item titles; thin/light (`300`–`400`) for metadata sub-lines.
  - Tabular numerals (`font-variant-numeric: tabular-nums`) for track numbers, durations, years, bitrates, and counts.
- **Controls & Action Hierarchy:**
  - **Circular (Round) Buttons (`border-radius: 9999px`)** for frequent actions: Play (primary accent fill), Pause, Shuffle, Next/Prev, Add to Queue, Add to Playlist, Favorite toggle, Cast/Renderer Picker, View Toggle (Tiles/Rows), and Back navigation.
  - **Hamburger & Overflow Menus (`☰` / `⋮`)** for less-frequent actions: library refresh, theme switcher, tab customization, sort options, admin login/logout, duplicate review, and per-item secondary/admin actions.
- **Animated Transitions & Motion:**
  - Smooth spring-eased transitions (`200–300ms`, custom cubic-bezier) across screen navigations (shared-element art morph / subtle fade-slide between Main, Artist, Album, and Playlist views).
  - Animated active-tab indicator slide, tile/row layout crossfade, slide-up Now Playing / Queue drawer, tactile circular button press feedback (`scale(0.94)`), and the static animated equalizer bars behind the currently playing track title.
  - Honors `prefers-reduced-motion: reduce` by falling back to minimal opacity fades or instant switches.

#### Global Screen Controls
- **Header / Bulk Actions** (circular icon buttons acting on all visible content in the current view):
  - *Play*, *Shuffle*, *Add to queue*, *Add to playlist*.
- **Search:** Global search bar filtering Artists, Albums, Tracks, and Playlists.
- **Sort:** Sortable by any field displayed on the current tab/view, plus **number of streams** (ascending/descending):
  - *Albums:* Title, Album Artist, Year, Number of Streams, Recently Added.
  - *Artists:* Name, Album Count, Track Count, Number of Streams.
  - *Tracks:* Title, Artist, Album, Year, Duration, Format/Bitrate, Number of Streams.
  - *Playlists:* Title, Track Count, Total Duration, Number of Streams.
- **Hamburger Menu (`☰`):** *Refresh* (triggers incremental library scan with progress indicator), *Theme (Light / Dark / System)*, *Customize tabs*, *Admin Login / Logout*, *Duplicates* (when authenticated as admin).

#### Persistent Player Bar & Queue View
- **Mini-Player Bar** docked at the bottom when a track is loaded: art thumbnail, title/artist, play/pause, next/prev, progress bar, **Cast / Renderer Picker** (This Browser vs. discovered UPnP `MediaRenderer`s), and button to open the full **Now Playing / Queue** view.
- **Queue View:** Shows current track, scrubber, volume, repeat/shuffle toggles, and reorderable/removable upcoming queue.

#### Item Context Menu (Row & Tile)
- *Play next*
- *Play last*
- *Add to favorites* / *Remove from favorites*
- *Add to playlist*
- *View Artist* (omitted on Artist items)
- *View Album* (shown on Track items)
- *(Admin only)* *Edit metadata*, *Upload art*, *Re-scan encoding*, *Write tags to file* (on Artist, Album, or Track), *Inspect duplicates* (if flagged)

---

#### UI Elements

##### Album Tile
- Square album art, sized to fit 2 per row on mobile.
- Under the art, left-aligned:
  1. **Title** (1.5x size, bold)
  2. Album artist name (thin text)
  3. Year (thin text)

##### Artist Tile
- Circular artist photo, sized to fit 2 per row on mobile.
- Under the photo, centered:
  1. **Artist name** (1.5x size, bold)
  2. Number of albums (thin text)
  3. Number of tracks (thin text)

##### Playlist Tile
- Square playlist art, sized to fit 2 per row on mobile.
- If custom playlist art is not set, compile and cache a collage from the **up to 7 most-streamed tracks** with **distinct art** in that playlist:
  - 2x2 grid where positions 1–3 hold the top 3 distinct track/album arts, and position 4 is a nested 2x2 grid holding the next 4 distinct arts.
  - **Edge cases:**
    - Tie-breaker when tracks have equal (or 0) streams: playlist track order.
    - Fewer than 7 distinct arts: fill available slots cleanly (1 art = full square; 2–4 arts = simple 2x2 grid; 5–6 arts = nested 2x2 with placeholder/repeated tile for empty sub-slots; 0 arts = default icon).
    - Cache invalidation: regenerated asynchronously when playlist membership changes or when the top-7 distinct art set changes due to stream counts.
- Under the art, left-aligned:
  1. **Playlist title** (1.5x size, bold)
  2. `Number of tracks | Total duration` (thin text)

##### Album Row
- Small square album art with rounded corners on the left; the 3 detail lines from Album Tile to its right.

##### Artist Row
- Small circular artist photo on the left; the 3 detail lines from Artist Tile to its right.

##### Playlist Row
- Small square playlist art with rounded corners on the left; the 2 detail lines from Playlist Tile to its right.

##### Track Row
- Small square album art (or track-specific art if available) with rounded corners on the left, and to its right:
  1. **Title** (1.5x size, bold)
  2. `Artist | Album | Year`
  3. `Length (mm:ss), format (e.g. FLAC), bitrate / sample rate`
- **Playing Indicator:** The currently playing track is highlighted and displays a static (non-audio-reactive) animated equalizer bars overlay in the background of the title.
- **Duplicate Indicator (Admin / optional badge):** Tracks that belong to a duplicate group display a subtle duplicate badge.

---

#### Screens

##### Main Screen
- **Customizable Tabs** above the layout (configurable list and order): `Albums`, `Artists`, `Tracks`, `Playlists`, `Favorites`.
- **View Toggle:** Switch between large **Tiles** and compact **Rows** per tab.
- **Art Delivery:** Art metadata/hashes/paths are tracked in SQLite; actual image files and resized thumbnails (for mobile grids vs. detail headers) are stored on the filesystem cache and served over HTTP with immutable cache headers.

##### Artist View
- **Header:** Artist photo, Artist name (large text), and sub-line with number of tracks and total duration.
- **Top Tracks:** Top 5 tracks by stream count (track rows), with a **"See All"** button to the right of the heading that expands or navigates to the full **Artist Tracks View** (all tracks by that artist, sortable).
- **Albums:** 2xN grid of Album Tiles for that artist.

##### Album View
- **Header:** Album art, Album title (large text), and sub-line with Album Artist name, year, number of tracks, and total duration.
- **Track List:**
  - Skips the per-row thumbnail image; shows **track number** on the left, followed by **Title**, duration, format/bitrate, playing animation, and duplicate badge.
  - On multi-artist/compilation albums (where track artist differs from album artist), shows the track artist under the title.
  - **Multi-Disc Support:** If the album has multiple discs, renders a disc header above each disc's tracks (e.g., `Disc 1 — Music for Loving` from George Michael's 2-CD compilation, using disc subtitle tags when present).
- **More from Artist:** At the bottom, shows other albums by the same **Album Artist** in a 2xN Album Tile grid (omitted for `Various Artists` compilations).

##### Playlist View
- **Header:** Playlist art, Playlist title (large text), and sub-line with number of tracks and total duration.
- **Management:** Create, rename, delete playlists; reorder tracks via drag/controls; remove tracks from playlist.
- **Track List:** Standard Track Rows.

##### Favorites View
- Dedicated tab/view listing favorited Tracks, Albums, Artists, and Playlists (filterable by type).

---

#### Button & Action Behavior Specification (Front-End & Back-End)

On startup, the SPA fetches `GET /api/ui-config` to receive enabled feature flags, configured tabs, and defaults. Any button or tab gated by a disabled feature flag is omitted from the UI, and its corresponding back-end endpoints reject requests (`404 Not Found` / `403 Forbidden`).

##### Global & Bulk Screen Actions
| Control | Type / Gate | Front-End Behavior | Back-End Behavior |
|---|---|---|---|
| **Play** | Circular button (accent) | Resolves the current view's visible track list (in current sort order), replaces the active playback queue, starts playing track 0 on the active target (Browser HTML5 Audio or selected UPnP `MediaRenderer`), and highlights the playing track. | `GET /api/.../tracks` (if not already loaded) to resolve ordered track IDs; streams audio via `GET /stream/:track_id` (supporting `Range` requests) or sends `SetAVTransportURI` + `Play` SOAP commands to the selected UPnP `MediaRenderer`. |
| **Shuffle** | Circular button | Resolves the current view's visible track list, applies Fisher–Yates shuffle, replaces the active queue, enables shuffle state, and starts playing track 0. | Same stream / UPnP `AVTransport` dispatch as **Play**. |
| **Add to queue** | Circular button | Appends all visible tracks in the current view to the end of the active queue and shows a brief toast confirmation. | If casting via UPnP Control Point, updates the server-managed renderer queue (`POST /api/cast/:renderer_id/queue/append`); for browser playback, pure client-side queue update. |
| **Add to playlist** | Circular button (`features.playlists`) | Opens a playlist picker modal (existing playlists + "New playlist" input) and submits the visible track IDs. | `POST /api/playlists/:id/tracks` (or `POST /api/playlists` then add tracks) inserts rows into `playlist_tracks` in SQLite and enqueues an async playlist-collage regeneration job. |
| **Search** | Input bar (`features.search`) | Debounces input (`~200ms`), queries backend, and renders grouped results (Artists, Albums, Tracks, Playlists) with animated transition. | `GET /api/search?q=...` executes indexed SQLite `FTS5` / normalized `LIKE` query across displayed (effective override + cached) metadata. |
| **Sort** | Dropdown / Overflow menu | Updates active sort field & direction, persists per-tab preference locally, and re-fetches or re-sorts the list with smooth transition. | `GET /api/{albums,artists,tracks,playlists}?sort=<field>&dir=<asc\|desc>` returns ordered results using SQLite indexes (respecting `features.stream_counts` for stream-count sorting). |
| **View Toggle (Tiles / Rows)** | Circular button | Crossfades the list between 2-column Tiles and compact Rows; persists preference per tab in `localStorage`. | None (pure front-end state). |
| **Back** | Circular button | Pops navigation history with reverse animated transition back to previous screen (restoring scroll position). | None (pure front-end navigation). |
| **See All (Artist View)** | Text/pill button | Navigates with animated transition to the Artist Tracks view showing all tracks by that artist. | `GET /api/artists/:id/tracks` returns the full sortable track list for that artist. |

##### Player Bar & Queue Controls
| Control | Type / Gate | Front-End Behavior | Back-End Behavior |
|---|---|---|---|
| **Play / Pause** | Circular button (accent) | Toggles playback immediately (optimistic icon swap) and updates playing-track equalizer bar animation. | Browser mode: toggles HTML5 Audio element. Cast mode: `POST /api/cast/:renderer_id/play` or `/pause` sends UPnP `AVTransport::Play` / `Pause` and broadcasts updated state over WebSocket/SSE. |
| **Next / Previous** | Circular buttons | Advances to next track in queue (or restarts current track if >3s elapsed on Previous, otherwise goes to previous track). | Browser mode: loads next/prev `/stream/:track_id`. Cast mode: `POST /api/cast/:renderer_id/next` or `/prev` updates queue cursor and sends `SetAVTransportURI` + `Play`. |
| **Scrubber / Seek** | Slider | Optimistically moves playhead while dragging; commits target position on release. | Browser mode: seeks HTML5 Audio (triggers HTTP `Range` request to `/stream/:track_id`). Cast mode: `POST /api/cast/:renderer_id/seek` sends UPnP `AVTransport::Seek`. |
| **Volume / Mute** | Slider + Circular button | Adjusts output volume and mute state smoothly (throttled updates while dragging). | Browser mode: adjusts HTML5 Audio volume. Cast mode: `POST /api/cast/:renderer_id/volume` sends UPnP `RenderingControl::SetVolume` / `SetMute`. |
| **Cast / Renderer Picker** | Circular button (`features.upnp_control_point`) | Opens popover listing "This Browser" and discovered LAN UPnP `MediaRenderer`s; switching transfers current track, position, and queue to the chosen target. | `GET /api/cast/renderers` returns live SSDP-discovered renderers; `POST /api/cast/select` transfers playback state and begins polling/subscribing to renderer `AVTransport` events, pushed to SPA via WebSocket/SSE. |
| **Queue Drawer / Reorder / Remove** | Circular button + drag/remove controls | Slides up the Now Playing & Queue sheet; allows dragging items to reorder or removing items from queue. | Browser mode: local state. Cast mode: `PUT /api/cast/:renderer_id/queue` updates the server-held renderer queue. |
| **Stream Count Threshold (Automatic)** | Playback event (`features.stream_counts`) | Once a track plays past 30s or 50% duration, sends a single scrobble/play event for that playback session. | `POST /api/tracks/:id/played` increments stream count in SQLite and, if the track belongs to any playlist whose top-7 art set changed, enqueues collage regeneration. |

##### Item Context Menu (`⋮`) & Quick-Item Actions
| Control | Type / Gate | Front-End Behavior | Back-End Behavior |
|---|---|---|---|
| **Play next** | Context menu item | Inserts the track (or all tracks of the album/artist/playlist) immediately after the currently playing track in the queue; shows toast. | Browser mode: local queue insert. Cast mode: `POST /api/cast/:renderer_id/queue/next` updates renderer queue. |
| **Play last** | Context menu item | Appends the item's track(s) to the end of the queue; shows toast. | Browser mode: local queue append. Cast mode: `POST /api/cast/:renderer_id/queue/append`. |
| **Add / Remove Favorite** | Circular button & Context menu (`features.favorites`) | Optimistically toggles heart icon state. | `PUT /api/favorites/:entity_type/:id` or `DELETE /api/favorites/:entity_type/:id` updates the `favorites` table in SQLite. |
| **Add to playlist** | Context menu (`features.playlists`) | Opens playlist picker modal for the selected track/album/artist. | `POST /api/playlists/:id/tracks` inserts track(s) in SQLite and enqueues collage regeneration if needed. |
| **View Artist** | Context menu | Navigates with animated transition to the Artist View. | `GET /api/artists/:id` fetches artist details, top 5 tracks, and albums. |
| **View Album** | Context menu (tracks only) | Navigates with animated transition to the Album View, optionally highlighting the source track. | `GET /api/albums/:id` fetches album details, multi-disc tracklist, and other albums by the album artist. |

##### Playlist Management Controls (`features.playlists`)
| Control | Type / Gate | Front-End Behavior | Back-End Behavior |
|---|---|---|---|
| **Create / Rename / Delete Playlist** | Circular `+` / Overflow menu | Opens modal or confirmation dialog; updates playlist list on success. | `POST /api/playlists`, `PATCH /api/playlists/:id`, `DELETE /api/playlists/:id` mutates SQLite and removes cached collage art on delete. |
| **Reorder / Remove Track in Playlist** | Drag handle / Remove button | Optimistically reorders or removes row in Playlist View. | `PUT /api/playlists/:id/tracks/order` or `DELETE /api/playlists/:id/tracks/:entry_id` updates positions in SQLite and enqueues collage regeneration if top-7 arts changed. |

##### Hamburger Menu (`☰`) & Admin Actions
| Control | Type / Gate | Front-End Behavior | Back-End Behavior |
|---|---|---|---|
| **Refresh** | Hamburger menu | Triggers scan and shows live progress indicator (subscribed via WebSocket/SSE); refreshes current view when scan completes. | `POST /api/scan/refresh` enqueues an incremental library scan job in the async job executor and streams progress events. |
| **Theme (Light / Dark / System)** | Hamburger menu | Immediately swaps CSS theme tokens and persists selection in `localStorage`. | None (pure front-end state). |
| **Customize Tabs** | Hamburger menu | Opens tab visibility/order modal (filtered to enabled features) and saves order in `localStorage`. | None (uses server defaults from `GET /api/ui-config` unless overridden locally). |
| **Admin Login / Logout** | Hamburger menu (`features.admin_ui`) | Opens login dialog (username + password); on success reveals admin actions across the UI. Logout clears admin state. | `POST /api/admin/login` verifies credentials against YAML config (Argon2 or constant-time cleartext), sets HTTP-only `SameSite=Lax` session cookie. `POST /api/admin/logout` revokes session. |
| **Edit Metadata** | Admin context menu (`features.admin_ui`) | Opens metadata editor form pre-filled with effective displayed values; saves and updates UI optimistically. | `PATCH /api/admin/{artists,albums,tracks}/:id` writes changed fields into the **web UI override** columns/table in SQLite (leaving cached tags and audio files untouched). |
| **Upload Art** | Admin context menu (`features.admin_ui`) | Opens file picker/cropper; uploads image and refreshes art cache-busted URL. | `POST /api/admin/{artists,albums,tracks,playlists}/:id/art` validates image, stores original + resized thumbnails in `art_cache_dir`, records admin-override art hash/path in SQLite. |
| **Re-scan Encoding** | Admin context menu (`features.admin_ui`) | Opens encoding selector (e.g., KOI8-R, Windows-1251, Shift-JIS, GBK, ISO-8859-2); shows spinner until re-parsed metadata arrives. | `POST /api/admin/{tracks,albums}/:id/rescan-encoding` persists the encoding override in SQLite, enqueues an encoding re-scan job to re-read legacy tags, updates cached tags, and notifies SPA via WebSocket/SSE. |
| **Write Tags to File** | Admin context menu (`features.admin_ui` & `features.tag_writeback`) | Shows confirmation dialog summarizing how many physical files (and `.upnplay` placeholders) will be updated; displays progress/result toast. | `POST /api/admin/{artists,albums,tracks}/:id/write-tags` enqueues a tag-write job that writes all displayed metadata + art into audio files as **UTF-8** (and updates `.upnplay` metadata for placeholders), recomputes `mtime`/`size`/`xxhash64`, updates cached tags in SQLite, and clears synced overrides. |
| **Inspect / Prune / Dismiss Duplicates** | Hamburger menu & Admin context menu (`features.admin_ui` & `features.deduplication`) | Opens duplicate group comparison modal showing quality tier, metadata score, and file paths; lets admin pick winner, dismiss false positive, or click **Prune**. | `GET /api/admin/duplicates` lists groups; `POST /api/admin/duplicates/:group_id/dismiss` marks `dismissed`; `POST /api/admin/duplicates/:group_id/prune` moves losing files to `trash_dir`, creates `<original_filename>.upnplay` placeholders, migrates SQLite references to the winner, and updates group status. |

---

### Admin Management Options

When viewed in a browser and authenticated as an admin (server-side configured username + password in either **cleartext** or standard PHC **Argon2 salt+hash**, HTTP-only session cookie):

- **Two-Layer Metadata Overrides (SQLite) & Latest-Change-Wins:**
  - Edit titles of songs, albums, and artists (plus album artist, year, track/disc numbers, disc subtitles).
  - Upload custom art for tracks, albums, artists, and playlists.
  - **Storage & Merge Semantics:** SQLite stores the **unmodified cached tags** (as last parsed from each audio file) separately from **web UI overrides**. By default, edits made in the web UI do not modify audio files on disk.
  - If a file is later modified externally (detected via `mtime`, `size`, and `xxhash64`), the scanner re-parses its tags and diffs each field against the cached tags:
    - Any tag field that **changed** in the file supersedes the cached tag *and* clears/overrides any older web UI override for that field (**latest change wins**).
    - Any tag field that did **not** change in the file preserves the existing web UI override.
- **Write Tags to File (Explicit Admin Action):**
  - Available on **Artist**, **Album**, and **Track** items to explicitly overwrite the underlying audio file(s)' embedded tags with all currently displayed values that fit into audio tags (title, artist, album, album artist, year, track/disc numbers, disc subtitles, embedded album/track art, etc.).
  - Always writes tags encoded as **UTF-8** (e.g., ID3v2.4 UTF-8, Vorbis Comments, MP4 UTF-8), even if the original file used a legacy encoding such as KOI8-R, Windows-1251, or Shift-JIS.
  - After writing, immediately updates the **cached tags**, `mtime`, `size`, and `xxhash64` in SQLite and clears the now-synced web UI overrides for those fields so subsequent scans treat the file as up to date.
  - For `.upnplay` placeholder tracks, updates the placeholder's stored album-contextual metadata (leaving the target audio file's own album tags untouched unless explicitly invoked on the target track).
- **Tag Encoding Re-Scan:**
  - For legacy non-UTF-8 tags (e.g., ID3v1 / ID3v2.3 Latin-1 frames containing KOI8-R, Windows-1251, Shift-JIS, GBK, ISO-8859-2, etc.), admins can trigger a re-scan of a file or album using a selected character encoding.
  - The chosen encoding override is persisted per file/album in SQLite so future rescans decode it consistently (until superseded by a UTF-8 tag write).
- **Duplicate Review & Pruning:**
  - Dedicated view/modal to inspect duplicate groups side-by-side (metadata completeness score, audio quality tier, file paths), override the auto-selected winner, dismiss false positives, or execute pruning.

---

### Media Scanning & Library Model

#### Media Folders & Identity
- Multiple root media folders can be configured, each with a stable `<media_folder_id>` (e.g., `main`, `vinyl-rips`).
- Tracks are linked to physical files (or `.upnplay` placeholders) in SQLite. To detect modifications efficiently during periodic scans and preserve stream counts, playlists, favorites, and overrides across renames/moves while the server is offline, the scanner stores file `size`, `mtime`, inode, and **`xxhash64`**:
  - **Early-Exit Scan Check:** If both `mtime` and `size` match SQLite, skip the file immediately without reading its contents.
  - **Content Verification:** If `mtime` or `size` changed, compute `xxhash64` and compare it to the stored hash. If `xxhash64` is unchanged, update `mtime` and exit early; if `xxhash64` changed, re-parse tags and apply the field-level **latest-change-wins** diff against the cached tags in SQLite.
- **Art Precedence:** Admin-uploaded art > Scanner plugin art > Folder art (`cover.*`, `folder.*`, `front.*`) > Embedded audio tag art.
- **Stream Counting:**
  - Exact play events from the Web SPA and UPnP Control Point (e.g., counted once a track plays past 30s or 50% duration).
  - Heuristic counting for external UPnP clients (debounced per client IP + track once initial bytes/threshold are streamed, ignoring duplicate range/probe requests).

#### Live Watching (`inotify`) + Periodic Reconciliation
- Uses Rust's `notify` crate (`inotify` on Linux) to watch configured media folders for creations, modifications, renames, and deletions.
  - Scans files on `IN_CLOSE_WRITE` (with debounce) to avoid reading partially copied files.
  - Pairs `IN_MOVED_FROM` / `IN_MOVED_TO` events to handle renames without losing metadata.
- Because `inotify` is subject to Linux `fs.inotify.max_user_watches` limits and does not receive remote events on network mounts (NFS/SMB), live watching acts as a best-effort fast path backed by:
  - A **scheduled daily reconciliation scan** (configurable cron/interval).
  - Manual **Refresh** from the UI hamburger menu.

---

### Deduplication & `.upnplay` Placeholders

#### Detection Pipeline
Duplicate groups follow an explicit state machine: `candidate -> weak -> strong | dismissed`.

1. **Candidate Detection:** Tracks with the same normalized artist (case-insensitive, ignoring leading "The" / punctuation / `feat.` variations) and matching duration within a configurable tolerance (default **`±2 seconds`** to account for encoder padding/trimming) are flagged as `candidate` duplicates.
2. **Weak Duplicates:** Candidates whose normalized lowercase titles are sufficiently similar (configurable Levenshtein distance / similarity ratio) are promoted to `weak` duplicates.
3. **Strong Duplicates (External Hook — Out of Scope for v1):** Weak duplicates are exposed via SQLite state / CLI / API so an external spectrogram analysis binary can compare audio content and mark confirmed matches as `strong` duplicates (or `dismissed` if distinct, e.g., live vs. studio). Admins can also manually confirm or dismiss pairs in the UI.

#### Winner Selection (Ranking)
1. **Audio Quality Tiers** (configurable order; primary supported formats are **FLAC** and **MP3**, designed via an extensible codec enum/registry so additional formats can be added cleanly later):
   - **Tier 1:** Lossless compressed at CD quality — **44.1 kHz @ 16-bit** (FLAC; extensible to ALAC/WavPack).
   - **Tier 2:** Lossless compressed at higher quality — >44.1 kHz or 24-bit (Hi-Res FLAC).
   - **Tier 3:** Lossless uncompressed at ≥44.1 kHz @ 16-bit (extensible to WAV/AIFF).
   - **Tier 4:** Lossy, ranked by codec & bitrate (MP3, higher bitrate preferred; extensible to Opus/AAC/Vorbis).
2. **Metadata Completeness** (tie-breaker or configurable weight):
   - Ranked by number of matched scanner plugins, followed by the number of populated metadata attributes.

#### Pruning & `.upnplay` Placeholder Symlinks
When an admin prunes a duplicate group (acting on `strong` duplicates by default, or manually confirmed `weak` duplicates):

1. **Move to Trash:** Each losing audio file is moved to the configured Trash directory at:
   `<trash_dir>/<media_folder_id>/<original_relative_path>`
   - If the Trash path already exists, append a UTC timestamp suffix to avoid overwriting.
   - If Trash is on a different filesystem (`EXDEV`), fall back to copy + `fsync` + unlink.
   - Files in Trash are **never** automatically deleted by UPnPlay.
2. **Create `.upnplay` Placeholder:** In the exact directory of each pruned file, UPnPlay writes `<original_filename>.upnplay` (e.g., `05 - Track.mp3.upnplay`).
   - Acts as a portable metadata-preserving symlink (JSON format) containing:
     - Target file pointer: `target_media_folder_id`, `target_relative_path`, and `target_xxhash64`.
     - Original album-contextual metadata: `album`, `album_artist`, `disc_number`, `disc_subtitle`, `track_number`, `title`, `artist`, `year`.
   - **Why:** If the library is ever re-scanned from scratch, the scanner reads `.upnplay` files, resolves audio data (stream, duration, codec, bitrate) from the target file, and reconstructs the original album's exact CD tracklist—keeping compilations and multi-release albums completely intact even though the duplicate audio file was moved to Trash.
   - If a target file is later moved, the scanner can re-link via `target_xxhash64`; if deleted, the placeholder is flagged as dangling in the admin UI.
3. **Database Reference Migration:** All references (playlists, favorites, stream counts) pointing to pruned tracks are merged/redirected to the surviving canonical track/file.

---

### Scanner Plugins

Any executable in the configured plugin directory supporting the following CLI contract is loaded as a plugin:

#### 1. Capability Discovery
```
./<plugin> --json --info
```
Returns JSON on `stdout`:
- `name`: Plugin identifier
- `version`: Semver string (used to detect plugin upgrades and re-run enrichment)
- `capabilities`: Array of supported entity scopes (`album`, `track`, `artist`, `file`)

#### 2. Metadata Query
```
./<plugin> --json --query
```
- **Transport:** Query JSON is passed via **`stdin`** and response JSON is read from **`stdout`** (avoiding Linux `execve` `E2BIG` 128 KiB CLI argument limits). `stderr` is captured for structured logging.
- **Input Payload:** All known upstream information: relative file/directory path, media folder ID, parsed tags, track duration, album track count and tracklist (for album/track queries), and optional art references as **local cached file paths + MIME type** (e.g., `image/jpeg`, `image/webp`) rather than base64 CLI arguments.
- **Evaluation Order:** **`album -> track`** (with `artist` evaluated independently or after album resolution). Evaluating albums first allows plugins (e.g., MusicBrainz, Discogs) to disambiguate the exact release using the full tracklist and durations before enriching individual tracks, and handles `Various Artists` compilations cleanly.
- **Safety & Reliability:** Enforced per-invocation timeout, configurable max concurrency, non-zero exit isolation, and plugin result caching keyed by `(entity_hash, plugin_name, plugin_version)`.

---

## Configuration (`config.yaml`)

UPnPlay is configured via a **YAML** file (e.g., `/etc/upnplay/config.yaml`, overridable via `--config` flag or `UPNPLAY_*` environment variables). The configuration is granular so deployments can run anything from a **barebones `artist -> album -> track` + local playback** setup to the full UPnP/DLNA, plugin, and deduplication suite.

```yaml
server:
  listen_ip: "0.0.0.0"
  http_port: 8080
  ssdp_interface: "eth0"          # Interface for UPnP SSDP multicast
  friendly_name: "UPnPlay"
  # icon_path: "/etc/upnplay/icon.png" # Optional server icon (PNG/JPEG/WebP) served as 48x48 & 120x120 PNG in UPnP <iconList>
  # udn: "uuid:..."               # Auto-generated and persisted in SQLite if omitted

paths:
  db_path: "/data/upnplay.sqlite"
  art_cache_dir: "/data/art-cache"
  trash_dir: "/data/trash"
  plugins_dir: "/data/plugins"
  media_folders:
    - id: "main"
      path: "/media/music"
    - id: "vinyl"
      path: "/media/vinyl-rips"

# Granular feature toggles. Setting all optional flags to false yields a
# barebones Artist -> Album -> Track browser and local audio player.
features:
  upnp_media_server: true         # UPnP/DLNA MediaServer + SSDP discovery
  upnp_control_point: true        # Cast from Web SPA to UPnP MediaRenderers (e.g. WiiM)
  playlists: true                 # Playlists tab, playlist CRUD, 7-art collages
  favorites: true                 # Favorites tab & favorite buttons
  search: true                    # Global search bar & ContentDirectory::Search
  stream_counts: true             # Track play counts, Top 5 tracks, sort by streams
  transcoding: false              # On-the-fly transcoding for unsupported browser/client codecs
  deduplication: true             # Duplicate detection, badges, review UI, .upnplay pruning
  plugins: true                   # Execute external scanner plugins from paths.plugins_dir
  inotify: true                   # Live filesystem watching via inotify
  admin_ui: true                  # Admin login & metadata/art/encoding management
  tag_writeback: true             # Explicit "Write tags to file" (UTF-8) admin action

ui:
  default_theme: "system"         # system | light | dark
  default_view: "tiles"           # tiles | rows
  tabs:                           # Initial tab list & order (filtered by enabled features)
    - "albums"
    - "artists"
    - "tracks"
    - "playlists"
    - "favorites"

admin:
  username: "admin"
  # Accepts EITHER a standard PHC Argon2 salt+hash (auto-detected by "$argon2" prefix)
  # OR a cleartext password (verified in constant time; logs a startup warning recommending Argon2).
  password: "$argon2id$v=19$m=65536,t=3,p=4$c29tZXNhbHQ$RdescudvJCsgt3ub+b+dWRWJTmaaJObG"

scanning:
  daily_scan_cron: "0 3 * * *"    # Daily reconciliation scan
  inotify_debounce_ms: 1500
  plugin_timeout_secs: 30
  plugin_max_concurrency: 4
  job_concurrency: 4

deduplication:
  duration_tolerance_secs: 2
  title_similarity_threshold: 0.85
  quality_tiers:
    - "lossless_compressed_cd"     # 44.1 kHz @ 16-bit (FLAC, ALAC, WavPack)
    - "lossless_compressed_hires"  # >44.1 kHz or 24-bit (FLAC, ALAC, WavPack, DSD)
    - "lossless_uncompressed"      # WAV, AIFF >= 44.1 kHz @ 16-bit
    - "lossy"                      # Opus > AAC > Vorbis > MP3, bitrate-weighted
```

---

## Technical Implementation

- **Backend:** Rust with **Tokio** async runtime (HTTP/SPA/UPnP server via `axum`/`hyper`, SSDP/UPnP networking, audio tag reading & UTF-8 writing via `lofty`, fast file hashing via `xxhash-rust` (`xxhash64`), image resizing/collage generation via `image`).
- **Database:** **SQLite** in `WAL` mode with `busy_timeout`, embedded schema migrations, and a serialized writer / connection pool pattern for concurrent async tasks.
- **Frontend:** Web SPA with animated screen/view transitions, embedded into the Rust binary (or served from static assets), communicating over REST + WebSocket/SSE for live playback state, renderer discovery, and scan progress.
- **Async Job Executor:** Persistent/observable background job queue with configurable concurrency limits. Job types:
  - Full library reconciliation scan (default: once per day, configurable)
  - Incremental `inotify` event processor
  - Scanner plugin enrichment pipeline
  - Duplicate candidate / weak-duplicate detection pass
  - Thumbnail & playlist 7-art collage generation
  - Encoding re-scan (admin-triggered)
  - Database maintenance (`VACUUM` / orphan cleanup)
- **Configuration & Signals:**
  - **YAML** config file (`config.yaml`) + environment variable overrides.
  - **`SIGHUP`:** Hot-reloads reloadable configuration (feature toggles, quality tiers, scan schedule, log level, plugin settings, UI defaults, admin credentials). Network bind/IP and database path changes are logged as requiring restart.
  - **`SIGINT` / `SIGTERM`:** Graceful shutdown — sends SSDP `byebye` announcements, drains in-flight HTTP requests, halts active jobs cleanly, and checkpoints SQLite WAL.
- **Dockerization & Networking:**
  - Containerized with a dedicated virtual LAN IPv4 address using Docker **`macvlan`** (or `ipvlan` L2) so UPnP SSDP multicast (`239.255.255.250:1900`) reaches LAN devices such as WiiM streamers. *(Note: Linux `macvlan` prevents direct host-to-container traffic unless a host macvlan shim interface is configured; `network_mode: host` is supported as an alternative when a dedicated IP is not required.)*
  - Media directories are mounted **read-write** (used for deduplication Trash moves, `.upnplay` placeholder creation, and explicit admin-triggered *Write tags to file* actions; audio files are never modified automatically during scanning or normal UI edits).
  - Separate persistent volumes for SQLite database, art/thumbnail cache, plugins, and Trash.

+++
title = "Scanner Plugins"
description = "Write external metadata and art enrichment plugins in any language using the JSON stdin/stdout CLI contract."
weight = 1
+++

Any executable placed in `paths.plugins_dir` (e.g., `/data/plugins`) — as well as bundled plugins in `/usr/local/share/upnplay/plugins` — is automatically discovered when `features.plugins: true`. User plugins in `paths.plugins_dir` override bundled plugins with the same `name`.

## Bundled Plugins & Configuration (`config.yaml`)

Each plugin can receive its own configuration block under `plugins.<plugin_name>` in `config.yaml`:

```yaml
scanning:
  plugin_auto_mode: "full" # Default auto mode if not set per plugin: full_override | full | exact

plugins:
  discogs:
    enabled: true
    auto_mode: "full" # full_override | full | exact
    # Free Personal Access Token from https://www.discogs.com/settings/developers
    token: ""
```

- Set `enabled: false` to disable a specific plugin without deleting the executable.
- Set `auto_mode` per plugin (or globally via `scanning.plugin_auto_mode`) to control when automatic scans call the plugin:
  - **`full_override`**: Calls the plugin even when art is already available from audio tags or folder files (admin overrides set via **Modify Art** are still preserved).
  - **`full`** *(default)*: Calls the plugin only for entities with missing art or metadata; preserves existing tag/folder art.
  - **`exact`**: Calls the plugin automatically only on entries that have an explicit platform ID saved for that plugin (e.g., Discogs Artist ID or Release/Master ID). Manual **Re-scan** and **Modify Art → Query** still work on any entry.
- **Strict isolation:** UPnPlay passes ONLY `plugins.<name>` to that plugin as `plugin_config` on `stdin`. Secrets are never logged, never stored in SQLite, never exposed to the Web UI, and never sent to other plugins.

### Bundled: `discogs` (`upnplay-plugin-discogs`)
- **Capabilities:** `album`, `artist`
- **Provides:** Album cover art, artist photos, record label, release date/year, genres & styles, release notes, artist biography, and Discogs permalinks.
- **Dynamic UI Inputs:** Accepts optional Discogs Release/Master ID or URL (`release_id`) on albums, and Discogs Artist ID or URL (`artist_id`) on artists.

---

## CLI Contract

### 1. Capability Discovery (`--json --info`)

UPnPlay runs:
```bash
./my-plugin --json --info
```

Your plugin must print a JSON object to `stdout` and exit `0`:
```json
{
  "name": "discogs",
  "display_name": "Discogs",
  "description": "Curated cover art and metadata from Discogs.",
  "version": "1.0.0",
  "capabilities": ["album", "artist"],
  "provides": {
    "album": ["art", "metadata"],
    "artist": ["art", "metadata"]
  },
  "inputs": {
    "album": [
      {
        "key": "release_id",
        "label": "Discogs Release or Master ID / URL",
        "kind": "id_or_url",
        "placeholder": "e.g. master/96559 or https://www.discogs.com/master/96559",
        "help": "Optional. If omitted, searched by artist and album title."
      }
    ],
    "artist": [
      {
        "key": "artist_id",
        "label": "Discogs Artist ID / URL",
        "kind": "id_or_url",
        "placeholder": "e.g. 108713 or https://www.discogs.com/artist/108713"
      }
    ]
  }
}
```

- Valid capability scopes: `"album"`, `"track"`, `"artist"`, `"file"`.
- `inputs` is optional. Any fields declared under `inputs.album`, `inputs.artist`, or `inputs.track` are dynamically rendered in the Web UI's **Edit metadata** modal and persisted in SQLite (`entity_plugin_data.input_json`) isolated to that plugin.
- Saving inputs in the Web UI updates SQLite and invalidates that plugin's cache row **without** triggering an automatic external rescan; external calls run when you trigger **Re-scan** or during a scheduled scan.
- Bumping `version` automatically invalidates cached results in SQLite `plugin_cache`.

### 2. Metadata Query (`--json --query`)

UPnPlay runs:
```bash
./my-plugin --json --query
```

- **Input (`stdin`):** JSON containing all known upstream fields, plus:
  - `plugin_input`: Semistructured JSON object of admin-entered IDs/permalinks stored for **this plugin only**.
  - `plugin_config`: The `plugins.<name>` block from `config.yaml` for **this plugin only**.
- **Output (`stdout`):** JSON response with enriched metadata, art (`art_path` or `art_url`), `permalink`, `resolved_inputs`, and optional `cacheable: false` (e.g. when unconfigured or rate-limited).
- **Diagnostics (`stderr`):** Captured by UPnPlay for structured logging.

### Evaluation Order

Plugins run in **`album → track → artist`** order. Evaluating albums first provides the full tracklist and track durations so external sources (Discogs, MusicBrainz, etc.) can disambiguate the exact release before enriching individual tracks.

### Example Input (`album` scope)

```json
{
  "scope": "album",
  "album_id": 12,
  "title": "Toxicity",
  "artist": "System of a Down",
  "year": 2001,
  "track_count": 14,
  "tracks": [
    { "track_number": 1, "title": "Prison Song", "duration_ms": 201000 }
  ],
  "plugin_input": {
    "release_id": "master/96559"
  },
  "plugin_config": {
    "enabled": true,
    "token": "..."
  }
}
```

### Example Output (`stdout`)

```json
{
  "matched": true,
  "year": 2001,
  "art_url": "https://i.discogs.com/...",
  "permalink": "https://www.discogs.com/master/96559",
  "resolved_inputs": {
    "release_id": "master/96559"
  },
  "metadata": {
    "description": "...",
    "label": "American Recordings",
    "release_date": "2001-09-04",
    "genres": ["Rock", "Nu Metal"]
  }
}
```

> Plugin-supplied art (`art_path` or `art_url`) is ingested into `paths.art_cache_dir` with `source = "plugin"` and never overwrites admin-uploaded art (`override_art_id`).

## Safety & Caching

- Enforces `scanning.plugin_timeout_secs` (default `30s`) and `scanning.plugin_max_concurrency` (default `4`).
- Results are cached in `plugin_cache` keyed by `(entity_type, entity_id, plugin_name)` and validated against `(plugin_version, input_hash)`. Returning `"cacheable": false` skips caching (recommended for missing API keys or HTTP 429 rate-limit responses).

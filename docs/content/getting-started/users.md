+++
title = "Users & Permissions"
description = "Configure multi-user accounts, roles, per-user path filters, playlist sharing, and Argon2 password hashes."
weight = 4
+++

UPnPlay supports multiple users defined directly in `config.yaml`, with per-user favorites, per-user playlists, shareable secret playlist links, and per-user library path filtering.

## User Roles

| Role | Who uses it | Capabilities |
|---|---|---|
| **`admin`** | Signed-in administrators | Edit metadata & art, run targeted re-scans, write tags to files, review/prune duplicates, plus all `user` capabilities. |
| **`user`** | Signed-in household members | Browse their path-filtered library, manage their own favorites & playlists (including custom playlist art and share links), and play shared playlists. |
| **`anonymous`** | Logged-out web visitors & **UPnP/DLNA clients** | Browse the `anonymous` path-filtered library, manage `anonymous`'s own favorites & playlists, and play shared playlists. |

> **Why UPnP uses `anonymous`:** The UPnP/DLNA protocol does not support user logins. Every UPnP/DLNA client (such as WiiM, Sonos, or TV apps) browses the library using the `anonymous` profile's path filters and sees playlists owned by `anonymous`. You can manage UPnP playlists from the Web UI while logged out.

## Configuring Users in `config.yaml`

Add a `users:` list and an optional `anonymous:` block to `config.yaml`:

```yaml
users:
  - username: "alice"
    # PHC Argon2 hash ($argon2id$...) or cleartext password
    password: '$argon2id$v=19$m=65536,t=3,p=4$...'
    role: "admin"
    include_paths: []
    exclude_paths:
      - "bob"

  - username: "bob"
    password: '$argon2id$v=19$m=65536,t=3,p=4$...'
    role: "user"
    include_paths:
      - "bob"
      - "shared"
    exclude_paths: []
    # Optional: override displayed tabs for this user (defaults to ui.tabs)
    tabs:
      - "artists"
      - "tracks"
      - "playlists"
      - "favorites"

anonymous:
  include_paths: []
  exclude_paths:
    - "private"
  # tabs: ["albums", "artists", "tracks", "files", "playlists", "favorites"]
```

### Rules & Notes
- **Reserved username:** `anonymous` (case-insensitive) is reserved for the built-in anonymous profile and is ignored if listed under `users:`.
- **Live reload:** Sending `SIGHUP` to `upnplay` reloads `users:` and `anonymous:` without restarting. Removing a user from `config.yaml` immediately invalidates their active session.

## Per-User Path Filtering (`include_paths` / `exclude_paths`)

Media is always scanned centrally into a single database, while `include_paths` and `exclude_paths` control what each user sees when browsing **Albums**, **Artists**, **Tracks**, **Files**, and **Search**.

Each entry can be written in any of three forms:
1. **Relative path inside any media folder:** `"bob"` or `"bob/jazz"`
2. **Media-folder-scoped path (`<folder_id>:<relative_path>`):** `"main:bob"` (matches only the `paths.media_folders` entry with `id: "main"`)
3. **Full path matching a configured media folder:** `"/media/music/bob"`

### Precedence & Matching Rules
- If `include_paths` is empty or omitted, **all** scanned paths are included by default.
- If `include_paths` is non-empty, only files matching at least one `include_paths` prefix are shown.
- `exclude_paths` **always wins** over `include_paths` (e.g., include `"shared"` and exclude `"shared/kids"`).
- Matching is directory-boundary-aware: `"bob"` matches `"bob/album/01.flac"`, not `"bobby/album/01.flac"`.
- Albums and artists with zero visible tracks for a user are hidden from that user's view, and track/duration counts reflect only their visible slice.

## Sharing Playlists Across Users

Every playlist belongs to the user who created it and is private to them by default.

1. Open any playlist you own and click **Share** (or choose **Share** from the playlist tile's menu).
2. Copy the generated secret link (`/playlists/shared/<token>`).
3. Send the link to another user (or open it on a logged-out device).

- Viewers can **Play**, **Shuffle**, **Add to queue**, **Add to playlist** (copy tracks into their own playlists), and favorite tracks for themselves.
- Viewers **cannot** rename, delete, reorder, remove tracks, or change art on a playlist they don't own.
- **Cross-path playback:** Path filters scope library browsing only, so tracks in a shared playlist remain playable even if they live in a directory excluded from the viewer's library view.
- Owners can **Regenerate** (invalidating the old link) or **Revoke** the share link at any time.

## Generating an Argon2 Password Hash

UPnPlay automatically detects any password starting with `$argon2` as a standard **PHC Argon2** hash (Argon2id recommended). Any other non-empty string is verified in constant time as cleartext and logs a startup warning.

Use **single quotes** (`'...'`) around the hash in `config.yaml` so YAML never interprets `$` characters.

### Option 1: Built-in `upnplay` CLI (Recommended)

`upnplay` includes a built-in `--hash-password` (or `hash-password`) command with a hidden interactive prompt and automatic stdin support:

```bash
# Interactive hidden prompt (asks for password + confirmation)
upnplay --hash-password

# Or via Docker (running container)
docker compose exec -it upnplay upnplay --hash-password

# Non-interactive via stdin (prints only the hash to stdout)
printf '%s' 'your-password' | upnplay --hash-password
printf '%s' 'your-password' | docker compose exec -T upnplay upnplay hash-password --stdin
```

Other helpful CLI options:
- `upnplay --version` (`-V`) — print the binary version
- `upnplay --check-config -c config.yaml` — validate `config.yaml` and print a summary of configured media folders and users

### Option 2: `argon2` CLI (Linux / macOS)

Install `argon2` (`apt install argon2` on Debian/Ubuntu, `brew install argon2` on macOS), then run:

```bash
printf '%s' 'your-password' | argon2 "$(openssl rand -base64 16)" -id -t 3 -m 16 -p 4 -e
```

Flags:
- `-id`: Argon2id variant (recommended)
- `-t 3`: 3 iterations
- `-m 16`: 64 MiB memory (`2^16` KiB)
- `-p 4`: 4 lanes of parallelism
- `-e`: output encoded PHC string (`$argon2id$v=19$m=65536,t=3,p=4$...`)

### Option 3: Python (`argon2-cffi`)

```bash
pip install argon2-cffi
python3 -c 'from argon2 import PasswordHasher; import getpass; print(PasswordHasher().hash(getpass.getpass()))'
```

### Option 4: Docker Python one-liner (no local tools required)

```bash
docker run --rm -it python:3-alpine sh -c \
  'pip install -q argon2-cffi && python -c "from argon2 import PasswordHasher; import getpass; print(PasswordHasher().hash(getpass.getpass()))"'
```

### Pasting into `config.yaml`

Copy the entire `$argon2id$...` line and paste it in single quotes:

```yaml
users:
  - username: "alice"
    password: '$argon2id$v=19$m=65536,t=3,p=4$...your-salt...$...your-hash...'
    role: "admin"
```

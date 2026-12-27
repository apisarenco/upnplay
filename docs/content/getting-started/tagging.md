+++
title = "Tagging & Multi-Disc Albums"
description = "How UPnPlay groups albums, multi-disc releases, and compilations strictly from audio tags rather than directory structure."
weight = 3
+++

UPnPlay organizes your library **strictly from embedded audio tags**, not from directory names or folder hierarchy. Tracks from the same album can live in one folder, in separate `Disc 1` / `Disc 2` subfolders, or across an arbitrary directory layout—as long as their tags match, UPnPlay groups them into a single album.

## How Album Grouping Works

An album's identity is the pair:

```
(Album Artist, Album Title)
```

- **Album Artist** is taken from the `ALBUMARTIST` (`TPE2`) tag, falling back to `ARTIST` (`TPE1`) if `ALBUMARTIST` is not set.
- **Album Title** is taken from the `ALBUM` (`TALB`) tag (matched case-insensitively).
- **Disc ordering** inside an album uses `DISCNUMBER` (`TPOS`), defaulting to disc `1` when omitted, then `TRACKNUMBER` (`TRCK`).

Because folder paths are ignored for grouping, two tracks with the exact same `ALBUMARTIST` and `ALBUM` will always appear under the same album. Conversely, if Disc 1 has `ALBUM=Twenty Five (Disc 1)` and Disc 2 has `ALBUM=Twenty Five (Disc 2)`, UPnPlay treats them as two distinct albums because their `ALBUM` tags differ.

## Tag Reference (FLAC & MP3)

| Field | FLAC (Vorbis Comment) | MP3 (ID3v2) | Notes |
|---|---|---|---|
| **Title** | `TITLE` | `TIT2` | Falls back to filename stem if absent. |
| **Artist** | `ARTIST` | `TPE1` | Per-track performer (shown under track title on compilations). |
| **Album** | `ALBUM` | `TALB` | Must be identical across all discs of the same release. |
| **Album Artist** | `ALBUMARTIST` | `TPE2` | Must be identical across all discs. Use `Various Artists` for compilations. |
| **Disc Number** | `DISCNUMBER` | `TPOS` | Integer or `disc/total` (e.g., `1`, `2`, `1/2`, `2/2`). |
| **Disc Subtitle** | `DISCSUBTITLE` | `TSST` | Optional heading rendered above each disc's track list in the Album view (falls back to `Disc N` when omitted). |
| **Track Number** | `TRACKNUMBER` | `TRCK` | Integer or `track/total` (e.g., `1`, `01`, `1/12`). |
| **Year** | `DATE` / `YEAR` | `TDRC` / `TYER` | Release year. |
| **Cover Art** | `METADATA_BLOCK_PICTURE` | `APIC` | Front cover preferred. Folder art (`cover.*`, `folder.*`, `front.*`) in the track's directory is also supported. |

## Tagging Multi-Disc Albums

### Standard 2-Disc Album (e.g. *Design Your Universe (Gold Edition)*)

Give every track on both discs the **same** `ALBUM` and `ALBUMARTIST`, and distinguish the discs using `DISCNUMBER`:

- **Disc 1 tracks:**
  - `ALBUMARTIST`: `Epica`
  - `ALBUM`: `Design Your Universe (Gold Edition)`
  - `DISCNUMBER`: `1` (or `1/2`)
  - `TRACKNUMBER`: `1`, `2`, ...
- **Disc 2 tracks:**
  - `ALBUMARTIST`: `Epica`
  - `ALBUM`: `Design Your Universe (Gold Edition)`
  - `DISCNUMBER`: `2` (or `2/2`)
  - `TRACKNUMBER`: `1`, `2`, ...

### Multi-Disc Album with Named Discs (e.g. George Michael's *Twenty Five*)

Add `DISCSUBTITLE` (FLAC) or `TSST` (MP3) to display per-disc section headings above each CD's track list in the Album view (e.g., `Music for Loving`, `Music for Living`):

- **Disc 1 tracks:**
  - `ALBUMARTIST`: `George Michael`
  - `ALBUM`: `Twenty Five`
  - `DISCNUMBER`: `1/2`
  - `DISCSUBTITLE`: `For Living`
- **Disc 2 tracks:**
  - `ALBUMARTIST`: `George Michael`
  - `ALBUM`: `Twenty Five`
  - `DISCNUMBER`: `2/2`
  - `DISCSUBTITLE`: `For Loving`

### Multi-Artist Compilations

Set `ALBUMARTIST` (`TPE2`) to `Various Artists` (or the primary compilation artist) on every track while keeping each track's individual `ARTIST` (`TPE1`). UPnPlay groups all tracks into one album and displays the track artist under each track title.

## Command-Line Tagging Examples

### FLAC (`metaflac`)

```bash
# Disc 1
metaflac --remove-tag=ALBUM --remove-tag=ALBUMARTIST --remove-tag=DISCNUMBER --remove-tag=DISCSUBTITLE \
  --set-tag="ALBUM=Twenty Five" \
  --set-tag="ALBUMARTIST=George Michael" \
  --set-tag="DISCNUMBER=1" \
  --set-tag="DISCSUBTITLE=For Living" \
  /path/to/disc1/*.flac

# Disc 2
metaflac --remove-tag=ALBUM --remove-tag=ALBUMARTIST --remove-tag=DISCNUMBER --remove-tag=DISCSUBTITLE \
  --set-tag="ALBUM=Twenty Five" \
  --set-tag="ALBUMARTIST=George Michael" \
  --set-tag="DISCNUMBER=2" \
  --set-tag="DISCSUBTITLE=For Loving" \
  /path/to/disc2/*.flac
```

### MP3 (`mid3v2` from Mutagen)

```bash
# Disc 1
mid3v2 --album "Twenty Five" --TPE2 "George Michael" --TPOS "1/2" --TSST "For Living" /path/to/disc1/*.mp3

# Disc 2
mid3v2 --album "Twenty Five" --TPE2 "George Michael" --TPOS "2/2" --TSST "For Loving" /path/to/disc2/*.mp3
```

GUI taggers such as **MusicBrainz Picard**, **Mp3tag**, and **Kid3** also write these exact Vorbis Comment and ID3v2 frames by default.

## Fixing Tags Inside UPnPlay

If `features.admin_ui` and `features.tag_writeback` are enabled, you can also edit track/album metadata (including disc number and disc subtitle) directly in the Web UI and run **Write Tags to File** to persist the changes back to your audio files as UTF-8 tags.

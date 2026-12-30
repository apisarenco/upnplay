+++
title = "Search & Culture Settings"
description = "Data-driven diacritic folding, script transliteration, preset YAML files, and custom culture rules for UPnPlay search."
weight = 6
+++

UPnPlay uses a tokenized, multi-field, relevance-ranked search engine for both the web UI and UPnP/DLNA `Search`. Queries are normalized through a data-driven folding pipeline so you can match diacritics (e.g. searching `si` finds `și`) and transliterated scripts (e.g. searching `Aria` or `Ariya` finds `Ария`) without hardcoding language rules in the application.

## How Matching & Ranking Work

- **Multi-word & cross-field:** Every token in the query is matched against the item's primary field (artist name, album title, track title, playlist title) and its context fields (artist name for albums; artist, album, album artist, and additional artists for tracks).
  - Example: `"metallica master"` finds the album *Master of Puppets* and the track *Master of Puppets* by Metallica.
- **Primary-hit guard:** At least one token must match the primary field directly. Searching `"metallica"` returns the artist *Metallica* and self-titled releases without flooding results with every Metallica song.
- **Relevance ordering:** Results are ranked by:
  1. Exact phrase > prefix phrase > contiguous phrase > exact word > word prefix > substring
  2. Primary field matches weighted higher than context field matches
  3. Stream count (tie-breaker), then sort name.

## Configuration in `config.yaml`

```yaml
search:
  presets:
    - "latin"
    - "cyrillic"
  folding_files: []
  #  - "/etc/upnplay/search_folding/greek.yaml"
  # replacements:
  #   "æ": "a"
```

| Field | Description |
|---|---|
| `presets` | List of bundled YAML preset names loaded from `search_folding/<name>.yaml` (embedded into the binary at build time). Default: `["latin", "cyrillic"]`. Set to `[]` to disable all bundled presets. |
| `folding_files` | List of external YAML file paths on disk. Loaded in order after `presets`. |
| `replacements` | Inline `source: target` map in `config.yaml`. Highest precedence. |

**Precedence order (later entries override earlier ones):**

1. `search.presets` (in listed order)
2. `search.folding_files` (in listed order)
3. `search.replacements`

Changes to `config.yaml` and external folding files are reloaded when you send `SIGHUP` to the `upnplay` process.

## Bundled Preset Files (Examples)

The bundled presets are plain YAML files located in `search_folding/` in the repository (and copied to `/usr/local/share/upnplay/search_folding/` in the Docker image). They use the exact same format as external `folding_files` and can be used directly as templates for other cultures:

- `search_folding/latin.yaml` — European Latin and Romanian diacritic folding (`ș`/`ş`/`ț`/`ţ`/`ă`/`â`/`î`, `ß` → `ss`, `æ` → `ae`, `œ` → `oe`, etc.).
- `search_folding/cyrillic.yaml` — Cyrillic ↔ Latin transliteration (`Ария` / `Aria` / `Ariya`, `Земфира` / `Zemfira`, `Герой` / `Geroi` / `Geroy`, Ukrainian/Belarusian extras).

## Normalization Pipeline & Rule Format

Every string (both search queries and indexed metadata) goes through these steps:

1. **Trim & Unicode lowercase**
2. **Strip combining diacritic marks** automatically (`U+0300..=U+036F`, `U+1AB0..=U+1AFF`, `U+1DC0..=U+1DFF`, `U+20D0..=U+20FF`, `U+FE20..=U+FE2F`)
3. **Apply multi-character sequences** from `replacements`, matched **longest-first** (so e.g. `"iya"` runs before `"ya"`)
4. **Apply single-character mappings** from `replacements` (`O(1)` hash lookup)
5. **Strip apostrophes/quotes** without splitting words, and collapse punctuation/whitespace into single spaces

### Custom Culture File Schema

Create a YAML file with a top-level `replacements` map:

```yaml
# /etc/upnplay/search_folding/greek.yaml
replacements:
  # Multi-character sequences (applied longest-first)
  "ου": "ou"
  "αι": "ai"
  "ει": "ei"
  "αυ": "av"
  "ευ": "ev"

  # Single-character mappings
  "α": "a"
  "ά": "a"
  "β": "v"
  "γ": "g"
  "δ": "d"
  "ε": "e"
  "έ": "e"
  "ζ": "z"
  "η": "i"
  "ή": "i"
  "θ": "th"
  "ι": "i"
  "ί": "i"
  "κ": "k"
  "λ": "l"
  "μ": "m"
  "ν": "n"
  "ξ": "x"
  "ο": "o"
  "ό": "o"
  "π": "p"
  "ρ": "r"
  "σ": "s"
  "ς": "s"
  "τ": "t"
  "υ": "y"
  "ύ": "y"
  "φ": "f"
  "χ": "ch"
  "ψ": "ps"
  "ω": "o"
  "ώ": "o"
```

Then register it in `config.yaml`:

```yaml
search:
  presets:
    - "latin"
    - "cyrillic"
  folding_files:
    - "/etc/upnplay/search_folding/greek.yaml"
```

### Tips for Authoring Culture Files

- **Case doesn't matter:** Both keys and values are lowercased automatically when loaded.
- **Removing characters:** Map a character or sequence to `""` to drop it (for example, Russian hard/soft signs `"ъ": ""`, `"ь": ""`).
- **Overriding a single preset rule:** You don't have to copy an entire preset file just to tweak one or two mappings — keep the preset enabled and add your override in `search.replacements` or a small custom file in `search.folding_files`.
- **Two-way transliteration matching:** Fold both the native script and common Latin spelling variants to the same canonical target (like `"ия": "ia"`, `"iya": "ia"`, `"ya": "ia"` in `cyrillic.yaml`) so users can search using either script.
- **Missing or invalid files:** UPnPlay logs a warning if a preset name does not exist or if an external folding file cannot be read or parsed, and continues running with the valid rules.

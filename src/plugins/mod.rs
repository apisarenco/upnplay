use crate::art::store_art_asset;
use crate::config::{AppConfig, PluginAutoMode};
use crate::db::Database;
use crate::scanner::hash::xxhash64_bytes;
use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Semaphore;
use tracing::{debug, info, warn};

pub const BUNDLED_PLUGINS_DIR: &str = "/usr/local/share/upnplay/plugins";
const MAX_REMOTE_ART_BYTES: usize = 15 * 1024 * 1024;

fn default_field_kind() -> String {
    "text".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginInputField {
    pub key: String,
    pub label: String,
    #[serde(default = "default_field_kind")]
    pub kind: String,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub help: Option<String>,
}

fn default_action_kind() -> String {
    "generic".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginActionDef {
    pub id: String,
    pub label: String,
    #[serde(default = "default_action_kind")]
    pub kind: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginTrackEntry {
    pub title: String,
    #[serde(default)]
    pub track_number: Option<i32>,
    #[serde(default)]
    pub disc_number: Option<i32>,
    #[serde(default)]
    pub disc_subtitle: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginTrackMatchDto {
    pub track_id: i64,
    pub current_title: String,
    pub current_disc_number: Option<i32>,
    pub current_track_number: Option<i32>,
    pub proposed_title: Option<String>,
    pub proposed_disc_number: Option<i32>,
    pub proposed_track_number: Option<i32>,
    pub proposed_disc_subtitle: Option<String>,
    pub similarity: f64,
    pub matched: bool,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginAlbumMetadataPreviewDto {
    pub current_title: String,
    pub proposed_title: Option<String>,
    pub current_year: Option<i32>,
    pub proposed_year: Option<i32>,
    pub current_label: Option<String>,
    pub proposed_label: Option<String>,
    pub current_release_date: Option<String>,
    pub proposed_release_date: Option<String>,
    pub current_release_country: Option<String>,
    pub proposed_release_country: Option<String>,
    pub current_catalog_number: Option<String>,
    pub proposed_catalog_number: Option<String>,
    pub current_release_format: Option<String>,
    pub proposed_release_format: Option<String>,
    pub current_description: Option<String>,
    pub proposed_description: Option<String>,
    pub current_genres: Vec<String>,
    pub proposed_genres: Vec<String>,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginTrackSyncPreviewDto {
    pub plugin_name: String,
    pub plugin_display_name: String,
    pub action_id: String,
    pub action_label: String,
    pub permalink: Option<String>,
    pub matched: bool,
    pub album: Option<PluginAlbumMetadataPreviewDto>,
    pub remote_track_count: usize,
    pub matches: Vec<PluginTrackMatchDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginTrackAlbumMatchDto {
    pub track_id: i64,
    pub track_title: String,
    pub artist_name: String,
    pub current_album: String,
    pub proposed_album: Option<String>,
    pub proposed_year: Option<i32>,
    pub permalink: Option<String>,
    pub matched: bool,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginTrackAlbumPreviewDto {
    pub plugin_name: String,
    pub plugin_display_name: String,
    pub action_id: String,
    pub action_label: String,
    pub matches: Vec<PluginTrackAlbumMatchDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecognizePluginMeta {
    pub name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecognizeTrackEvent {
    Start {
        total_tasks: usize,
        total_tracks: usize,
        plugins: Vec<RecognizePluginMeta>,
    },
    Result {
        track_id: i64,
        plugin_name: String,
        plugin_display_name: String,
        matched: bool,
        title: Option<String>,
        artist: Option<String>,
        album: Option<String>,
        year: Option<i32>,
        track_number: Option<i32>,
        confidence: Option<f64>,
        permalink: Option<String>,
        error: Option<String>,
    },
    Done,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginInfo {
    pub name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub version: String,
    #[serde(default)]
    pub required_config: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub provides: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub inputs: HashMap<String, Vec<PluginInputField>>,
    #[serde(default)]
    pub actions: HashMap<String, Vec<PluginActionDef>>,
}

#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub path: PathBuf,
    pub info: PluginInfo,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct PluginEntityMetadata {
    pub bio: Option<String>,
    pub description: Option<String>,
    pub country: Option<String>,
    pub active_years: Option<String>,
    pub label: Option<String>,
    pub release_date: Option<String>,
    pub catalog_number: Option<String>,
    pub release_format: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginMediaOption {
    pub url: String,
    #[serde(default)]
    pub preview_url: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub likes: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct PluginQueryResponse {
    pub matched: Option<bool>,
    pub cacheable: Option<bool>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<i32>,
    pub confidence: Option<f64>,
    pub art_path: Option<String>,
    pub art_url: Option<String>,
    pub art_mime: Option<String>,
    #[serde(default)]
    pub art_options: Vec<PluginMediaOption>,
    pub logo_path: Option<String>,
    pub logo_url: Option<String>,
    pub logo_mime: Option<String>,
    #[serde(default)]
    pub logo_options: Vec<PluginMediaOption>,
    pub permalink: Option<String>,
    #[serde(default)]
    pub resolved_inputs: serde_json::Value,
    #[serde(default)]
    pub metadata: Option<PluginEntityMetadata>,
    #[serde(default)]
    pub tracks: Vec<PluginTrackEntry>,
}

/// Discovers executable plugins in a single directory by invoking `--json --info`.
pub async fn discover_plugins(plugins_dir: &Path, timeout_secs: u64) -> Vec<LoadedPlugin> {
    let mut loaded = Vec::new();
    let Ok(entries) = std::fs::read_dir(plugins_dir) else {
        return loaded;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_executable(&path) {
            continue;
        }
        match query_plugin_info(&path, timeout_secs).await {
            Ok(info) => {
                info!(
                    plugin = %info.name,
                    version = %info.version,
                    capabilities = ?info.capabilities,
                    "discovered scanner plugin"
                );
                loaded.push(LoadedPlugin { path, info });
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "skipping invalid plugin");
            }
        }
    }
    loaded.sort_by(|a, b| a.info.name.cmp(&b.info.name));
    loaded
}

/// Returns true if all config keys declared in `info.required_config` are present and non-empty
/// in `plugins.<name>` in `config.yaml`.
pub fn is_plugin_configured(cfg: &AppConfig, info: &PluginInfo) -> bool {
    if info.required_config.is_empty() {
        return true;
    }
    let plugin_cfg = cfg.plugin_config(&info.name);
    info.required_config.iter().all(|key| {
        match plugin_cfg.get(key) {
            Some(serde_json::Value::String(s)) => !s.trim().is_empty(),
            Some(serde_json::Value::Bool(b)) => *b,
            Some(serde_json::Value::Number(_)) => true,
            Some(serde_json::Value::Array(a)) => !a.is_empty(),
            Some(serde_json::Value::Object(o)) => !o.is_empty(),
            _ => false,
        }
    })
}

/// Discovers bundled plugins (`/usr/local/share/upnplay/plugins`) plus user plugins in
/// `cfg.paths.plugins_dir`. User plugins override bundled ones with the same `name`.
/// Plugins with `plugins.<name>.enabled: false` or missing `required_config` keys are excluded.
pub async fn discover_all_plugins(cfg: &AppConfig) -> Vec<LoadedPlugin> {
    let timeout = cfg.scanning.plugin_timeout_secs;
    let mut by_name: HashMap<String, LoadedPlugin> = HashMap::new();

    let bundled = Path::new(BUNDLED_PLUGINS_DIR);
    if bundled.is_dir() && bundled != cfg.paths.plugins_dir.as_path() {
        for p in discover_plugins(bundled, timeout).await {
            by_name.insert(p.info.name.clone(), p);
        }
    }

    for p in discover_plugins(&cfg.paths.plugins_dir, timeout).await {
        by_name.insert(p.info.name.clone(), p);
    }

    let mut plugins: Vec<LoadedPlugin> = by_name
        .into_values()
        .filter(|p| {
            if !cfg.is_plugin_enabled(&p.info.name) {
                return false;
            }
            if !is_plugin_configured(cfg, &p.info) {
                debug!(
                    plugin = %p.info.name,
                    required = ?p.info.required_config,
                    "hiding plugin with missing required config"
                );
                return false;
            }
            true
        })
        .collect();
    plugins.sort_by(|a, b| a.info.name.cmp(&b.info.name));
    plugins
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub async fn query_plugin_info(path: &Path, timeout_secs: u64) -> Result<PluginInfo> {
    let fut = Command::new(path)
        .args(["--json", "--info"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), fut)
        .await
        .context("plugin --info timed out")??;

    if !output.status.success() {
        anyhow::bail!(
            "plugin --info exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let info: PluginInfo =
        serde_json::from_slice(&output.stdout).context("invalid JSON from plugin --info")?;
    Ok(info)
}

/// Executes `<plugin> --json --query`, passing JSON via `stdin` and reading JSON from `stdout`.
pub async fn run_plugin_query(
    path: &Path,
    payload: &serde_json::Value,
    timeout_secs: u64,
) -> Result<PluginQueryResponse> {
    let input_bytes = serde_json::to_vec(payload)?;
    let mut child = Command::new(path)
        .args(["--json", "--query"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to spawn plugin {}", path.display()))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&input_bytes).await?;
        drop(stdin);
    }

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
        .await
        .context("plugin --query timed out")??;

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        warn!(plugin = %path.display(), stderr = %stderr.trim(), "plugin stderr");
    }

    if !output.status.success() {
        anyhow::bail!("plugin --query failed ({}): {}", output.status, stderr.trim());
    }

    let parsed: PluginQueryResponse =
        serde_json::from_slice(&output.stdout).context("invalid JSON from plugin --query")?;
    Ok(parsed)
}

/// Runs metadata enrichment across all discovered plugins for entities that have missing
/// information (art or metadata) obtainable from plugins. Unchanged entities already
/// queried by a plugin are served from `plugin_cache` without making external calls.
pub async fn run_enrichment_pass(db: &Database, cfg: &AppConfig) -> Result<usize> {
    if !cfg.features.plugins {
        return Ok(0);
    }
    let plugins = discover_all_plugins(cfg).await;
    if plugins.is_empty() {
        return Ok(0);
    }

    let album_ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM albums")
        .fetch_all(&db.read)
        .await?;
    let track_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT t.id FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
         WHERE mf.missing = 0 AND mf.is_placeholder = 0",
    )
    .fetch_all(&db.read)
    .await?;
    let artist_ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM artists")
        .fetch_all(&db.read)
        .await?;

    info!(
        plugins = plugins.len(),
        albums = album_ids.len(),
        artists = artist_ids.len(),
        "running automatic plugin enrichment pass"
    );

    run_enrichment_inner(db, cfg, &plugins, &album_ids, &track_ids, &artist_ids, false).await
}

/// Runs targeted plugin enrichment for a specific set of albums, tracks, and artists
/// (clearing their `plugin_cache` entries first so plugins are freshly triggered).
pub async fn run_enrichment_for_entities(
    db: &Database,
    cfg: &AppConfig,
    album_ids: &[i64],
    track_ids: &[i64],
    artist_ids: &[i64],
) -> Result<usize> {
    if !cfg.features.plugins {
        return Ok(0);
    }
    let plugins = discover_all_plugins(cfg).await;
    if plugins.is_empty() {
        return Ok(0);
    }

    run_enrichment_inner(db, cfg, &plugins, album_ids, track_ids, artist_ids, true).await
}

/// Queries a single named plugin for one entity (`album`, `artist`, or `track`)
/// WITHOUT mutating `albums`/`artists`/`plugin_cache` — used for live preview in Modify Art.
/// Queries a single plugin for an artist logo, returning `Ok(None)` if the plugin
/// does not declare `"logo"` in `provides.artist`.
pub async fn query_plugin_logo_for_artist(
    db: &Database,
    cfg: &AppConfig,
    plugin_name: &str,
    artist_id: i64,
) -> Result<Option<PluginQueryResponse>> {
    if !cfg.features.plugins {
        return Ok(None);
    }
    let plugins = discover_all_plugins(cfg).await;
    let Some(plugin) = plugins.into_iter().find(|p| {
        p.info.name == plugin_name
            && p.info.capabilities.iter().any(|c| c == "artist")
            && p.info
                .provides
                .get("artist")
                .is_some_and(|list| list.iter().any(|f| f == "logo"))
    }) else {
        return Ok(None);
    };

    let row: Option<(String,)> =
        sqlx::query_as("SELECT COALESCE(override_name, cached_name) FROM artists WHERE id = ?")
            .bind(artist_id)
            .fetch_optional(&db.read)
            .await?;
    let Some((name,)) = row else {
        return Ok(None);
    };
    let plugin_input = load_plugin_input(db, "artist", artist_id, &plugin.info.name).await;
    let payload = serde_json::json!({
        "scope": "artist",
        "media_type": "logo",
        "artist_id": artist_id,
        "name": name,
        "plugin_input": plugin_input,
        "plugin_config": cfg.plugin_config(&plugin.info.name),
    });
    let resp = run_plugin_query(&plugin.path, &payload, cfg.scanning.plugin_timeout_secs).await?;
    Ok(Some(resp))
}

/// Queries a plugin's `track` action for a batch of selected tracks to preview
/// proposed album updates (without mutating the database).
pub async fn preview_tracks_plugin_action(
    db: &Database,
    cfg: &AppConfig,
    plugin_name: &str,
    action_id: &str,
    track_ids: &[i64],
) -> Result<Option<PluginTrackAlbumPreviewDto>> {
    if !cfg.features.plugins || track_ids.is_empty() {
        return Ok(None);
    }
    let plugins = discover_all_plugins(cfg).await;
    let Some(plugin) = plugins.into_iter().find(|p| p.info.name == plugin_name) else {
        return Ok(None);
    };
    let Some(action) = plugin
        .info
        .actions
        .get("track")
        .and_then(|list| list.iter().find(|a| a.id == action_id))
        .cloned()
    else {
        return Ok(None);
    };

    let plugin_display_name = plugin
        .info
        .display_name
        .clone()
        .unwrap_or_else(|| plugin.info.name.clone());
    let plugin_config = cfg.plugin_config(&plugin.info.name);
    let timeout = cfg.scanning.plugin_timeout_secs;
    let concurrency = cfg.scanning.plugin_max_concurrency.max(1);

    let mut track_inputs = Vec::with_capacity(track_ids.len());
    for (idx, &track_id) in track_ids.iter().enumerate() {
        let row: Option<(String, String, String, String, i64)> = sqlx::query_as(
            "SELECT
                COALESCE(t.override_title, t.cached_title),
                COALESCE(ar.override_name, ar.cached_name, t.override_artist, t.cached_artist, ''),
                COALESCE(al.override_title, al.cached_title, t.override_album, t.cached_album, ''),
                mf.relative_path,
                mf.duration_ms
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             LEFT JOIN albums al ON al.id = t.album_id
             LEFT JOIN artists ar ON ar.id = COALESCE(t.artist_id, al.album_artist_id)
             WHERE t.id = ? AND mf.missing = 0",
        )
        .bind(track_id)
        .fetch_optional(&db.read)
        .await?;

        if let Some((track_title, artist_name, current_album, rel_path, duration_ms)) = row {
            track_inputs.push((idx, track_id, track_title, artist_name, current_album, rel_path, duration_ms));
        }
    }

    let plugin_path = plugin.path.clone();
    let plugin_name_str = plugin.info.name.clone();
    let action_id_str = action_id.to_string();

    let mut indexed_matches: Vec<(usize, PluginTrackAlbumMatchDto)> =
        futures_util::stream::iter(track_inputs)
            .map(move |(idx, track_id, track_title, artist_name, current_album, rel_path, duration_ms)| {
                let plugin_path = plugin_path.clone();
                let plugin_name_str = plugin_name_str.clone();
                let action_id_str = action_id_str.clone();
                let plugin_config = plugin_config.clone();
                async move {
                    let payload = serde_json::json!({
                        "scope": "track",
                        "action": action_id_str,
                        "track_id": track_id,
                        "title": track_title,
                        "artist": artist_name,
                        "album": current_album,
                        "relative_path": rel_path,
                        "duration_ms": duration_ms,
                        "plugin_config": plugin_config,
                    });

                    let (matched, proposed_album, proposed_year, permalink) =
                        match run_plugin_query(&plugin_path, &payload, timeout).await {
                            Ok(resp) if resp.matched.unwrap_or(false) => {
                                let alb = resp
                                    .title
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(ToString::to_string);
                                (alb.is_some(), alb, resp.year, resp.permalink)
                            }
                            Ok(_) => (false, None, None, None),
                            Err(e) => {
                                warn!(plugin = %plugin_name_str, track_id, error = %e, "track plugin query failed");
                                (false, None, None, None)
                            }
                        };

                    let changed = proposed_album
                        .as_deref()
                        .is_some_and(|p| !p.eq_ignore_ascii_case(current_album.trim()));

                    (
                        idx,
                        PluginTrackAlbumMatchDto {
                            track_id,
                            track_title,
                            artist_name,
                            current_album,
                            proposed_album,
                            proposed_year,
                            permalink,
                            matched,
                            changed,
                        },
                    )
                }
            })
            .buffer_unordered(concurrency)
            .collect()
            .await;

    indexed_matches.sort_by_key(|(idx, _)| *idx);
    let matches = indexed_matches.into_iter().map(|(_, m)| m).collect();

    Ok(Some(PluginTrackAlbumPreviewDto {
        plugin_name: plugin.info.name,
        plugin_display_name,
        action_id: action.id,
        action_label: action.label,
        matches,
    }))
}

struct TrackRecognitionInput {
    track_id: i64,
    file_path: PathBuf,
    relative_path: String,
    duration_ms: i64,
    title: String,
    artist: String,
    album: String,
}

async fn load_track_recognition_inputs(
    db: &Database,
    cfg: &AppConfig,
    track_ids: &[i64],
) -> Vec<TrackRecognitionInput> {
    let mut out = Vec::with_capacity(track_ids.len());
    for &track_id in track_ids {
        let row: Option<(String, String, i64, String, String, String)> = match sqlx::query_as(
            "SELECT
                COALESCE(cmf.media_folder_id, mf.media_folder_id),
                COALESCE(cmf.relative_path, mf.relative_path),
                COALESCE(cmf.duration_ms, mf.duration_ms),
                COALESCE(t.override_title, t.cached_title),
                COALESCE(ar.override_name, ar.cached_name, t.override_artist, t.cached_artist, ''),
                COALESCE(al.override_title, al.cached_title, t.override_album, t.cached_album, '')
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             LEFT JOIN media_files cmf ON cmf.id = mf.target_file_id
             LEFT JOIN albums al ON al.id = t.album_id
             LEFT JOIN artists ar ON ar.id = COALESCE(t.artist_id, al.album_artist_id)
             WHERE t.id = ? AND COALESCE(cmf.missing, mf.missing) = 0",
        )
        .bind(track_id)
        .fetch_optional(&db.read)
        .await
        {
            Ok(r) => r,
            Err(e) => {
                warn!(track_id, error = %e, "failed to load track recognition input");
                None
            }
        };

        let Some((folder_id, rel_path, duration_ms, title, artist, album)) = row else {
            continue;
        };
        let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == folder_id) else {
            continue;
        };
        let file_path = folder.path.join(&rel_path);
        out.push(TrackRecognitionInput {
            track_id,
            file_path,
            relative_path: rel_path,
            duration_ms,
            title,
            artist,
            album,
        });
    }
    out
}

/// Runs one or more audio recognition plugins (`kind == "recognize_track"`) across `track_ids`
/// in parallel, streaming `RecognizeTrackEvent` messages over `tx` as each task finishes.
pub async fn recognize_tracks_stream(
    db: Database,
    cfg: Arc<AppConfig>,
    plugin_names: Vec<String>,
    track_ids: Vec<i64>,
    tx: tokio::sync::mpsc::Sender<RecognizeTrackEvent>,
) {
    if !cfg.features.plugins || track_ids.is_empty() {
        let _ = tx.send(RecognizeTrackEvent::Done).await;
        return;
    }

    let all_plugins = discover_all_plugins(&cfg).await;
    let selected_plugins: Vec<(LoadedPlugin, String)> = all_plugins
        .into_iter()
        .filter_map(|p| {
            if !plugin_names.is_empty() && !plugin_names.iter().any(|n| n == &p.info.name) {
                return None;
            }
            let action = p
                .info
                .actions
                .get("track")
                .and_then(|list| list.iter().find(|a| a.kind == "recognize_track"))?;
            let action_id = action.id.clone();
            Some((p, action_id))
        })
        .collect();

    if selected_plugins.is_empty() {
        let _ = tx.send(RecognizeTrackEvent::Done).await;
        return;
    }

    let tracks = load_track_recognition_inputs(&db, &cfg, &track_ids).await;
    let total_tracks = tracks.len();
    let total_tasks = total_tracks * selected_plugins.len();

    let plugin_metas: Vec<RecognizePluginMeta> = selected_plugins
        .iter()
        .map(|(p, _)| RecognizePluginMeta {
            name: p.info.name.clone(),
            display_name: p
                .info
                .display_name
                .clone()
                .unwrap_or_else(|| p.info.name.clone()),
        })
        .collect();

    if tx
        .send(RecognizeTrackEvent::Start {
            total_tasks,
            total_tracks,
            plugins: plugin_metas,
        })
        .await
        .is_err()
    {
        return;
    }

    if total_tasks == 0 {
        let _ = tx.send(RecognizeTrackEvent::Done).await;
        return;
    }

    let global_concurrency = (cfg.scanning.plugin_max_concurrency.max(1) * 2).min(12);
    let timeout = cfg.scanning.plugin_timeout_secs.max(30);

    let mut per_plugin_sems: HashMap<String, Arc<Semaphore>> = HashMap::new();
    for (p, _) in &selected_plugins {
        let pcfg = cfg.plugin_config(&p.info.name);
        let limit = pcfg
            .get("max_concurrency")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(3)
            .clamp(1, global_concurrency);
        per_plugin_sems.insert(p.info.name.clone(), Arc::new(Semaphore::new(limit)));
    }

    let mut tasks = Vec::with_capacity(total_tasks);
    for tr in &tracks {
        for (plugin, action_id) in &selected_plugins {
            tasks.push((
                tr.track_id,
                tr.file_path.clone(),
                tr.relative_path.clone(),
                tr.duration_ms,
                tr.title.clone(),
                tr.artist.clone(),
                tr.album.clone(),
                plugin.clone(),
                action_id.clone(),
                cfg.plugin_config(&plugin.info.name),
                per_plugin_sems
                    .get(&plugin.info.name)
                    .cloned()
                    .unwrap_or_else(|| Arc::new(Semaphore::new(3))),
            ));
        }
    }

    let mut stream = futures_util::stream::iter(tasks)
        .map(|(track_id, file_path, rel_path, duration_ms, title, artist, album, plugin, action_id, plugin_config, sem)| {
            async move {
                let _permit = sem.acquire_owned().await.ok();
                let plugin_display_name = plugin
                    .info
                    .display_name
                    .clone()
                    .unwrap_or_else(|| plugin.info.name.clone());
                let payload = serde_json::json!({
                    "scope": "track",
                    "action": action_id,
                    "track_id": track_id,
                    "file_path": file_path.to_string_lossy(),
                    "relative_path": rel_path,
                    "duration_ms": duration_ms,
                    "title": title,
                    "artist": artist,
                    "album": album,
                    "plugin_config": plugin_config,
                });

                match run_plugin_query(&plugin.path, &payload, timeout).await {
                    Ok(resp) => {
                        let matched = resp.matched.unwrap_or(false)
                            && (resp.title.as_deref().is_some_and(|s| !s.trim().is_empty())
                                || resp.artist.as_deref().is_some_and(|s| !s.trim().is_empty()));
                        RecognizeTrackEvent::Result {
                            track_id,
                            plugin_name: plugin.info.name,
                            plugin_display_name,
                            matched,
                            title: resp.title.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                            artist: resp.artist.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                            album: resp.album.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                            year: resp.year,
                            track_number: resp.track_number,
                            confidence: resp.confidence,
                            permalink: resp.permalink,
                            error: None,
                        }
                    }
                    Err(e) => {
                        warn!(plugin = %plugin.info.name, track_id, error = %e, "audio recognition plugin query failed");
                        RecognizeTrackEvent::Result {
                            track_id,
                            plugin_name: plugin.info.name,
                            plugin_display_name,
                            matched: false,
                            title: None,
                            artist: None,
                            album: None,
                            year: None,
                            track_number: None,
                            confidence: None,
                            permalink: None,
                            error: Some(e.to_string()),
                        }
                    }
                }
            }
        })
        .buffer_unordered(global_concurrency);

    while let Some(ev) = stream.next().await {
        if tx.send(ev).await.is_err() {
            // Client cancelled / dropped stream; abort remaining tasks immediately.
            return;
        }
    }

    let _ = tx.send(RecognizeTrackEvent::Done).await;
}

pub async fn query_single_plugin_for_entity(
    db: &Database,
    cfg: &AppConfig,
    plugin_name: &str,
    scope: &str,
    entity_id: i64,
) -> Result<Option<PluginQueryResponse>> {
    if !cfg.features.plugins {
        return Ok(None);
    }
    let plugins = discover_all_plugins(cfg).await;
    let Some(plugin) = plugins.into_iter().find(|p| p.info.name == plugin_name) else {
        return Ok(None);
    };

    let mut payload = match scope {
        "album" => {
            let row: Option<(String, Option<i32>, Option<String>)> = sqlx::query_as(
                "SELECT COALESCE(al.override_title, al.cached_title),
                        COALESCE(al.override_year, al.cached_year),
                        COALESCE(ar.override_name, ar.cached_name)
                 FROM albums al LEFT JOIN artists ar ON ar.id = al.album_artist_id
                 WHERE al.id = ?",
            )
            .bind(entity_id)
            .fetch_optional(&db.read)
            .await?;
            let Some((title, year, artist_name)) = row else {
                return Ok(None);
            };
            let tracklist: Vec<(Option<i32>, String, i64)> = sqlx::query_as(
                "SELECT COALESCE(t.override_track_number, t.cached_track_number),
                        COALESCE(t.override_title, t.cached_title),
                        mf.duration_ms
                 FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
                 WHERE t.album_id = ? AND mf.missing = 0
                 ORDER BY COALESCE(t.override_disc_number, t.cached_disc_number, 1),
                          COALESCE(t.override_track_number, t.cached_track_number, 9999)",
            )
            .bind(entity_id)
            .fetch_all(&db.read)
            .await?;
            serde_json::json!({
                "scope": "album",
                "album_id": entity_id,
                "title": title,
                "artist": artist_name,
                "year": year,
                "track_count": tracklist.len(),
                "tracks": tracklist.iter().map(|(n, t, d)| serde_json::json!({
                    "track_number": n, "title": t, "duration_ms": d
                })).collect::<Vec<_>>()
            })
        }
        "artist" => {
            let row: Option<(String,)> = sqlx::query_as(
                "SELECT COALESCE(override_name, cached_name) FROM artists WHERE id = ?",
            )
            .bind(entity_id)
            .fetch_optional(&db.read)
            .await?;
            let Some((name,)) = row else {
                return Ok(None);
            };
            serde_json::json!({
                "scope": "artist",
                "artist_id": entity_id,
                "name": name,
            })
        }
        "track" => {
            let row: Option<(String, String, String, String, i64)> = sqlx::query_as(
                "SELECT COALESCE(t.override_title, t.cached_title),
                        COALESCE(t.override_artist, t.cached_artist),
                        COALESCE(t.override_album, t.cached_album),
                        mf.relative_path, mf.duration_ms
                 FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
                 WHERE t.id = ? AND mf.missing = 0",
            )
            .bind(entity_id)
            .fetch_optional(&db.read)
            .await?;
            let Some((title, artist, album, rel_path, duration_ms)) = row else {
                return Ok(None);
            };
            serde_json::json!({
                "scope": "track",
                "track_id": entity_id,
                "title": title,
                "artist": artist,
                "album": album,
                "relative_path": rel_path,
                "duration_ms": duration_ms,
            })
        }
        _ => return Ok(None),
    };

    let plugin_input = load_plugin_input(db, scope, entity_id, &plugin.info.name).await;
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("plugin_input".to_string(), plugin_input);
        obj.insert(
            "plugin_config".to_string(),
            cfg.plugin_config(&plugin.info.name),
        );
    }

    let resp = run_plugin_query(&plugin.path, &payload, cfg.scanning.plugin_timeout_secs).await?;
    Ok(Some(resp))
}

async fn run_enrichment_inner(
    db: &Database,
    cfg: &AppConfig,
    plugins: &[LoadedPlugin],
    album_ids: &[i64],
    track_ids: &[i64],
    artist_ids: &[i64],
    clear_cache: bool,
) -> Result<usize> {
    let sem = Arc::new(Semaphore::new(cfg.scanning.plugin_max_concurrency.max(1)));
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("UPnPlay/0.1.0")
        .build()?;
    let mut enriched = 0usize;

    // 1. Albums first (release-level disambiguation with full tracklist)
    let album_plugins: Vec<_> = plugins
        .iter()
        .filter(|p| p.info.capabilities.iter().any(|c| c == "album"))
        .cloned()
        .collect();
    if !album_plugins.is_empty() {
        for &album_id in album_ids {
            if clear_cache {
                let _ = sqlx::query(
                    "DELETE FROM plugin_cache WHERE entity_type = 'album' AND entity_id = ?",
                )
                .bind(album_id)
                .execute(&db.write)
                .await;
            }
            let row: Option<(String, Option<i32>, Option<String>)> = sqlx::query_as(
                "SELECT COALESCE(al.override_title, al.cached_title),
                        COALESCE(al.override_year, al.cached_year),
                        COALESCE(ar.override_name, ar.cached_name)
                 FROM albums al LEFT JOIN artists ar ON ar.id = al.album_artist_id
                 WHERE al.id = ?",
            )
            .bind(album_id)
            .fetch_optional(&db.read)
            .await?;

            let Some((title, year, artist_name)) = row else {
                continue;
            };

            let tracklist: Vec<(Option<i32>, String, i64)> = sqlx::query_as(
                "SELECT COALESCE(t.override_track_number, t.cached_track_number),
                        COALESCE(t.override_title, t.cached_title),
                        mf.duration_ms
                 FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
                 WHERE t.album_id = ? AND mf.missing = 0
                 ORDER BY COALESCE(t.override_disc_number, t.cached_disc_number, 1),
                          COALESCE(t.override_track_number, t.cached_track_number, 9999)",
            )
            .bind(album_id)
            .fetch_all(&db.read)
            .await?;

            let base_payload = serde_json::json!({
                "scope": "album",
                "album_id": album_id,
                "title": title,
                "artist": artist_name,
                "year": year,
                "track_count": tracklist.len(),
                "tracks": tracklist.iter().map(|(n, t, d)| serde_json::json!({
                    "track_number": n, "title": t, "duration_ms": d
                })).collect::<Vec<_>>()
            });

            for plugin in &album_plugins {
                if !clear_cache
                    && !should_auto_run_plugin(db, cfg, plugin, "album", album_id).await
                {
                    continue;
                }
                let _permit = sem.clone().acquire_owned().await?;
                match query_with_cache(db, cfg, plugin, "album", album_id, &base_payload).await {
                    Ok(Some(resp)) => {
                        if apply_plugin_response(db, cfg, &http, plugin, "album", album_id, &resp)
                            .await
                            .is_ok()
                        {
                            enriched += 1;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        warn!(plugin = %plugin.info.name, album_id, error = %e, "album plugin query failed");
                    }
                }
            }
        }
    }

    // 2. Tracks second (only plugins that provide auto-enrichable art/metadata for tracks)
    let track_plugins: Vec<_> = plugins
        .iter()
        .filter(|p| {
            p.info.capabilities.iter().any(|c| c == "track" || c == "file")
                && p.info.provides.get("track").is_some_and(|fields| {
                    fields.iter().any(|f| f == "art" || f == "metadata")
                })
        })
        .cloned()
        .collect();
    if !track_plugins.is_empty() {
        for &track_id in track_ids {
            if clear_cache {
                let _ = sqlx::query(
                    "DELETE FROM plugin_cache WHERE entity_type = 'track' AND entity_id = ?",
                )
                .bind(track_id)
                .execute(&db.write)
                .await;
            }
            let row: Option<(String, String, String, String, i64)> = sqlx::query_as(
                "SELECT COALESCE(t.override_title, t.cached_title),
                        COALESCE(t.override_artist, t.cached_artist),
                        COALESCE(t.override_album, t.cached_album),
                        mf.relative_path, mf.duration_ms
                 FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
                 WHERE t.id = ? AND mf.missing = 0 AND mf.is_placeholder = 0",
            )
            .bind(track_id)
            .fetch_optional(&db.read)
            .await?;

            let Some((title, artist, album, rel_path, duration_ms)) = row else {
                continue;
            };

            let base_payload = serde_json::json!({
                "scope": "track",
                "track_id": track_id,
                "title": title,
                "artist": artist,
                "album": album,
                "relative_path": rel_path,
                "duration_ms": duration_ms,
            });

            for plugin in &track_plugins {
                if !clear_cache
                    && !should_auto_run_plugin(db, cfg, plugin, "track", track_id).await
                {
                    continue;
                }
                let _permit = sem.clone().acquire_owned().await?;
                match query_with_cache(db, cfg, plugin, "track", track_id, &base_payload).await {
                    Ok(Some(resp)) => {
                        if apply_plugin_response(db, cfg, &http, plugin, "track", track_id, &resp)
                            .await
                            .is_ok()
                        {
                            enriched += 1;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        warn!(plugin = %plugin.info.name, track_id, error = %e, "track plugin query failed");
                    }
                }
            }
        }
    }

    // 3. Artists
    let artist_plugins: Vec<_> = plugins
        .iter()
        .filter(|p| p.info.capabilities.iter().any(|c| c == "artist"))
        .cloned()
        .collect();
    if !artist_plugins.is_empty() {
        for &artist_id in artist_ids {
            if clear_cache {
                let _ = sqlx::query(
                    "DELETE FROM plugin_cache WHERE entity_type = 'artist' AND entity_id = ?",
                )
                .bind(artist_id)
                .execute(&db.write)
                .await;
            }
            let row: Option<(String,)> = sqlx::query_as(
                "SELECT COALESCE(override_name, cached_name) FROM artists WHERE id = ?",
            )
            .bind(artist_id)
            .fetch_optional(&db.read)
            .await?;

            let Some((name,)) = row else {
                continue;
            };

            let base_payload = serde_json::json!({
                "scope": "artist",
                "artist_id": artist_id,
                "name": name,
            });

            for plugin in &artist_plugins {
                if !clear_cache
                    && !should_auto_run_plugin(db, cfg, plugin, "artist", artist_id).await
                {
                    continue;
                }
                let _permit = sem.clone().acquire_owned().await?;
                match query_with_cache(db, cfg, plugin, "artist", artist_id, &base_payload).await {
                    Ok(Some(resp)) => {
                        if apply_plugin_response(db, cfg, &http, plugin, "artist", artist_id, &resp)
                            .await
                            .is_ok()
                        {
                            enriched += 1;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        warn!(plugin = %plugin.info.name, artist_id, error = %e, "artist plugin query failed");
                    }
                }
            }
        }
    }

    Ok(enriched)
}

async fn load_plugin_input(
    db: &Database,
    scope: &str,
    entity_id: i64,
    plugin_name: &str,
) -> serde_json::Value {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT input_json FROM entity_plugin_data
         WHERE entity_type = ? AND entity_id = ? AND plugin_name = ?",
    )
    .bind(scope)
    .bind(entity_id)
    .bind(plugin_name)
    .fetch_optional(&db.read)
    .await
    .ok()
    .flatten();

    raw.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}))
}

async fn query_with_cache(
    db: &Database,
    cfg: &AppConfig,
    plugin: &LoadedPlugin,
    scope: &str,
    entity_id: i64,
    base_payload: &serde_json::Value,
) -> Result<Option<PluginQueryResponse>> {
    // Load ONLY this plugin's semistructured input_json from SQLite.
    let plugin_input = load_plugin_input(db, scope, entity_id, &plugin.info.name).await;

    let mut cache_payload = base_payload.clone();
    if let Some(obj) = cache_payload.as_object_mut() {
        obj.insert("plugin_input".to_string(), plugin_input);
    }

    let input_bytes = serde_json::to_vec(&cache_payload)?;
    let input_hash = xxhash64_bytes(&input_bytes);

    let cached: Option<(String, String)> = sqlx::query_as(
        "SELECT plugin_version, input_hash FROM plugin_cache
         WHERE entity_type = ? AND entity_id = ? AND plugin_name = ?",
    )
    .bind(scope)
    .bind(entity_id)
    .bind(&plugin.info.name)
    .fetch_optional(&db.read)
    .await?;

    if let Some((ver, hash)) = cached
        && ver == plugin.info.version
        && hash == input_hash
    {
        debug!(plugin = %plugin.info.name, scope, entity_id, "plugin cache hit");
        return Ok(None);
    }

    // Attach ONLY this plugin's config block (e.g. API keys) right before execution.
    // Never hashed into plugin_cache or persisted to SQLite.
    let mut exec_payload = cache_payload;
    if let Some(obj) = exec_payload.as_object_mut() {
        obj.insert(
            "plugin_config".to_string(),
            cfg.plugin_config(&plugin.info.name),
        );
    }

    let resp = run_plugin_query(&plugin.path, &exec_payload, cfg.scanning.plugin_timeout_secs).await?;

    if resp.cacheable.unwrap_or(true) {
        let resp_json = serde_json::to_string(&resp)?;
        sqlx::query(
            "INSERT INTO plugin_cache (entity_type, entity_id, plugin_name, plugin_version, input_hash, result_json)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(entity_type, entity_id, plugin_name) DO UPDATE SET
                plugin_version = excluded.plugin_version,
                input_hash = excluded.input_hash,
                result_json = excluded.result_json,
                updated_at = datetime('now')",
        )
        .bind(scope)
        .bind(entity_id)
        .bind(&plugin.info.name)
        .bind(&plugin.info.version)
        .bind(&input_hash)
        .bind(&resp_json)
        .execute(&db.write)
        .await?;
    }

    Ok(Some(resp))
}

async fn fetch_remote_image(
    http: &reqwest::Client,
    url: &str,
    default_mime: Option<&str>,
    fallback_mime: &str,
) -> Option<(Vec<u8>, String)> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    match http.get(url).send().await {
        Ok(r) if r.status().is_success() => {
            let mime = r
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.split(';').next().unwrap_or(s).trim().to_string())
                .or_else(|| default_mime.map(ToString::to_string))
                .unwrap_or_else(|| fallback_mime.to_string());
            if let Ok(bytes) = r.bytes().await
                && !bytes.is_empty()
                && bytes.len() <= MAX_REMOTE_ART_BYTES
            {
                return Some((bytes.to_vec(), mime));
            }
        }
        Ok(r) => {
            warn!(url = %url, status = %r.status(), "failed to download plugin image url");
        }
        Err(e) => {
            warn!(url = %url, error = %e, "error downloading plugin image url");
        }
    }
    None
}

async fn fetch_plugin_art(
    http: &reqwest::Client,
    resp: &PluginQueryResponse,
) -> Option<(Vec<u8>, String)> {
    if let Some(ref art_p) = resp.art_path
        && let Ok(bytes) = std::fs::read(art_p)
        && !bytes.is_empty()
    {
        let mime = resp
            .art_mime
            .clone()
            .unwrap_or_else(|| "image/jpeg".to_string());
        return Some((bytes, mime));
    }

    let url = resp
        .art_url
        .as_deref()
        .or_else(|| resp.art_options.first().map(|o| o.url.as_str()));
    if let Some(url) = url {
        return fetch_remote_image(http, url, resp.art_mime.as_deref(), "image/jpeg").await;
    }

    None
}

async fn fetch_plugin_logo(
    http: &reqwest::Client,
    resp: &PluginQueryResponse,
) -> Option<(Vec<u8>, String)> {
    if let Some(ref logo_p) = resp.logo_path
        && let Ok(bytes) = std::fs::read(logo_p)
        && !bytes.is_empty()
    {
        let mime = resp
            .logo_mime
            .clone()
            .unwrap_or_else(|| "image/png".to_string());
        return Some((bytes, mime));
    }

    let url = resp
        .logo_url
        .as_deref()
        .or_else(|| resp.logo_options.first().map(|o| o.url.as_str()));
    if let Some(url) = url {
        return fetch_remote_image(http, url, resp.logo_mime.as_deref(), "image/png").await;
    }

    None
}

/// Determines whether `plugin` should automatically run for `(scope, entity_id)`
/// based on its configured `auto_mode` (`full_override`, `full`, or `exact`).
async fn should_auto_run_plugin(
    db: &Database,
    cfg: &AppConfig,
    plugin: &LoadedPlugin,
    scope: &str,
    entity_id: i64,
) -> bool {
    match cfg.plugin_auto_mode(&plugin.info.name) {
        PluginAutoMode::FullOverride => true,
        PluginAutoMode::Full => plugin_can_fill_missing(db, plugin, scope, entity_id).await,
        PluginAutoMode::Exact => {
            has_explicit_plugin_input(db, scope, entity_id, &plugin.info.name).await
        }
    }
}

/// Returns true if an admin has saved at least one non-empty explicit platform ID
/// for `(scope, entity_id, plugin_name)` in `entity_plugin_data.input_json`.
async fn has_explicit_plugin_input(
    db: &Database,
    scope: &str,
    entity_id: i64,
    plugin_name: &str,
) -> bool {
    let input = load_plugin_input(db, scope, entity_id, plugin_name).await;
    input.as_object().is_some_and(|obj| {
        obj.values().any(|v| match v {
            serde_json::Value::String(s) => !s.trim().is_empty(),
            serde_json::Value::Number(_) => true,
            _ => false,
        })
    })
}

/// Checks whether `plugin` can actually provide something currently missing on `(scope, entity_id)`.
/// For example, an art-only plugin is skipped when the entity already has art.
async fn plugin_can_fill_missing(
    db: &Database,
    plugin: &LoadedPlugin,
    scope: &str,
    entity_id: i64,
) -> bool {
    let provides = plugin.info.provides.get(scope);
    let provides_art = provides
        .map(|v| v.is_empty() || v.iter().any(|s| s == "art"))
        .unwrap_or(true);
    let provides_logo = provides
        .map(|v| v.iter().any(|s| s == "logo"))
        .unwrap_or(false);
    let provides_meta = provides
        .map(|v| v.is_empty() || v.iter().any(|s| s == "metadata"))
        .unwrap_or(true);

    match scope {
        "album" => {
            let row: Option<(bool, bool)> = sqlx::query_as(
                "SELECT
                    (art_id IS NULL AND override_art_id IS NULL),
                    (label IS NULL OR genres IS NULL OR description IS NULL OR release_date IS NULL OR (cached_year IS NULL AND override_year IS NULL))
                 FROM albums WHERE id = ?",
            )
            .bind(entity_id)
            .fetch_optional(&db.read)
            .await
            .ok()
            .flatten();
            let Some((missing_art, missing_meta)) = row else {
                return false;
            };
            (provides_art && missing_art) || (provides_meta && missing_meta)
        }
        "artist" => {
            let row: Option<(bool, bool, bool)> = sqlx::query_as(
                "SELECT
                    (art_id IS NULL AND override_art_id IS NULL),
                    (logo_art_id IS NULL),
                    (bio IS NULL OR country IS NULL OR active_years IS NULL OR genres IS NULL)
                 FROM artists WHERE id = ?",
            )
            .bind(entity_id)
            .fetch_optional(&db.read)
            .await
            .ok()
            .flatten();
            let Some((missing_art, missing_logo, missing_meta)) = row else {
                return false;
            };
            (provides_art && missing_art)
                || (provides_logo && missing_logo)
                || (provides_meta && missing_meta)
        }
        _ => true,
    }
}

/// Returns true if the album or artist has an explicit admin-uploaded override art (`override_art_id`).
async fn entity_has_admin_override_art(db: &Database, scope: &str, entity_id: i64) -> bool {
    let sql = match scope {
        "album" => "SELECT 1 FROM albums WHERE id = ? AND override_art_id IS NOT NULL",
        "artist" => "SELECT 1 FROM artists WHERE id = ? AND override_art_id IS NOT NULL",
        _ => return false,
    };
    sqlx::query_scalar::<_, i64>(sql)
        .bind(entity_id)
        .fetch_optional(&db.read)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// Returns true if the album or artist already has admin-uploaded, folder, or embedded art.
async fn entity_has_local_art(db: &Database, scope: &str, entity_id: i64) -> bool {
    let sql = match scope {
        "album" => {
            "SELECT 1 FROM albums al
             LEFT JOIN art_assets aa ON aa.id = al.art_id
             WHERE al.id = ?
               AND (al.override_art_id IS NOT NULL
                    OR (al.art_id IS NOT NULL AND COALESCE(aa.source, '') IN ('admin', 'folder', 'embedded')))"
        }
        "artist" => {
            "SELECT 1 FROM artists ar
             LEFT JOIN art_assets aa ON aa.id = ar.art_id
             WHERE ar.id = ?
               AND (ar.override_art_id IS NOT NULL
                    OR (ar.art_id IS NOT NULL AND COALESCE(aa.source, '') IN ('admin', 'folder', 'embedded')))"
        }
        _ => return false,
    };

    sqlx::query_scalar::<_, i64>(sql)
        .bind(entity_id)
        .fetch_optional(&db.read)
        .await
        .ok()
        .flatten()
        .is_some()
}

async fn apply_plugin_response(
    db: &Database,
    cfg: &AppConfig,
    http: &reqwest::Client,
    plugin: &LoadedPlugin,
    scope: &str,
    entity_id: i64,
    resp: &PluginQueryResponse,
) -> Result<()> {
    if !resp.matched.unwrap_or(true) {
        return Ok(());
    }

    // Persist resolved IDs, permalink, and raw metadata per plugin (preserving admin input_json).
    if matches!(scope, "artist" | "album" | "track") {
        let resolved_str = if resp.resolved_inputs.is_object() {
            serde_json::to_string(&resp.resolved_inputs)?
        } else {
            "{}".to_string()
        };
        let meta_str = resp
            .metadata
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?
            .unwrap_or_else(|| "{}".to_string());

        sqlx::query(
            "INSERT INTO entity_plugin_data (entity_type, entity_id, plugin_name, resolved_json, permalink, metadata_json)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(entity_type, entity_id, plugin_name) DO UPDATE SET
                resolved_json = CASE WHEN excluded.resolved_json != '{}' THEN excluded.resolved_json ELSE entity_plugin_data.resolved_json END,
                permalink = COALESCE(excluded.permalink, entity_plugin_data.permalink),
                metadata_json = CASE WHEN excluded.metadata_json != '{}' THEN excluded.metadata_json ELSE entity_plugin_data.metadata_json END,
                updated_at = datetime('now')",
        )
        .bind(scope)
        .bind(entity_id)
        .bind(&plugin.info.name)
        .bind(&resolved_str)
        .bind(&resp.permalink)
        .bind(&meta_str)
        .execute(&db.write)
        .await?;
    }

    let auto_mode = cfg.plugin_auto_mode(&plugin.info.name);
    match scope {
        "album" => {
            let can_write_art = match auto_mode {
                PluginAutoMode::FullOverride => {
                    !entity_has_admin_override_art(db, "album", entity_id).await
                }
                PluginAutoMode::Full | PluginAutoMode::Exact => {
                    !entity_has_local_art(db, "album", entity_id).await
                }
            };
            if can_write_art
                && let Some((bytes, mime)) = fetch_plugin_art(http, resp).await
                && let Ok(aid) =
                    store_art_asset(db, &cfg.paths.art_cache_dir, &bytes, &mime, "plugin").await
            {
                let _ = sqlx::query(
                    "UPDATE albums SET art_id = ?, updated_at = datetime('now')
                     WHERE id = ? AND override_art_id IS NULL",
                )
                .bind(aid)
                .bind(entity_id)
                .execute(&db.write)
                .await;
            }

            let meta = resp.metadata.as_ref();
            let genres_json = meta
                .filter(|m| !m.genres.is_empty())
                .and_then(|m| serde_json::to_string(&m.genres).ok());
            let desc = meta.and_then(|m| m.description.as_deref()).filter(|s| !s.trim().is_empty());
            let label = meta.and_then(|m| m.label.as_deref()).filter(|s| !s.trim().is_empty());
            let release_date = meta
                .and_then(|m| m.release_date.as_deref())
                .filter(|s| !s.trim().is_empty());

            if desc.is_some() || label.is_some() || release_date.is_some() || genres_json.is_some() || resp.year.is_some() {
                let _ = sqlx::query(
                    "UPDATE albums SET
                        description = COALESCE(?, description),
                        label = COALESCE(?, label),
                        release_date = COALESCE(?, release_date),
                        genres = COALESCE(?, genres),
                        cached_year = COALESCE(cached_year, ?),
                        updated_at = datetime('now')
                     WHERE id = ?",
                )
                .bind(desc)
                .bind(label)
                .bind(release_date)
                .bind(genres_json)
                .bind(resp.year)
                .bind(entity_id)
                .execute(&db.write)
                .await;
            }
        }
        "artist" => {
            let can_write_art = match auto_mode {
                PluginAutoMode::FullOverride => {
                    !entity_has_admin_override_art(db, "artist", entity_id).await
                }
                PluginAutoMode::Full | PluginAutoMode::Exact => {
                    !entity_has_local_art(db, "artist", entity_id).await
                }
            };
            if can_write_art
                && let Some((bytes, mime)) = fetch_plugin_art(http, resp).await
                && let Ok(aid) =
                    store_art_asset(db, &cfg.paths.art_cache_dir, &bytes, &mime, "plugin").await
            {
                let _ = sqlx::query(
                    "UPDATE artists SET art_id = ?, updated_at = datetime('now')
                     WHERE id = ? AND override_art_id IS NULL",
                )
                .bind(aid)
                .bind(entity_id)
                .execute(&db.write)
                .await;
            }

            let has_logo: bool = sqlx::query_scalar::<_, i64>(
                "SELECT 1 FROM artists WHERE id = ? AND logo_art_id IS NOT NULL",
            )
            .bind(entity_id)
            .fetch_optional(&db.read)
            .await
            .ok()
            .flatten()
            .is_some();
            if !has_logo
                && let Some((bytes, mime)) = fetch_plugin_logo(http, resp).await
                && let Ok(logo_aid) =
                    store_art_asset(db, &cfg.paths.art_cache_dir, &bytes, &mime, "plugin").await
            {
                let _ = sqlx::query(
                    "UPDATE artists SET logo_art_id = ?, updated_at = datetime('now')
                     WHERE id = ? AND logo_art_id IS NULL",
                )
                .bind(logo_aid)
                .bind(entity_id)
                .execute(&db.write)
                .await;
            }

            if let Some(meta) = resp.metadata.as_ref() {
                let genres_json = (!meta.genres.is_empty())
                    .then(|| serde_json::to_string(&meta.genres).ok())
                    .flatten();
                let bio = meta.bio.as_deref().filter(|s| !s.trim().is_empty());
                let country = meta.country.as_deref().filter(|s| !s.trim().is_empty());
                let active_years = meta.active_years.as_deref().filter(|s| !s.trim().is_empty());

                if bio.is_some() || country.is_some() || active_years.is_some() || genres_json.is_some() {
                    let _ = sqlx::query(
                        "UPDATE artists SET
                            bio = COALESCE(?, bio),
                            country = COALESCE(?, country),
                            active_years = COALESCE(?, active_years),
                            genres = COALESCE(?, genres),
                            updated_at = datetime('now')
                         WHERE id = ?",
                    )
                    .bind(bio)
                    .bind(country)
                    .bind(active_years)
                    .bind(genres_json)
                    .bind(entity_id)
                    .execute(&db.write)
                    .await;
                }
            }
        }
        "track" => {
            let _ = sqlx::query(
                "UPDATE tracks SET plugin_match_count = plugin_match_count + 1 WHERE id = ?",
            )
            .bind(entity_id)
            .execute(&db.write)
            .await;
        }
        _ => {}
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub struct LocalAlbumTrack {
    pub id: i64,
    pub title: String,
    pub disc_number: Option<i32>,
    pub track_number: Option<i32>,
    pub duration_ms: i64,
}

/// Canonical alphanumeric form of a track title (Unicode-lowercased, keeping only alphanumeric chars).
pub fn canonical_alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Performs 1-to-1 matching between local album tracks and plugin-supplied tracklist entries
/// using normalized Levenshtein similarity on alphanumeric canonical names.
pub fn match_album_tracks(
    local: &[LocalAlbumTrack],
    remote: &[PluginTrackEntry],
) -> Vec<PluginTrackMatchDto> {
    const MIN_SIMILARITY: f64 = 0.55;

    let local_canon: Vec<String> = local.iter().map(|t| canonical_alnum(&t.title)).collect();
    let remote_canon: Vec<String> = remote.iter().map(|t| canonical_alnum(&t.title)).collect();

    struct Pair {
        li: usize,
        ri: usize,
        sim: f64,
        dur_diff: i64,
        pos_diff: i32,
    }

    let mut pairs: Vec<Pair> = Vec::with_capacity(local.len() * remote.len());
    for (li, lc) in local_canon.iter().enumerate() {
        if lc.is_empty() {
            continue;
        }
        for (ri, rc) in remote_canon.iter().enumerate() {
            if rc.is_empty() {
                continue;
            }
            let sim = strsim::normalized_levenshtein(lc, rc);
            if sim < MIN_SIMILARITY {
                continue;
            }
            let dur_diff = match remote[ri].duration_ms {
                Some(rd) if rd > 0 && local[li].duration_ms > 0 => (local[li].duration_ms - rd).abs(),
                _ => i64::MAX,
            };
            let pos_diff = match (local[li].track_number, remote[ri].track_number) {
                (Some(lt), Some(rt)) => (lt - rt).abs(),
                _ => i32::MAX,
            };
            pairs.push(Pair {
                li,
                ri,
                sim,
                dur_diff,
                pos_diff,
            });
        }
    }

    pairs.sort_by(|a, b| {
        b.sim
            .partial_cmp(&a.sim)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.dur_diff.cmp(&b.dur_diff))
            .then_with(|| a.pos_diff.cmp(&b.pos_diff))
    });

    let mut used_local = vec![false; local.len()];
    let mut used_remote = vec![false; remote.len()];
    let mut assigned: Vec<Option<(usize, f64)>> = vec![None; local.len()];

    for p in pairs {
        if !used_local[p.li] && !used_remote[p.ri] {
            used_local[p.li] = true;
            used_remote[p.ri] = true;
            assigned[p.li] = Some((p.ri, p.sim));
        }
    }

    local
        .iter()
        .enumerate()
        .map(|(li, lt)| {
            if let Some((ri, sim)) = assigned[li] {
                let rt = &remote[ri];
                let prop_title = rt.title.trim().to_string();
                let prop_disc = rt.disc_number.or(lt.disc_number);
                let prop_track = rt.track_number.or(lt.track_number);
                let changed = prop_title != lt.title
                    || prop_disc != lt.disc_number
                    || prop_track != lt.track_number;
                PluginTrackMatchDto {
                    track_id: lt.id,
                    current_title: lt.title.clone(),
                    current_disc_number: lt.disc_number,
                    current_track_number: lt.track_number,
                    proposed_title: Some(prop_title),
                    proposed_disc_number: prop_disc,
                    proposed_track_number: prop_track,
                    proposed_disc_subtitle: rt.disc_subtitle.clone(),
                    similarity: (sim * 1000.0).round() / 1000.0,
                    matched: true,
                    changed,
                }
            } else {
                PluginTrackMatchDto {
                    track_id: lt.id,
                    current_title: lt.title.clone(),
                    current_disc_number: lt.disc_number,
                    current_track_number: lt.track_number,
                    proposed_title: None,
                    proposed_disc_number: None,
                    proposed_track_number: None,
                    proposed_disc_subtitle: None,
                    similarity: 0.0,
                    matched: false,
                    changed: false,
                }
            }
        })
        .collect()
}

/// Runs a declared `sync_tracks` album plugin action and returns a preview of 1-to-1 matched
/// track updates without mutating the `tracks` table.
pub async fn preview_album_track_sync(
    db: &Database,
    cfg: &AppConfig,
    plugin_name: &str,
    action_id: &str,
    album_id: i64,
) -> Result<Option<PluginTrackSyncPreviewDto>> {
    if !cfg.features.plugins {
        return Ok(None);
    }
    let plugins = discover_all_plugins(cfg).await;
    let Some(plugin) = plugins.into_iter().find(|p| p.info.name == plugin_name) else {
        return Ok(None);
    };
    let Some(action_def) = plugin
        .info
        .actions
        .get("album")
        .and_then(|list| list.iter().find(|a| a.id == action_id))
        .cloned()
    else {
        return Ok(None);
    };

    #[allow(clippy::type_complexity)]
    let album_row: Option<(
        String,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT COALESCE(al.override_title, al.cached_title),
                COALESCE(al.override_year, al.cached_year),
                COALESCE(ar.override_name, ar.cached_name),
                COALESCE(NULLIF(TRIM(al.override_label), ''), al.label),
                al.release_date,
                al.release_country,
                al.catalog_number,
                al.release_format,
                al.description,
                al.genres
         FROM albums al LEFT JOIN artists ar ON ar.id = al.album_artist_id
         WHERE al.id = ?",
    )
    .bind(album_id)
    .fetch_optional(&db.read)
    .await?;
    let Some((
        title,
        year,
        artist_name,
        cur_label,
        cur_release_date,
        cur_release_country,
        cur_catalog_number,
        cur_release_format,
        cur_description,
        cur_genres_json,
    )) = album_row
    else {
        return Ok(None);
    };
    let cur_genres: Vec<String> = cur_genres_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();

    let local_rows: Vec<(i64, String, Option<i32>, Option<i32>, i64)> = sqlx::query_as(
        "SELECT t.id,
                COALESCE(t.override_title, t.cached_title),
                COALESCE(t.override_disc_number, t.cached_disc_number),
                COALESCE(t.override_track_number, t.cached_track_number),
                mf.duration_ms
         FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
         WHERE t.album_id = ? AND mf.missing = 0
         ORDER BY COALESCE(t.override_disc_number, t.cached_disc_number, 1),
                  COALESCE(t.override_track_number, t.cached_track_number, 9999),
                  t.id ASC",
    )
    .bind(album_id)
    .fetch_all(&db.read)
    .await?;

    let local_tracks: Vec<LocalAlbumTrack> = local_rows
        .into_iter()
        .map(|(id, title, disc_number, track_number, duration_ms)| LocalAlbumTrack {
            id,
            title,
            disc_number,
            track_number,
            duration_ms,
        })
        .collect();

    let plugin_input = load_plugin_input(db, "album", album_id, &plugin.info.name).await;
    let payload = serde_json::json!({
        "scope": "album",
        "action": action_id,
        "album_id": album_id,
        "title": title,
        "artist": artist_name,
        "year": year,
        "track_count": local_tracks.len(),
        "tracks": local_tracks.iter().map(|t| serde_json::json!({
            "track_number": t.track_number,
            "disc_number": t.disc_number,
            "title": t.title,
            "duration_ms": t.duration_ms
        })).collect::<Vec<_>>(),
        "plugin_input": plugin_input,
        "plugin_config": cfg.plugin_config(&plugin.info.name),
    });

    let resp = run_plugin_query(&plugin.path, &payload, cfg.scanning.plugin_timeout_secs).await?;

    // Persist resolved plugin permalink/inputs if matched
    if resp.matched == Some(true)
        && (resp.permalink.is_some() || !resp.resolved_inputs.is_null())
    {
        let resolved_json = serde_json::to_string(&resp.resolved_inputs)
            .unwrap_or_else(|_| "{}".to_string());
        let _ = sqlx::query(
            "INSERT INTO entity_plugin_data
                (entity_type, entity_id, plugin_name, input_json, resolved_json, permalink, updated_at)
             VALUES ('album', ?, ?, '{}', ?, ?, datetime('now'))
             ON CONFLICT(entity_type, entity_id, plugin_name) DO UPDATE SET
                resolved_json = CASE WHEN excluded.resolved_json != 'null' AND excluded.resolved_json != '{}' THEN excluded.resolved_json ELSE entity_plugin_data.resolved_json END,
                permalink = COALESCE(excluded.permalink, entity_plugin_data.permalink),
                updated_at = datetime('now')",
        )
        .bind(album_id)
        .bind(&plugin.info.name)
        .bind(&resolved_json)
        .bind(&resp.permalink)
        .execute(&db.write)
        .await;
    }

    let matched = resp.matched == Some(true);
    let album_preview = if matched {
        let meta = resp.metadata.as_ref();
        let proposed_title = resp
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_year = resp.year.filter(|&y| y > 0);
        let proposed_label = meta
            .and_then(|m| m.label.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_release_date = meta
            .and_then(|m| m.release_date.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_release_country = meta
            .and_then(|m| m.country.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_catalog_number = meta
            .and_then(|m| m.catalog_number.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_release_format = meta
            .and_then(|m| m.release_format.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_description = meta
            .and_then(|m| m.description.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let proposed_genres = meta.map(|m| m.genres.clone()).unwrap_or_default();

        let title_changed = proposed_title
            .as_deref()
            .is_some_and(|p| p != title.as_str());
        let year_changed = proposed_year.is_some() && proposed_year != year;
        let label_changed = proposed_label.is_some() && proposed_label != cur_label;
        let release_date_changed =
            proposed_release_date.is_some() && proposed_release_date != cur_release_date;
        let country_changed =
            proposed_release_country.is_some() && proposed_release_country != cur_release_country;
        let catno_changed =
            proposed_catalog_number.is_some() && proposed_catalog_number != cur_catalog_number;
        let format_changed =
            proposed_release_format.is_some() && proposed_release_format != cur_release_format;
        let desc_changed =
            proposed_description.is_some() && proposed_description != cur_description;
        let genres_changed = !proposed_genres.is_empty() && proposed_genres != cur_genres;

        let changed = title_changed
            || year_changed
            || label_changed
            || release_date_changed
            || country_changed
            || catno_changed
            || format_changed
            || desc_changed
            || genres_changed;

        Some(PluginAlbumMetadataPreviewDto {
            current_title: title,
            proposed_title,
            current_year: year,
            proposed_year,
            current_label: cur_label,
            proposed_label,
            current_release_date: cur_release_date,
            proposed_release_date,
            current_release_country: cur_release_country,
            proposed_release_country,
            current_catalog_number: cur_catalog_number,
            proposed_catalog_number,
            current_release_format: cur_release_format,
            proposed_release_format,
            current_description: cur_description,
            proposed_description,
            current_genres: cur_genres,
            proposed_genres,
            changed,
        })
    } else {
        None
    };

    let matches = match_album_tracks(&local_tracks, &resp.tracks);
    Ok(Some(PluginTrackSyncPreviewDto {
        plugin_name: plugin.info.name.clone(),
        plugin_display_name: plugin
            .info
            .display_name
            .clone()
            .unwrap_or_else(|| plugin.info.name.clone()),
        action_id: action_def.id,
        action_label: action_def.label,
        permalink: resp.permalink,
        matched,
        album: album_preview,
        remote_track_count: resp.tracks.len(),
        matches,
    }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::tempdir;

    #[tokio::test]
    async fn discovers_and_queries_mock_plugin_with_inputs() {
        let dir = tempdir().unwrap();
        let script = dir.path().join("mock-plugin.sh");
        std::fs::write(
            &script,
            r#"#!/bin/sh
if [ "$2" = "--info" ]; then
  echo '{"name":"mock","display_name":"Mock Provider","version":"1.0.0","capabilities":["album","track"],"inputs":{"album":[{"key":"release_id","label":"Mock Release ID","kind":"id_or_url"}]}}'
elif [ "$2" = "--query" ]; then
  cat >/dev/null
  echo '{"matched":true,"year":1999,"permalink":"https://example.com/1","resolved_inputs":{"release_id":"1"}}'
fi
"#,
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let found = discover_plugins(dir.path(), 5).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].info.name, "mock");
        assert_eq!(found[0].info.inputs.get("album").unwrap()[0].key, "release_id");

        let resp = run_plugin_query(&script, &serde_json::json!({"scope":"track"}), 5)
            .await
            .unwrap();
        assert_eq!(resp.matched, Some(true));
        assert_eq!(resp.year, Some(1999));
        assert_eq!(resp.permalink.as_deref(), Some("https://example.com/1"));
    }

    #[test]
    fn matches_album_tracks_by_canonical_alnum_levenshtein() {
        assert_eq!(canonical_alnum("Still Loving You! (1984)"), "stilllovingyou1984");
        assert_eq!(canonical_alnum("Rock You Like a Hurricane"), "rockyoulikeahurricane");

        let local = vec![
            LocalAlbumTrack {
                id: 1,
                title: "rock you like a hurricane!".into(),
                disc_number: None,
                track_number: None,
                duration_ms: 252_000,
            },
            LocalAlbumTrack {
                id: 2,
                title: "Stil Lovin You".into(),
                disc_number: Some(1),
                track_number: Some(1),
                duration_ms: 386_000,
            },
            LocalAlbumTrack {
                id: 3,
                title: "Completely Unrelated Hidden Bonus".into(),
                disc_number: Some(1),
                track_number: Some(99),
                duration_ms: 60_000,
            },
        ];
        let remote = vec![
            PluginTrackEntry {
                title: "Rock You Like A Hurricane".into(),
                track_number: Some(2),
                disc_number: Some(1),
                disc_subtitle: None,
                duration_ms: Some(252_000),
            },
            PluginTrackEntry {
                title: "Still Loving You".into(),
                track_number: Some(9),
                disc_number: Some(1),
                disc_subtitle: None,
                duration_ms: Some(386_000),
            },
        ];

        let out = match_album_tracks(&local, &remote);
        assert_eq!(out.len(), 3);
        assert!(out[0].matched);
        assert_eq!(out[0].proposed_title.as_deref(), Some("Rock You Like A Hurricane"));
        assert_eq!(out[0].proposed_track_number, Some(2));
        assert_eq!(out[0].proposed_disc_number, Some(1));
        assert!(out[0].changed);

        assert!(out[1].matched);
        assert_eq!(out[1].proposed_title.as_deref(), Some("Still Loving You"));
        assert_eq!(out[1].proposed_track_number, Some(9));
        assert!(out[1].similarity >= 0.8);

        assert!(!out[2].matched);
        assert!(out[2].proposed_title.is_none());
    }
}

use crate::api::external::RequestContext;
use crate::api::{AppState, resolve_current_user};
use crate::auth::{LEGACY_SESSION_COOKIE_NAME, SESSION_COOKIE_NAME};
use crate::db::Database;
use crate::jobs::{JobExecutor, JobKind};
use crate::scanner::codec::AudioFormat;
use axum::body::Body;
use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum_extra::extract::CookieJar;
use futures_util::StreamExt;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

const STREAM_COUNT_THRESHOLD_PCT: u64 = 40;
const SESSION_TTL: Duration = Duration::from_secs(2 * 60 * 60);

struct StreamSession {
    track_id: i64,
    bytes_served: u64,
    total_bytes: u64,
    counted: bool,
    last_activity: Instant,
}

/// In-memory per-session stream progression tracker for both Web and UPnP/DLNA clients.
/// Keeps at most one active track per session; requesting a new track stops tracking the previous one.
#[derive(Default)]
pub struct StreamTracker {
    sessions: Mutex<HashMap<String, StreamSession>>,
}

impl StreamTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `bytes` streamed for `(session_key, track_id)`.
    /// Returns `true` exactly once when the session crosses the playback threshold.
    pub fn record_bytes(
        &self,
        session_key: &str,
        track_id: i64,
        bytes: u64,
        total_bytes: u64,
    ) -> bool {
        if total_bytes == 0 || bytes == 0 {
            return false;
        }
        let now = Instant::now();
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 256 {
            map.retain(|_, s| now.duration_since(s.last_activity) < SESSION_TTL);
        }

        let entry = map
            .entry(session_key.to_string())
            .or_insert_with(|| StreamSession {
                track_id,
                bytes_served: 0,
                total_bytes,
                counted: false,
                last_activity: now,
            });

        if entry.track_id != track_id {
            *entry = StreamSession {
                track_id,
                bytes_served: 0,
                total_bytes,
                counted: false,
                last_activity: now,
            };
        }

        entry.total_bytes = total_bytes;
        entry.last_activity = now;
        entry.bytes_served = entry.bytes_served.saturating_add(bytes);

        if !entry.counted
            && entry.bytes_served.saturating_mul(100)
                >= entry.total_bytes.saturating_mul(STREAM_COUNT_THRESHOLD_PCT)
        {
            entry.counted = true;
            true
        } else {
            false
        }
    }

    /// Marks `(session_key, track_id)` as counted (used by `/api/tracks/{id}/played`
    /// to avoid double-counting with backend stream tracking). Returns `true` if not yet counted.
    pub fn mark_counted(&self, session_key: &str, track_id: i64) -> bool {
        let now = Instant::now();
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        match map.get_mut(session_key) {
            Some(s) if s.track_id == track_id => {
                s.last_activity = now;
                if s.counted {
                    false
                } else {
                    s.counted = true;
                    true
                }
            }
            _ => {
                map.insert(
                    session_key.to_string(),
                    StreamSession {
                        track_id,
                        bytes_served: 0,
                        total_bytes: 0,
                        counted: true,
                        last_activity: now,
                    },
                );
                true
            }
        }
    }
}

pub fn build_session_key(
    jar: &CookieJar,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> String {
    if let Some(cookie) = jar
        .get(SESSION_COOKIE_NAME)
        .or_else(|| jar.get(LEGACY_SESSION_COOKIE_NAME))
    {
        let token = cookie.value().trim();
        if !token.is_empty() {
            return format!("session:{token}");
        }
    }

    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
        })
        .or_else(|| peer.map(|a| a.ip().to_string()))
        .unwrap_or_else(|| "unknown".to_string());

    let ua: String = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(96)
        .collect();

    format!("ip:{ip}|ua:{ua}")
}

pub async fn increment_track_stream_count(
    db: &Database,
    jobs: &Arc<JobExecutor>,
    playlists_enabled: bool,
    track_id: i64,
) {
    let _ = sqlx::query(
        "UPDATE tracks SET stream_count = stream_count + 1, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(track_id)
    .execute(&db.write)
    .await;

    if playlists_enabled
        && let Ok(pids) = sqlx::query_scalar::<_, i64>(
            "SELECT DISTINCT playlist_id FROM playlist_tracks WHERE track_id = ?",
        )
        .bind(track_id)
        .fetch_all(&db.read)
        .await
    {
        for pid in pids {
            jobs.enqueue(JobKind::PlaylistCollage(pid));
        }
    }
}

/// Streams a track's audio file with full HTTP `Range` support (seeking) and DLNA headers.
/// Automatically resolves `.upnplay` placeholder tracks to their surviving physical target file.
pub async fn stream_track(
    State(state): State<AppState>,
    jar: CookieJar,
    ctx: Option<Extension<RequestContext>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Path(track_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let row: Option<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT
            mf.media_folder_id AS orig_folder_id,
            mf.relative_path AS orig_rel_path,
            COALESCE(target.media_folder_id, mf.media_folder_id) AS folder_id,
            COALESCE(target.relative_path, mf.relative_path) AS rel_path,
            COALESCE(target.codec, mf.codec) AS codec
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN media_files target ON target.id = mf.target_file_id
         WHERE t.id = ? AND mf.missing = 0 AND mf.dangling = 0",
    )
    .bind(track_id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((orig_folder_id, orig_rel_path, folder_id, rel_path, codec_str)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };

    let req_ctx = ctx.map(|e| e.0).unwrap_or_default();
    let user = resolve_current_user(&state, &jar).await;
    if (req_ctx.is_external || user.is_authenticated())
        && !user.path_filter.matches(&orig_folder_id, &orig_rel_path)
    {
        return Err(StatusCode::NOT_FOUND);
    }

    let cfg = state.config.load();
    let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == folder_id) else {
        return Err(StatusCode::NOT_FOUND);
    };
    let abs_path = folder.path.join(&rel_path);

    let mut file = File::open(&abs_path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let total_len = file
        .metadata()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .len();

    let format = AudioFormat::from_str_code(&codec_str);
    let mime = format.mime_type();
    let dlna_features = format.dlna_profile();

    // Parse optional Range header: "bytes=start-end"
    let range_spec = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| parse_byte_range(s, total_len));

    let (status, start, end) = match range_spec {
        Some((s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
        None => (StatusCode::OK, 0, total_len.saturating_sub(1)),
    };

    if total_len == 0 {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::OK;
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
        return Ok(resp);
    }

    let chunk_len = end - start + 1;
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let limited = file.take(chunk_len);
    let stream_counts_enabled = cfg.features.stream_counts;
    let playlists_enabled = cfg.features.playlists;
    let session_key = build_session_key(&jar, &headers, peer.map(|Extension(ConnectInfo(addr))| addr));
    let tracker = state.stream_tracker.clone();
    let db = state.db.clone();
    let jobs = state.jobs.clone();

    let stream = ReaderStream::new(limited).inspect(move |res| {
        if stream_counts_enabled
            && let Ok(bytes) = res
            && tracker.record_bytes(&session_key, track_id, bytes.len() as u64, total_len)
        {
            let db = db.clone();
            let jobs = jobs.clone();
            tokio::spawn(async move {
                increment_track_stream_count(&db, &jobs, playlists_enabled, track_id).await;
            });
        }
    });

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&chunk_len.to_string()).unwrap(),
    );
    h.insert(
        "transferMode.dlna.org",
        HeaderValue::from_static("Streaming"),
    );
    h.insert(
        "contentFeatures.dlna.org",
        HeaderValue::from_static(dlna_features),
    );
    if status == StatusCode::PARTIAL_CONTENT {
        h.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{total_len}")).unwrap(),
        );
    }
    Ok(resp)
}

/// Admin-only endpoint to preview the original trashed audio file of a pruned placeholder track
/// (instead of streaming the canonical target file).
pub async fn stream_trashed_track(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(track_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    crate::api::require_admin(&state, &jar).await?;

    let row: Option<(String, String, bool)> = sqlx::query_as(
        "SELECT mf.media_folder_id, mf.relative_path, (mf.is_placeholder != 0)
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         WHERE t.id = ? AND mf.missing = 0",
    )
    .bind(track_id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((folder_id, rel_path, is_placeholder)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };
    if !is_placeholder {
        return Err(StatusCode::NOT_FOUND);
    }
    let Some(orig_rel) = rel_path.strip_suffix(".upnplay") else {
        return Err(StatusCode::NOT_FOUND);
    };

    let cfg = state.config.load();
    let Some(trash_path) = crate::dedup::find_trashed_file(&cfg.paths.trash_dir, &folder_id, orig_rel)
    else {
        return Err(StatusCode::NOT_FOUND);
    };

    let mut file = File::open(&trash_path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let total_len = file
        .metadata()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .len();

    let format = AudioFormat::from_path(std::path::Path::new(orig_rel))
        .unwrap_or_else(|| AudioFormat::Other("unknown".into()));
    let mime = format.mime_type();

    let range_spec = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| parse_byte_range(s, total_len));

    let (status, start, end) = match range_spec {
        Some((s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
        None => (StatusCode::OK, 0, total_len.saturating_sub(1)),
    };

    if total_len == 0 {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::OK;
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return Ok(resp);
    }

    let chunk_len = end - start + 1;
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let limited = file.take(chunk_len);
    let stream = ReaderStream::new(limited);

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&chunk_len.to_string()).unwrap(),
    );
    if status == StatusCode::PARTIAL_CONTENT {
        h.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{total_len}")).unwrap(),
        );
    }
    Ok(resp)
}

fn parse_byte_range(header_val: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let rest = header_val.strip_prefix("bytes=")?;
    let first = rest.split(',').next()?.trim();
    let (start_str, end_str) = first.split_once('-')?;

    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }

    let start: u64 = start_str.parse().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_str.is_empty() {
        total_len - 1
    } else {
        end_str.parse::<u64>().ok()?.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_byte_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_byte_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_byte_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_byte_range("bytes=1200-1300", 1000), None);
    }

    #[test]
    fn stream_tracker_counts_once_and_resets_on_track_change() {
        let tracker = StreamTracker::new();
        // Small probe range should not count
        assert!(!tracker.record_bytes("ip:1.2.3.4|ua:WiiM", 10, 100, 10_000));
        // Still below 40%
        assert!(!tracker.record_bytes("ip:1.2.3.4|ua:WiiM", 10, 3_000, 10_000));
        // Crosses 40% -> counts once
        assert!(tracker.record_bytes("ip:1.2.3.4|ua:WiiM", 10, 1_000, 10_000));
        // Further chunks for same track do not double-count
        assert!(!tracker.record_bytes("ip:1.2.3.4|ua:WiiM", 10, 5_000, 10_000));
        assert!(!tracker.mark_counted("ip:1.2.3.4|ua:WiiM", 10));

        // Switching to a new track stops tracking the old one and starts fresh
        assert!(!tracker.record_bytes("ip:1.2.3.4|ua:WiiM", 11, 1_000, 10_000));
        assert!(tracker.record_bytes("ip:1.2.3.4|ua:WiiM", 11, 3_500, 10_000));
    }
}

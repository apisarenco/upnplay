use crate::api::external::RequestContext;
use crate::api::{AppState, resolve_current_user};
use crate::scanner::codec::AudioFormat;
use axum::body::Body;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum_extra::extract::CookieJar;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

/// Streams a track's audio file with full HTTP `Range` support (seeking) and DLNA headers.
/// Automatically resolves `.upnplay` placeholder tracks to their surviving physical target file.
pub async fn stream_track(
    State(state): State<AppState>,
    jar: CookieJar,
    ctx: Option<Extension<RequestContext>>,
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
    let stream = ReaderStream::new(limited);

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
}

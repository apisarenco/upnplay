use crate::api::external::RequestContext;
use crate::api::{AppState, require_feature, resolve_current_user};
use crate::db::library as db_lib;
use crate::scanner::codec::AudioFormat;
use crate::upnp::control_point::{MediaRenderer, RendererStatus};
use crate::upnp::ssdp::resolve_advertised_ip;
use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};

pub async fn list_renderers(
    State(state): State<AppState>,
) -> Result<Json<Vec<MediaRenderer>>, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state.control_point.trigger_discovery();
    Ok(Json(state.control_point.list_renderers().await))
}

pub async fn transport_status(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
) -> Result<Json<RendererStatus>, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    let status = state
        .control_point
        .get_status(&renderer_id)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(Json(status))
}

#[derive(Serialize)]
pub struct CastSessionResp {
    pub queue: Vec<db_lib::TrackDto>,
    pub queue_index: usize,
    pub status: Option<RendererStatus>,
}

pub async fn transport_session(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(renderer_id): Path<String>,
) -> Result<Json<CastSessionResp>, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    let Some((track_ids, raw_idx)) = state.control_point.get_queue(&renderer_id).await else {
        return Err(StatusCode::NOT_FOUND);
    };
    let user = resolve_current_user(&state, &jar).await;
    let queue = db_lib::get_tracks_by_ids(&state.db, &user, &track_ids)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let queue_index = if queue.is_empty() {
        0
    } else if let Some(&active_tid) = track_ids.get(raw_idx) {
        queue
            .iter()
            .position(|t| t.id == active_tid)
            .unwrap_or_else(|| raw_idx.min(queue.len() - 1))
    } else {
        raw_idx.min(queue.len() - 1)
    };
    let status = state.control_point.get_status(&renderer_id).await.ok();
    Ok(Json(CastSessionResp {
        queue,
        queue_index,
        status,
    }))
}

#[derive(Deserialize)]
pub struct PlayQueueReq {
    pub track_ids: Vec<i64>,
    #[serde(default)]
    pub start_index: usize,
}

pub async fn play_queue(
    State(state): State<AppState>,
    ctx: Option<Extension<RequestContext>>,
    Path(renderer_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PlayQueueReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    let Some(track_id) = state
        .control_point
        .set_queue(&renderer_id, body.track_ids, body.start_index)
        .await
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    let is_external = ctx.map(|e| e.0.is_external).unwrap_or(false);
    dispatch_track(&state, &headers, is_external, &renderer_id, track_id).await
}

pub async fn transport_play(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state
        .control_point
        .transport_action(&renderer_id, "Play")
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn transport_pause(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state
        .control_point
        .transport_action(&renderer_id, "Pause")
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn transport_next(
    State(state): State<AppState>,
    ctx: Option<Extension<RequestContext>>,
    Path(renderer_id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    let Some(tid) = state.control_point.step_queue(&renderer_id, 1).await else {
        return Err(StatusCode::NOT_FOUND);
    };
    let is_external = ctx.map(|e| e.0.is_external).unwrap_or(false);
    dispatch_track(&state, &headers, is_external, &renderer_id, tid).await
}

pub async fn transport_prev(
    State(state): State<AppState>,
    ctx: Option<Extension<RequestContext>>,
    Path(renderer_id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    let Some(tid) = state.control_point.step_queue(&renderer_id, -1).await else {
        return Err(StatusCode::NOT_FOUND);
    };
    let is_external = ctx.map(|e| e.0.is_external).unwrap_or(false);
    dispatch_track(&state, &headers, is_external, &renderer_id, tid).await
}

#[derive(Deserialize)]
pub struct SeekReq {
    pub position_ms: i64,
}

pub async fn transport_seek(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
    Json(body): Json<SeekReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state
        .control_point
        .seek(&renderer_id, body.position_ms)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct VolumeReq {
    pub volume: u8,
    pub muted: Option<bool>,
}

pub async fn transport_volume(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
    Json(body): Json<VolumeReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state
        .control_point
        .set_volume(&renderer_id, body.volume, body.muted)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct QueueTracksReq {
    pub track_ids: Vec<i64>,
}

pub async fn queue_next(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
    Json(body): Json<QueueTracksReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state
        .control_point
        .queue_insert_next(&renderer_id, body.track_ids)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn queue_append(
    State(state): State<AppState>,
    Path(renderer_id): Path<String>,
    Json(body): Json<QueueTracksReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.upnp_control_point)?;
    state
        .control_point
        .queue_append(&renderer_id, body.track_ids)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn dispatch_track(
    state: &AppState,
    headers: &HeaderMap,
    is_external: bool,
    renderer_id: &str,
    track_id: i64,
) -> Result<StatusCode, StatusCode> {
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT COALESCE(t.override_title, t.cached_title),
                COALESCE(t.override_artist, ar.override_name, t.cached_artist),
                COALESCE(t.override_album, al.override_title, t.cached_album),
                COALESCE(target.codec, mf.codec)
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN media_files target ON target.id = mf.target_file_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE t.id = ?",
    )
    .bind(track_id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((title, artist, album, codec)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };
    let mime = AudioFormat::from_str_code(&codec).mime_type();
    let stream_url = if is_external {
        let cfg = state.config.load();
        let lan_ip = resolve_advertised_ip(&cfg.server.listen_ip);
        format!("http://{lan_ip}:{}/stream/{track_id}", cfg.server.http_port)
    } else {
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("localhost:8080");
        format!("http://{host}/stream/{track_id}")
    };

    state
        .control_point
        .play_track_uri(renderer_id, &stream_url, mime, &title, &artist, &album)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(StatusCode::NO_CONTENT)
}

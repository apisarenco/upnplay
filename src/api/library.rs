use crate::api::external::RequestContext;
use crate::api::{AppState, require_admin, require_feature, resolve_current_user};
use crate::art::{ArtSize, get_art_asset_sized};
use crate::config::FeaturesConfig;
use crate::db::library as db_lib;
use crate::jobs::JobKind;
use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct UiConfigResponse {
    pub friendly_name: String,
    pub library_id: String,
    pub default_theme: String,
    pub default_view: String,
    pub tabs: Vec<String>,
    pub features: FeaturesConfig,
    pub username: String,
    pub role: String,
    pub is_authenticated: bool,
    pub is_admin: bool,
    pub has_users: bool,
    pub auth_required: bool,
}

fn disabled_features() -> FeaturesConfig {
    FeaturesConfig {
        upnp_media_server: false,
        upnp_control_point: false,
        playlists: false,
        favorites: false,
        search: false,
        stream_counts: false,
        transcoding: false,
        deduplication: false,
        plugins: false,
        inotify: false,
        admin_ui: false,
        tag_writeback: false,
    }
}

pub async fn get_ui_config(
    State(state): State<AppState>,
    jar: CookieJar,
    ctx: Option<Extension<RequestContext>>,
) -> Json<UiConfigResponse> {
    let cfg = state.config.load();
    let req_ctx = ctx.map(|e| e.0).unwrap_or_default();
    let user = resolve_current_user(&state, &jar).await;
    let has_users = !cfg.effective_users().is_empty();

    if req_ctx.is_external && !user.is_authenticated() {
        return Json(UiConfigResponse {
            friendly_name: cfg.server.friendly_name.clone(),
            library_id: String::new(),
            default_theme: cfg.ui.default_theme.clone(),
            default_view: cfg.ui.default_view.clone(),
            tabs: Vec::new(),
            features: disabled_features(),
            username: String::new(),
            role: "anonymous".to_string(),
            is_authenticated: false,
            is_admin: false,
            has_users,
            auth_required: true,
        });
    }

    let admin = cfg.features.admin_ui && user.is_admin();
    Json(UiConfigResponse {
        friendly_name: cfg.server.friendly_name.clone(),
        library_id: state.udn.clone(),
        default_theme: cfg.ui.default_theme.clone(),
        default_view: cfg.ui.default_view.clone(),
        tabs: cfg.effective_tabs_for(user.tabs.as_deref()),
        features: cfg.features.clone(),
        username: user.username.clone(),
        role: user.role.as_str().to_string(),
        is_authenticated: user.is_authenticated(),
        is_admin: admin,
        has_users,
        auth_required: req_ctx.is_external,
    })
}

#[derive(Deserialize)]
pub struct SortQuery {
    pub sort: Option<String>,
    pub dir: Option<String>,
}

pub async fn get_albums(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<SortQuery>,
) -> Result<Json<Vec<db_lib::AlbumDto>>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    let sort = filter_stream_sort(&state, q.sort.as_deref());
    db_lib::list_albums(&state.db, &user, sort, q.dir.as_deref())
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn get_album(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<db_lib::AlbumDetailDto>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    match db_lib::get_album_detail(&state.db, &user, id).await {
        Ok(Some(detail)) => Ok(Json(detail)),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub async fn get_artists(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<SortQuery>,
) -> Result<Json<Vec<db_lib::ArtistDto>>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    let sort = filter_stream_sort(&state, q.sort.as_deref());
    db_lib::list_artists(&state.db, &user, sort, q.dir.as_deref())
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn get_artist(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<db_lib::ArtistDetailDto>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    match db_lib::get_artist_detail(&state.db, &user, id).await {
        Ok(Some(detail)) => Ok(Json(detail)),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub async fn get_artist_tracks(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(q): Query<SortQuery>,
) -> Result<Json<Vec<db_lib::TrackDto>>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    let sort = filter_stream_sort(&state, q.sort.as_deref());
    db_lib::list_artist_tracks(&state.db, &user, id, sort, q.dir.as_deref())
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn get_tracks(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<SortQuery>,
) -> Result<Json<Vec<db_lib::TrackDto>>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    let sort = filter_stream_sort(&state, q.sort.as_deref());
    db_lib::list_tracks(&state.db, &user, sort, q.dir.as_deref())
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[derive(Deserialize)]
pub struct FilesQuery {
    pub folder: Option<String>,
    pub path: Option<String>,
    pub sort: Option<String>,
    pub dir: Option<String>,
}

pub async fn get_files(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<FilesQuery>,
) -> Result<Json<db_lib::FilesListingDto>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    let sort = filter_stream_sort(&state, q.sort.as_deref());
    db_lib::list_files(
        &state.db,
        &user,
        q.folder.as_deref(),
        q.path.as_deref(),
        sort,
        q.dir.as_deref(),
    )
    .await
    .map(Json)
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[derive(Deserialize)]
pub struct FilesTracksReq {
    pub directories: Vec<db_lib::FileDirRef>,
    pub sort: Option<String>,
    pub dir: Option<String>,
}

pub async fn get_files_tracks(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(req): Json<FilesTracksReq>,
) -> Result<Json<Vec<db_lib::TrackDto>>, StatusCode> {
    let user = resolve_current_user(&state, &jar).await;
    let sort = filter_stream_sort(&state, req.sort.as_deref());
    db_lib::list_files_tracks_for_dirs(
        &state.db,
        &user,
        &req.directories,
        sort,
        req.dir.as_deref(),
    )
    .await
    .map(Json)
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[derive(Serialize)]
pub struct TrackInfoDto {
    pub id: i64,
    pub title: String,
    pub artist_name: String,
    pub album_title: String,
    pub disc_number: Option<i32>,
    pub disc_subtitle: Option<String>,
    pub track_number: Option<i32>,
    pub codec: String,
    pub bitrate_kbps: Option<i64>,
    pub duration_ms: i64,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub size_bytes: i64,
    pub file_path: String,
}

pub async fn get_track_info(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<TrackInfoDto>, StatusCode> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: i64,
        title: String,
        artist_name: String,
        album_title: String,
        disc_number: Option<i32>,
        disc_subtitle: Option<String>,
        track_number: Option<i32>,
        codec: String,
        bitrate_kbps: Option<i64>,
        duration_ms: i64,
        sample_rate: Option<i64>,
        bit_depth: Option<i64>,
        size_bytes: i64,
        media_folder_id: String,
        relative_path: String,
    }

    let row = sqlx::query_as::<_, Row>(
        "SELECT
            t.id,
            COALESCE(t.override_title, t.cached_title) AS title,
            COALESCE(ar.override_name, ar.cached_name, t.override_artist, t.cached_artist, 'Unknown Artist') AS artist_name,
            COALESCE(al.override_title, al.cached_title, t.override_album, t.cached_album, 'Unknown Album') AS album_title,
            COALESCE(t.override_disc_number, t.cached_disc_number) AS disc_number,
            t.override_disc_subtitle AS disc_subtitle,
            COALESCE(t.override_track_number, t.cached_track_number) AS track_number,
            mf.codec,
            mf.bitrate_kbps,
            mf.duration_ms,
            mf.sample_rate,
            mf.bit_depth,
            mf.size_bytes,
            mf.media_folder_id,
            mf.relative_path
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN albums al ON al.id = t.album_id
         LEFT JOIN artists ar ON ar.id = al.album_artist_id
         WHERE t.id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;

    let cfg = state.config.load();
    let file_path = cfg
        .paths
        .media_folders
        .iter()
        .find(|f| f.id == row.media_folder_id)
        .map(|f| f.path.join(&row.relative_path).to_string_lossy().to_string())
        .unwrap_or_else(|| row.relative_path.clone());

    Ok(Json(TrackInfoDto {
        id: row.id,
        title: row.title,
        artist_name: row.artist_name,
        album_title: row.album_title,
        disc_number: row.disc_number,
        disc_subtitle: row.disc_subtitle,
        track_number: row.track_number,
        codec: row.codec,
        bitrate_kbps: row.bitrate_kbps,
        duration_ms: row.duration_ms,
        sample_rate: row.sample_rate,
        bit_depth: row.bit_depth,
        size_bytes: row.size_bytes,
        file_path,
    }))
}

pub async fn mark_track_played(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.stream_counts)?;

    sqlx::query("UPDATE tracks SET stream_count = stream_count + 1, updated_at = datetime('now') WHERE id = ?")
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Trigger collage refresh for any playlists containing this track
    if state.config.load().features.playlists
        && let Ok(pids) = sqlx::query_scalar::<_, i64>(
            "SELECT DISTINCT playlist_id FROM playlist_tracks WHERE track_id = ?",
        )
        .bind(id)
        .fetch_all(&state.db.read)
        .await
    {
        for pid in pids {
            state.jobs.enqueue(JobKind::PlaylistCollage(pid));
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: String,
}

pub async fn search(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<SearchQuery>,
) -> Result<Json<db_lib::SearchResultDto>, StatusCode> {
    let cfg = state.config.load();
    require_feature(cfg.features.search)?;
    if q.q.trim().is_empty() {
        return Ok(Json(db_lib::SearchResultDto {
            artists: vec![],
            albums: vec![],
            tracks: vec![],
            playlists: vec![],
        }));
    }
    let user = resolve_current_user(&state, &jar).await;
    db_lib::search_library(&state.db, &user, &q.q, cfg.features.playlists)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[derive(Deserialize)]
pub struct ArtQuery {
    pub size: Option<String>,
    pub thumb: Option<String>,
}

impl ArtQuery {
    fn art_size(&self) -> ArtSize {
        ArtSize::from_query(self.size.as_deref(), self.thumb.as_deref())
    }
}

pub async fn serve_art(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<ArtQuery>,
) -> Result<Response, StatusCode> {
    let Some((path, mime, etag_hash)) = get_art_asset_sized(&state.db, id, q.art_size())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    else {
        return Err(StatusCode::NOT_FOUND);
    };

    let etag = format!("\"{etag_hash}\"");
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim() == etag)
    {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::NOT_MODIFIED;
        if let Ok(val) = HeaderValue::from_str(&etag) {
            resp.headers_mut().insert(header::ETAG, val);
        }
        return Ok(resp);
    }

    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;

    let mut resp = Response::new(Body::from(bytes));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime).unwrap_or(HeaderValue::from_static("image/jpeg")),
    );
    if let Ok(val) = HeaderValue::from_str(&etag) {
        resp.headers_mut().insert(header::ETAG, val);
    }
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    Ok(resp)
}

pub async fn trigger_refresh(
    State(state): State<AppState>,
    jar: CookieJar,
    ctx: Option<Extension<RequestContext>>,
) -> Result<StatusCode, StatusCode> {
    let req_ctx = ctx.map(|e| e.0).unwrap_or_default();
    if req_ctx.is_external {
        require_admin(&state, &jar).await?;
    }
    state.jobs.enqueue(JobKind::FullScan);
    Ok(StatusCode::ACCEPTED)
}

fn filter_stream_sort<'a>(state: &AppState, sort: Option<&'a str>) -> Option<&'a str> {
    if sort == Some("streams") && !state.config.load().features.stream_counts {
        None
    } else {
        sort
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_query_parses_size_and_legacy_thumb_flags() {
        assert_eq!(ArtQuery { size: Some("tiny".into()), thumb: None }.art_size(), ArtSize::Tiny);
        assert_eq!(ArtQuery { size: Some("medium".into()), thumb: None }.art_size(), ArtSize::Medium);
        assert_eq!(ArtQuery { size: Some("large".into()), thumb: None }.art_size(), ArtSize::Large);
        assert_eq!(ArtQuery { size: None, thumb: Some("1".into()) }.art_size(), ArtSize::Medium);
        assert_eq!(ArtQuery { size: None, thumb: Some("true".into()) }.art_size(), ArtSize::Medium);
        assert_eq!(ArtQuery { size: None, thumb: Some("TRUE".into()) }.art_size(), ArtSize::Medium);
        assert_eq!(ArtQuery { size: None, thumb: Some("0".into()) }.art_size(), ArtSize::Large);
        assert_eq!(ArtQuery { size: None, thumb: Some("false".into()) }.art_size(), ArtSize::Large);
        assert_eq!(ArtQuery { size: None, thumb: None }.art_size(), ArtSize::Large);
    }
}

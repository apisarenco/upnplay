use crate::api::admin::{SaveArtSourceReq, decode_data_url, fetch_remote_image};
use crate::api::library::SortQuery;
use crate::api::{AppState, require_feature, resolve_current_user};
use crate::art::store_art_asset;
use crate::auth::generate_share_token;
use crate::db::library as db_lib;
use crate::jobs::{JobKind, ServerEvent};
use axum::Json;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};

async fn require_playlist_owner(
    state: &AppState,
    playlist_id: i64,
    username: &str,
) -> Result<(), StatusCode> {
    let owner: Option<String> =
        sqlx::query_scalar("SELECT owner_username FROM playlists WHERE id = ?")
            .bind(playlist_id)
            .fetch_optional(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match owner {
        Some(ref o) if o == username => Ok(()),
        _ => Err(StatusCode::NOT_FOUND),
    }
}

pub async fn list(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<SortQuery>,
) -> Result<Json<Vec<db_lib::PlaylistDto>>, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    db_lib::list_playlists(&state.db, &user, q.sort.as_deref(), q.dir.as_deref())
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[derive(Deserialize)]
pub struct PlaylistTitleReq {
    pub title: String,
}

#[derive(Serialize)]
pub struct CreatedId {
    pub id: i64,
}

pub async fn create(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<PlaylistTitleReq>,
) -> Result<(StatusCode, Json<CreatedId>), StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    let title = body.title.trim();
    if title.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO playlists (title, owner_username) VALUES (?, ?) RETURNING id",
    )
    .bind(title)
    .bind(&user.username)
    .fetch_one(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(CreatedId { id })))
}

async fn load_playlist_tracks(
    state: &AppState,
    playlist_id: i64,
    viewer_username: &str,
) -> Result<Vec<db_lib::PlaylistTrackEntryDto>, StatusCode> {
    #[derive(sqlx::FromRow)]
    struct Row {
        entry_id: i64,
        position: i64,
        id: i64,
        title: String,
        display_title: Option<String>,
        artist_id: Option<i64>,
        artist_name: String,
        album_id: Option<i64>,
        album_title: String,
        album_artist: Option<String>,
        year: Option<i32>,
        disc_number: Option<i32>,
        disc_subtitle: Option<String>,
        track_number: Option<i32>,
        duration_ms: i64,
        codec: String,
        sample_rate: Option<i64>,
        bit_depth: Option<i64>,
        bitrate_kbps: Option<i64>,
        art_id: Option<i64>,
        stream_count: i64,
        is_placeholder: bool,
        dangling: bool,
        is_favorite: bool,
        has_duplicates: bool,
        has_cleared_duplicates: bool,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT
            pt.id AS entry_id,
            pt.position,
            t.id,
            COALESCE(t.override_title, t.cached_title) AS title,
            t.display_title,
            t.artist_id,
            COALESCE(t.override_artist, ar.override_name, t.cached_artist) AS artist_name,
            t.album_id,
            COALESCE(t.override_album, al.override_title, t.cached_album) AS album_title,
            COALESCE(t.override_album_artist, t.cached_album_artist) AS album_artist,
            COALESCE(t.override_year, al.override_year, t.cached_year) AS year,
            COALESCE(t.override_disc_number, t.cached_disc_number) AS disc_number,
            COALESCE(t.override_disc_subtitle, t.cached_disc_subtitle) AS disc_subtitle,
            COALESCE(t.override_track_number, t.cached_track_number) AS track_number,
            mf.duration_ms,
            mf.codec,
            mf.sample_rate,
            mf.bit_depth,
            mf.bitrate_kbps,
            COALESCE(t.override_art_id, t.art_id, al.override_art_id, al.art_id) AS art_id,
            t.stream_count,
            (mf.is_placeholder != 0) AS is_placeholder,
            (mf.dangling != 0) AS dangling,
            EXISTS(SELECT 1 FROM favorites f WHERE f.username = ? AND f.entity_type = 'track' AND f.entity_id = t.id) AS is_favorite,
            EXISTS(
                SELECT 1 FROM duplicate_members dm
                JOIN duplicate_groups dg ON dg.id = dm.group_id
                WHERE dm.track_id = t.id AND dg.status IN ('weak', 'strong')
            ) AS has_duplicates,
            EXISTS(
                SELECT 1 FROM duplicate_members dm
                JOIN duplicate_groups dg ON dg.id = dm.group_id
                WHERE dm.track_id = t.id AND dg.status IN ('dismissed', 'pruned')
            ) AS has_cleared_duplicates
         FROM playlist_tracks pt
         JOIN tracks t ON t.id = pt.track_id
         JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE pt.playlist_id = ?
         ORDER BY pt.position ASC",
    )
    .bind(viewer_username)
    .bind(playlist_id)
    .fetch_all(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut tracks: Vec<db_lib::TrackDto> = rows
        .iter()
        .map(|r| db_lib::TrackDto {
            id: r.id,
            title: r.title.clone(),
            display_title: r.display_title.clone(),
            artist_id: r.artist_id,
            artist_name: r.artist_name.clone(),
            additional_artists: Vec::new(),
            album_id: r.album_id,
            album_title: r.album_title.clone(),
            album_artist: r.album_artist.clone(),
            year: r.year,
            disc_number: r.disc_number,
            disc_subtitle: r.disc_subtitle.clone(),
            track_number: r.track_number,
            duration_ms: r.duration_ms,
            codec: r.codec.clone(),
            sample_rate: r.sample_rate,
            bit_depth: r.bit_depth,
            bitrate_kbps: r.bitrate_kbps,
            art_id: r.art_id,
            stream_count: r.stream_count,
            is_placeholder: r.is_placeholder,
            dangling: r.dangling,
            is_favorite: r.is_favorite,
            has_duplicates: r.has_duplicates,
            has_cleared_duplicates: r.has_cleared_duplicates,
        })
        .collect();
    db_lib::hydrate_track_artists(&state.db, &mut tracks)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(rows
        .into_iter()
        .zip(tracks)
        .map(|(r, track)| db_lib::PlaylistTrackEntryDto {
            entry_id: r.entry_id,
            position: r.position,
            track,
        })
        .collect())
}

pub async fn get_one(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<db_lib::PlaylistDetailDto>, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;

    let playlist: Option<db_lib::PlaylistDto> = sqlx::query_as(
        "SELECT
            p.id,
            p.title,
            p.owner_username,
            1 AS is_owner,
            p.share_token,
            COALESCE(p.override_art_id, p.art_id) AS art_id,
            COUNT(pt.id) AS track_count,
            COALESCE(SUM(mf.duration_ms), 0) AS total_duration_ms,
            COALESCE(SUM(t.stream_count), 0) AS stream_count,
            EXISTS(SELECT 1 FROM favorites f WHERE f.username = ? AND f.entity_type = 'playlist' AND f.entity_id = p.id) AS is_favorite
         FROM playlists p
         LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
         LEFT JOIN tracks t ON t.id = pt.track_id
         LEFT JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
         WHERE p.id = ? AND p.owner_username = ?
         GROUP BY p.id",
    )
    .bind(&user.username)
    .bind(id)
    .bind(&user.username)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(playlist) = playlist else {
        return Err(StatusCode::NOT_FOUND);
    };

    let tracks = load_playlist_tracks(&state, playlist.id, &user.username).await?;
    Ok(Json(db_lib::PlaylistDetailDto { playlist, tracks }))
}

/// Fetches a playlist by its secret share permalink token.
/// Accessible by any user (including anonymous) and intentionally does NOT apply
/// the viewer's browse path filters so shared playlists remain fully playable.
pub async fn get_shared(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(token): Path<String>,
) -> Result<Json<db_lib::PlaylistDetailDto>, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    let user = resolve_current_user(&state, &jar).await;

    let playlist: Option<db_lib::PlaylistDto> = sqlx::query_as(
        "SELECT
            p.id,
            p.title,
            p.owner_username,
            (p.owner_username = ?) AS is_owner,
            CASE WHEN p.owner_username = ? THEN p.share_token ELSE NULL END AS share_token,
            COALESCE(p.override_art_id, p.art_id) AS art_id,
            COUNT(pt.id) AS track_count,
            COALESCE(SUM(mf.duration_ms), 0) AS total_duration_ms,
            COALESCE(SUM(t.stream_count), 0) AS stream_count,
            EXISTS(SELECT 1 FROM favorites f WHERE f.username = ? AND f.entity_type = 'playlist' AND f.entity_id = p.id) AS is_favorite
         FROM playlists p
         LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
         LEFT JOIN tracks t ON t.id = pt.track_id
         LEFT JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
         WHERE p.share_token = ?
         GROUP BY p.id",
    )
    .bind(&user.username)
    .bind(&user.username)
    .bind(&user.username)
    .bind(trimmed)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(playlist) = playlist else {
        return Err(StatusCode::NOT_FOUND);
    };

    let tracks = load_playlist_tracks(&state, playlist.id, &user.username).await?;
    Ok(Json(db_lib::PlaylistDetailDto { playlist, tracks }))
}

#[derive(Deserialize, Default)]
pub struct SharePlaylistReq {
    #[serde(default)]
    pub regenerate: bool,
}

#[derive(Serialize)]
pub struct SharePlaylistResp {
    pub share_token: String,
    pub share_path: String,
}

pub async fn create_share(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    body: Option<Json<SharePlaylistReq>>,
) -> Result<Json<SharePlaylistResp>, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    let regenerate = body.map(|b| b.0.regenerate).unwrap_or(false);
    let existing: Option<Option<String>> =
        sqlx::query_scalar("SELECT share_token FROM playlists WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let token = match existing.flatten() {
        Some(t) if !regenerate && !t.is_empty() => t,
        _ => {
            let new_token = generate_share_token();
            sqlx::query(
                "UPDATE playlists SET share_token = ?, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(&new_token)
            .bind(id)
            .execute(&state.db.write)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            new_token
        }
    };

    Ok(Json(SharePlaylistResp {
        share_path: format!("/playlists/shared/{token}"),
        share_token: token,
    }))
}

pub async fn revoke_share(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    sqlx::query(
        "UPDATE playlists SET share_token = NULL, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn rename(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<PlaylistTitleReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    sqlx::query("UPDATE playlists SET title = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(body.title.trim())
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_one(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    sqlx::query("DELETE FROM playlists WHERE id = ?")
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct AddTracksReq {
    pub track_ids: Vec<i64>,
}

pub async fn add_tracks(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<AddTracksReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    let max_pos: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), -1) FROM playlist_tracks WHERE playlist_id = ?",
    )
    .bind(id)
    .fetch_one(&state.db.read)
    .await
    .unwrap_or(-1);

    for (idx, tid) in body.track_ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO playlist_tracks (playlist_id, track_id, position) VALUES (?, ?, ?)",
        )
        .bind(id)
        .bind(tid)
        .bind(max_pos + 1 + idx as i64)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    state.jobs.enqueue(JobKind::PlaylistCollage(id));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ReorderReq {
    pub entry_ids: Vec<i64>,
}

pub async fn reorder_tracks(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<ReorderReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    for (pos, entry_id) in body.entry_ids.iter().enumerate() {
        sqlx::query("UPDATE playlist_tracks SET position = ? WHERE id = ? AND playlist_id = ?")
            .bind(pos as i64)
            .bind(entry_id)
            .bind(id)
            .execute(&state.db.write)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    state.jobs.enqueue(JobKind::PlaylistCollage(id));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_track(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((id, entry_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    sqlx::query("DELETE FROM playlist_tracks WHERE id = ? AND playlist_id = ?")
        .bind(entry_id)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    state.jobs.enqueue(JobKind::PlaylistCollage(id));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn upload_art(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    let mut image_bytes: Option<(Vec<u8>, String)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        let mime = field.content_type().unwrap_or("image/jpeg").to_string();
        if let Ok(bytes) = field.bytes().await
            && !bytes.is_empty()
        {
            image_bytes = Some((bytes.to_vec(), mime));
            break;
        }
    }

    let Some((bytes, mime)) = image_bytes else {
        return Err(StatusCode::BAD_REQUEST);
    };

    let art_dir = state.config.load().paths.art_cache_dir.clone();
    let art_id = store_art_asset(&state.db, &art_dir, &bytes, &mime, "admin")
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    sqlx::query("UPDATE playlists SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(art_id)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn save_art_from_source(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<SaveArtSourceReq>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.playlists)?;
    let user = resolve_current_user(&state, &jar).await;
    require_playlist_owner(&state, id, &user.username).await?;

    let (bytes, mime) = match body {
        SaveArtSourceReq::Url { url } => fetch_remote_image(&url).await?,
        SaveArtSourceReq::DataUrl { data_url } => decode_data_url(&data_url)?,
        SaveArtSourceReq::Candidate { .. } => return Err(StatusCode::BAD_REQUEST),
    };

    let art_dir = state.config.load().paths.art_cache_dir.clone();
    let art_id = store_art_asset(&state.db, &art_dir, &bytes, &mime, "admin")
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    sqlx::query("UPDATE playlists SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(art_id)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct FavoritesResponse {
    pub tracks: Vec<db_lib::TrackDto>,
    pub albums: Vec<db_lib::AlbumDto>,
    pub artists: Vec<db_lib::ArtistDto>,
    pub playlists: Vec<db_lib::PlaylistDto>,
}

pub async fn list_favorites(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<FavoritesResponse>, StatusCode> {
    let cfg = state.config.load();
    require_feature(cfg.features.favorites)?;
    let user = resolve_current_user(&state, &jar).await;

    let tracks = db_lib::list_tracks(&state.db, &user, Some("title"), Some("asc"))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .into_iter()
        .filter(|t| t.is_favorite)
        .collect();
    let albums = db_lib::list_albums(&state.db, &user, Some("title"), Some("asc"))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .into_iter()
        .filter(|a| a.is_favorite)
        .collect();
    let artists = db_lib::list_artists(&state.db, &user, Some("name"), Some("asc"))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .into_iter()
        .filter(|a| a.is_favorite)
        .collect();
    let playlists = if cfg.features.playlists {
        db_lib::list_playlists(&state.db, &user, Some("title"), Some("asc"))
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .into_iter()
            .filter(|p| p.is_favorite)
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(FavoritesResponse {
        tracks,
        albums,
        artists,
        playlists,
    }))
}

pub async fn add_favorite(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.favorites)?;
    if !matches!(entity_type.as_str(), "track" | "album" | "artist" | "playlist") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let user = resolve_current_user(&state, &jar).await;
    sqlx::query(
        "INSERT OR IGNORE INTO favorites (username, entity_type, entity_id) VALUES (?, ?, ?)",
    )
    .bind(&user.username)
    .bind(&entity_type)
    .bind(id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_favorite(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_feature(state.config.load().features.favorites)?;
    let user = resolve_current_user(&state, &jar).await;
    sqlx::query("DELETE FROM favorites WHERE username = ? AND entity_type = ? AND entity_id = ?")
        .bind(&user.username)
        .bind(&entity_type)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

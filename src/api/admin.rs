use crate::api::external::{RequestContext, extract_client_key};
use crate::api::{AppState, is_admin, require_admin, require_feature, resolve_current_user};
use crate::art::store_art_asset;
use crate::auth::{
    LEGACY_SESSION_COOKIE_NAME, SESSION_COOKIE_NAME, generate_session_token,
    verify_user_credentials,
};
use crate::db::library::EntityPluginDataDto;
use crate::db::merge::{
    merge_albums, merge_albums_into_target, merge_artists, normalize_album_title,
    normalize_artist_name,
};
use crate::jobs::{JobKind, ServerEvent};
use crate::plugins::PluginInfo;
use crate::scanner::codec::compute_sort_name;
use crate::scanner::hash::xxhash64_bytes;
use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path as StdPath};
use std::time::Duration;

#[derive(Deserialize)]
pub struct LoginReq {
    pub username: String,
    pub password: String,
}

pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    ctx: Option<Extension<RequestContext>>,
    Json(body): Json<LoginReq>,
) -> Result<(CookieJar, StatusCode), Response> {
    let cfg = state.config.load();
    let req_ctx = ctx.map(|e| e.0).unwrap_or_default();

    let client_key = extract_client_key(&headers);
    if let Err(retry_after) = state
        .login_limiter
        .check_and_record(&client_key, cfg.external_access.login_rate_limit_per_minute)
    {
        let mut resp = StatusCode::TOO_MANY_REQUESTS.into_response();
        if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, val);
        }
        return Err(resp);
    }

    let Some(user) = verify_user_credentials(&cfg, &body.username, &body.password) else {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    };

    let token = generate_session_token();
    sqlx::query(
        "INSERT INTO user_sessions (token, username, expires_at)
         VALUES (?, ?, datetime('now', '+7 days'))",
    )
    .bind(&token)
    .bind(&user.username)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

    let mut cookie_builder = Cookie::build((SESSION_COOKIE_NAME, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax);
    if req_ctx.is_https {
        cookie_builder = cookie_builder.secure(true);
    }
    let cookie = cookie_builder.build();

    let jar = jar.remove(Cookie::from(LEGACY_SESSION_COOKIE_NAME));
    Ok((jar.add(cookie), StatusCode::NO_CONTENT))
}

pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> (CookieJar, StatusCode) {
    for name in [SESSION_COOKIE_NAME, LEGACY_SESSION_COOKIE_NAME] {
        if let Some(c) = jar.get(name) {
            let _ = sqlx::query("DELETE FROM user_sessions WHERE token = ?")
                .bind(c.value())
                .execute(&state.db.write)
                .await;
        }
    }
    let jar = jar
        .remove(Cookie::from(SESSION_COOKIE_NAME))
        .remove(Cookie::from(LEGACY_SESSION_COOKIE_NAME));
    (jar, StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct MergeConflictResp {
    pub conflict: bool,
    pub entity_type: &'static str,
    pub target_id: i64,
    pub target_name: String,
}

#[derive(Serialize)]
pub struct EditEntityResp {
    pub id: i64,
    pub merged: bool,
}

#[derive(Deserialize)]
pub struct EditTrackReq {
    pub title: Option<String>,
    pub title_source: Option<String>,
    pub display_title: Option<String>,
    pub display_title_source: Option<String>,
    pub artist: Option<String>,
    pub additional_artists: Option<Vec<String>>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub disc_number: Option<i32>,
    pub disc_total: Option<i32>,
    pub disc_subtitle: Option<String>,
    pub track_number: Option<i32>,
    pub plugin_inputs: Option<HashMap<String, serde_json::Value>>,
}

pub async fn edit_track(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<EditTrackReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;

    let new_artist_id = if let Some(ref artist_name) = body.artist
        && !artist_name.trim().is_empty()
    {
        Some(
            crate::scanner::get_or_create_artist(&state.db, artist_name)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        )
    } else {
        None
    };

    // If album or album_artist is changed, also re-link tracks.album_id
    let new_album_id = if body.album.as_deref().is_some_and(|s| !s.trim().is_empty())
        || body
            .album_artist
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        let cur: Option<(Option<i64>, Option<i64>, String, String, Option<String>, Option<i32>)> =
            sqlx::query_as(
                "SELECT t.artist_id, t.album_id,
                        COALESCE(t.override_artist, t.cached_artist),
                        COALESCE(t.override_album, t.cached_album),
                        COALESCE(t.override_album_artist, t.cached_album_artist),
                        COALESCE(t.override_year, t.cached_year)
                 FROM tracks t WHERE t.id = ?",
            )
            .bind(id)
            .fetch_optional(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        if let Some((cur_artist_id, cur_album_id, cur_artist, cur_album, cur_aa, cur_year)) = cur {
            let eff_album = body
                .album
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&cur_album);
            let eff_aa_id = if let Some(aa) = body
                .album_artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                crate::scanner::get_or_create_artist(&state.db, aa)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else if let Some(aid) = new_artist_id {
                aid
            } else if let Some(aa) = cur_aa.as_deref().filter(|s| !s.trim().is_empty()) {
                crate::scanner::get_or_create_artist(&state.db, aa)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else if let Some(aid) = cur_artist_id {
                aid
            } else {
                crate::scanner::get_or_create_artist(&state.db, &cur_artist)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            };
            let eff_norm_album = normalize_album_title(eff_album);
            let keep_cur_album = if let Some(cur_aid) = cur_album_id {
                let matches: Option<(Option<i64>, String, i64)> = sqlx::query_as(
                    "SELECT album_artist_id, normalized_title, is_compilation FROM albums WHERE id = ?",
                )
                .bind(cur_aid)
                .fetch_optional(&state.db.read)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                let explicit_aa = body
                    .album_artist
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
                matches
                    .filter(|(aa, norm, is_comp)| {
                        *norm == eff_norm_album
                            && (*aa == Some(eff_aa_id) || (*is_comp != 0 && !explicit_aa))
                    })
                    .map(|_| cur_aid)
            } else {
                None
            };
            if let Some(existing_aid) = keep_cur_album {
                Some(existing_aid)
            } else {
                let eff_year = body.year.or(cur_year);
                let cfg = state.config.load();
                Some(
                    crate::scanner::get_or_create_album(
                        &state.db,
                        eff_aa_id,
                        eff_album,
                        eff_year,
                        None,
                        !cfg.has_full_override_plugin(),
                    )
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
                )
            }
        } else {
            None
        }
    } else {
        None
    };

    let title_source = body
        .title_source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let display_title_source = body
        .display_title_source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (mut update_title, mut new_title) = match body.title {
        Some(t) => (true, Some(t)),
        None => (false, None),
    };
    let mut update_display_title = body.display_title.is_some();
    let mut new_display_title = body
        .display_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if title_source.is_some() || matches!(display_title_source, Some("title" | "tags" | "filename")) {
        let meta: Option<(String, Option<String>, String)> = sqlx::query_as(
            "SELECT t.cached_title, t.override_title, mf.relative_path
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ?",
        )
        .bind(id)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        if let Some((cached_title, override_title, rel_path)) = meta {
            let file_stem = std::path::Path::new(&rel_path)
                .file_stem()
                .map(|s| s.to_string_lossy().trim().to_string())
                .filter(|s| !s.is_empty());

            match title_source {
                Some("tags") => {
                    update_title = true;
                    new_title = None; // Clear override_title so cached_title (from tags) is used
                }
                Some("filename") => {
                    if let Some(ref stem) = file_stem {
                        update_title = true;
                        new_title = Some(stem.clone());
                    }
                }
                _ => {}
            }

            let effective_title = if update_title {
                new_title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&cached_title)
                    .to_string()
            } else {
                override_title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&cached_title)
                    .to_string()
            };

            match display_title_source {
                Some("empty") => {
                    update_display_title = true;
                    new_display_title = None;
                }
                Some("title") => {
                    update_display_title = true;
                    new_display_title = Some(effective_title).filter(|s| !s.trim().is_empty());
                }
                Some("tags") => {
                    update_display_title = true;
                    new_display_title = Some(cached_title).filter(|s| !s.trim().is_empty());
                }
                Some("filename") => {
                    if let Some(stem) = file_stem {
                        update_display_title = true;
                        new_display_title = Some(stem);
                    }
                }
                _ => {}
            }
        }
    } else if display_title_source == Some("empty") {
        update_display_title = true;
        new_display_title = None;
    }

    sqlx::query(
        "UPDATE tracks SET
            artist_id = COALESCE(?, artist_id),
            album_id = COALESCE(?, album_id),
            override_title = CASE WHEN ? THEN ? ELSE override_title END,
            display_title = CASE WHEN ? THEN ? ELSE display_title END,
            override_artist = COALESCE(?, override_artist),
            override_album = COALESCE(?, override_album),
            override_album_artist = COALESCE(?, override_album_artist),
            override_year = COALESCE(?, override_year),
            override_disc_number = COALESCE(?, override_disc_number),
            disc_total = COALESCE(?, disc_total),
            override_disc_subtitle = COALESCE(?, override_disc_subtitle),
            override_track_number = COALESCE(?, override_track_number),
            updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_artist_id)
    .bind(new_album_id)
    .bind(update_title)
    .bind(new_title)
    .bind(update_display_title)
    .bind(new_display_title)
    .bind(body.artist)
    .bind(body.album)
    .bind(body.album_artist)
    .bind(body.year)
    .bind(body.disc_number)
    .bind(body.disc_total.filter(|&n| n > 0))
    .bind(body.disc_subtitle.as_deref())
    .bind(body.track_number)
    .bind(id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Apply disc subtitle alias to every track on the same disc of the album
    if let Some(sub) = body
        .disc_subtitle
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let row: Option<(Option<i64>, i32)> = sqlx::query_as(
            "SELECT album_id, COALESCE(override_disc_number, cached_disc_number, 1)
             FROM tracks WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if let Some((Some(album_id), disc_num)) = row {
            sqlx::query(
                "UPDATE tracks SET
                    override_disc_subtitle = ?,
                    updated_at = datetime('now')
                 WHERE album_id = ?
                   AND COALESCE(override_disc_number, cached_disc_number, 1) = ?",
            )
            .bind(sub)
            .bind(album_id)
            .bind(disc_num)
            .execute(&state.db.write)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    if let Some(ref extra) = body.additional_artists {
        let primary_artist_id: Option<i64> =
            sqlx::query_scalar("SELECT artist_id FROM tracks WHERE id = ?")
                .bind(id)
                .fetch_optional(&state.db.read)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .flatten();
        crate::scanner::sync_track_additional_artists(
            &state.db,
            id,
            primary_artist_id,
            extra,
            true,
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else if let Some(aid) = new_artist_id {
        sqlx::query("DELETE FROM track_artists WHERE track_id = ? AND artist_id = ?")
            .bind(id)
            .bind(aid)
            .execute(&state.db.write)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if let Some(ref inputs) = body.plugin_inputs {
        save_plugin_inputs(&state, "track", id, inputs)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if state.config.load().features.deduplication
        && let Ok(Some(aid)) =
            sqlx::query_scalar::<_, Option<i64>>("SELECT artist_id FROM tracks WHERE id = ?")
                .bind(id)
                .fetch_one(&state.db.read)
                .await
    {
        state.jobs.enqueue(JobKind::DedupArtist(aid));
    }

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct EditAlbumDiscReq {
    pub subtitle: Option<String>,
}

pub async fn edit_album_disc(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((album_id, disc_number)): Path<(i64, i32)>,
    Json(body): Json<EditAlbumDiscReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;

    let subtitle = body
        .subtitle
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    sqlx::query(
        "UPDATE tracks SET
            override_disc_subtitle = ?,
            updated_at = datetime('now')
         WHERE album_id = ?
           AND COALESCE(override_disc_number, cached_disc_number, 1) = ?",
    )
    .bind(subtitle)
    .bind(album_id)
    .bind(disc_number)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct EditAlbumReq {
    pub title: Option<String>,
    pub sort_name: Option<String>,
    pub artist: Option<String>,
    pub year: Option<i32>,
    #[serde(default)]
    pub clear_year: bool,
    pub release_country: Option<String>,
    pub label: Option<String>,
    pub catalog_number: Option<String>,
    pub release_format: Option<String>,
    pub plugin_inputs: Option<HashMap<String, serde_json::Value>>,
    #[serde(default)]
    pub confirm_merge: bool,
    #[serde(default)]
    pub keep_separate: bool,
}

pub async fn edit_album(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<EditAlbumReq>,
) -> Result<Response, Response> {
    require_admin(&state, &jar)
        .await
        .map_err(IntoResponse::into_response)?;

    // Validate optional release_format
    let fmt_set = body.release_format.is_some();
    let fmt_val = body
        .release_format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(fmt) = fmt_val
        && !matches!(fmt, "CD" | "LP" | "Digital")
    {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }

    let country_set = body.release_country.is_some();
    let country_val = body
        .release_country
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let label_set = body.label.is_some();
    let label_val = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let catalog_set = body.catalog_number.is_some();
    let catalog_val = body
        .catalog_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let current: Option<(Option<i64>, String, Option<String>, String)> = sqlx::query_as(
        "SELECT album_artist_id, cached_title, override_title, normalized_title FROM albums WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

    let Some((old_artist_id, cached_title, override_title, old_norm_col)) = current else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };

    let old_eff_title = override_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cached_title);
    let old_norm_title = if !old_norm_col.is_empty() {
        old_norm_col
    } else {
        normalize_album_title(old_eff_title)
    };

    let eff_title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| override_title.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or(&cached_title);
    let target_norm_title = normalize_album_title(eff_title);

    // Resolve target artist ID WITHOUT creating a new artist row yet (so Cancel leaves DB untouched)
    let target_artist_id: Option<i64> = if let Some(ref artist_name) = body.artist
        && !artist_name.trim().is_empty()
    {
        let norm_artist = normalize_artist_name(artist_name.trim());
        sqlx::query_scalar("SELECT id FROM artists WHERE normalized_name = ? LIMIT 1")
            .bind(&norm_artist)
            .fetch_optional(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?
    } else {
        old_artist_id
    };

    let identity_changed =
        target_artist_id != old_artist_id || target_norm_title != old_norm_title;
    let mut mark_as_variant = false;

    // Only check for (artist, title) collisions when artist or title actually changed
    if identity_changed && let Some(check_artist_id) = target_artist_id {
        let collision: Option<(i64, String)> = sqlx::query_as(
            "SELECT id, COALESCE(override_title, cached_title)
             FROM albums
             WHERE album_artist_id = ? AND normalized_title = ? AND id != ?
             LIMIT 1",
        )
        .bind(check_artist_id)
        .bind(&target_norm_title)
        .bind(id)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

        if let Some((target_id, target_name)) = collision {
            if body.keep_separate {
                // Mark colliding album(s) as variants too so reconciliation never auto-merges them
                sqlx::query(
                    "UPDATE albums SET is_variant = 1, updated_at = datetime('now')
                     WHERE album_artist_id = ? AND normalized_title = ? AND id != ?",
                )
                .bind(check_artist_id)
                .bind(&target_norm_title)
                .bind(id)
                .execute(&state.db.write)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
                mark_as_variant = true;
            } else if !body.confirm_merge {
                return Ok((
                    StatusCode::CONFLICT,
                    Json(MergeConflictResp {
                        conflict: true,
                        entity_type: "album",
                        target_id,
                        target_name,
                    }),
                )
                    .into_response());
            } else {
                // Apply year, sort_name, variant metadata & plugin inputs onto source before merging
                let ovr_sort_set = body.sort_name.is_some();
                let ovr_sort_val = body
                    .sort_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                sqlx::query(
                    "UPDATE albums SET
                        override_year = CASE WHEN ? != 0 THEN NULL ELSE COALESCE(?, override_year) END,
                        cached_year = CASE WHEN ? != 0 THEN NULL ELSE cached_year END,
                        override_sort_name = CASE WHEN ? != 0 THEN ? ELSE override_sort_name END,
                        release_country = CASE WHEN ? != 0 THEN ? ELSE release_country END,
                        label = CASE WHEN ? != 0 THEN ? ELSE label END,
                        override_label = CASE WHEN ? != 0 THEN ? ELSE override_label END,
                        catalog_number = CASE WHEN ? != 0 THEN ? ELSE catalog_number END,
                        release_format = CASE WHEN ? != 0 THEN ? ELSE release_format END,
                        updated_at = datetime('now')
                     WHERE id = ?",
                )
                .bind(if body.clear_year { 1 } else { 0 })
                .bind(body.year)
                .bind(if body.clear_year { 1 } else { 0 })
                .bind(if ovr_sort_set { 1 } else { 0 })
                .bind(ovr_sort_val)
                .bind(if country_set { 1 } else { 0 })
                .bind(country_val)
                .bind(if label_set { 1 } else { 0 })
                .bind(label_val)
                .bind(if label_set { 1 } else { 0 })
                .bind(label_val)
                .bind(if catalog_set { 1 } else { 0 })
                .bind(catalog_val)
                .bind(if fmt_set { 1 } else { 0 })
                .bind(fmt_val)
                .bind(id)
                .execute(&state.db.write)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
                if let Some(ref inputs) = body.plugin_inputs {
                    save_plugin_inputs(&state, "album", id, inputs)
                        .await
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
                }

                merge_albums(&state.db, id, target_id)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

                let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
                return Ok((
                    StatusCode::OK,
                    Json(EditEntityResp {
                        id: target_id,
                        merged: true,
                    }),
                )
                    .into_response());
            }
        }
    }

    let new_artist_id = if let Some(ref artist_name) = body.artist
        && !artist_name.trim().is_empty()
    {
        let trimmed = artist_name.trim();
        let aid = crate::scanner::get_or_create_artist(&state.db, trimmed)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

        // Propagate album artist override to the album's tracks, and update track artist
        // for tracks that shared the album's previous artist (e.g. "Unknown Artist").
        sqlx::query(
            "UPDATE tracks
             SET override_album_artist = ?, updated_at = datetime('now')
             WHERE album_id = ?",
        )
        .bind(trimmed)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

        sqlx::query(
            "UPDATE tracks
             SET artist_id = ?, override_artist = ?, updated_at = datetime('now')
             WHERE album_id = ? AND (artist_id IS NULL OR artist_id = ?)",
        )
        .bind(aid)
        .bind(trimmed)
        .bind(id)
        .bind(old_artist_id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

        Some(aid)
    } else {
        None
    };

    let target_sort_name = compute_sort_name(eff_title);
    let ovr_sort_set = body.sort_name.is_some();
    let ovr_sort_val = body
        .sort_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    sqlx::query(
        "UPDATE albums SET
            album_artist_id = COALESCE(?, album_artist_id),
            override_title = COALESCE(?, override_title),
            normalized_title = ?,
            sort_name = ?,
            override_sort_name = CASE WHEN ? != 0 THEN ? ELSE override_sort_name END,
            override_year = CASE WHEN ? != 0 THEN NULL ELSE COALESCE(?, override_year) END,
            cached_year = CASE WHEN ? != 0 THEN NULL ELSE cached_year END,
            release_country = CASE WHEN ? != 0 THEN ? ELSE release_country END,
            label = CASE WHEN ? != 0 THEN ? ELSE label END,
            override_label = CASE WHEN ? != 0 THEN ? ELSE override_label END,
            catalog_number = CASE WHEN ? != 0 THEN ? ELSE catalog_number END,
            release_format = CASE WHEN ? != 0 THEN ? ELSE release_format END,
            is_variant = CASE WHEN ? != 0 THEN 1 ELSE is_variant END,
            updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_artist_id)
    .bind(body.title.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(&target_norm_title)
    .bind(&target_sort_name)
    .bind(if ovr_sort_set { 1 } else { 0 })
    .bind(ovr_sort_val)
    .bind(if body.clear_year { 1 } else { 0 })
    .bind(body.year)
    .bind(if body.clear_year { 1 } else { 0 })
    .bind(if country_set { 1 } else { 0 })
    .bind(country_val)
    .bind(if label_set { 1 } else { 0 })
    .bind(label_val)
    .bind(if label_set { 1 } else { 0 })
    .bind(label_val)
    .bind(if catalog_set { 1 } else { 0 })
    .bind(catalog_val)
    .bind(if fmt_set { 1 } else { 0 })
    .bind(fmt_val)
    .bind(if mark_as_variant { 1 } else { 0 })
    .bind(id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

    if let Some(ref inputs) = body.plugin_inputs {
        save_plugin_inputs(&state, "album", id, inputs)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
    }

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok((StatusCode::OK, Json(EditEntityResp { id, merged: false })).into_response())
}

#[derive(Deserialize)]
pub struct EditArtistReq {
    pub name: Option<String>,
    pub sort_name: Option<String>,
    pub show_name_with_logo: Option<bool>,
    pub plugin_inputs: Option<HashMap<String, serde_json::Value>>,
    #[serde(default)]
    pub confirm_merge: bool,
}

pub async fn edit_artist(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<EditArtistReq>,
) -> Result<Response, Response> {
    require_admin(&state, &jar)
        .await
        .map_err(IntoResponse::into_response)?;

    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM artists WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
    if exists.is_none() {
        return Err(StatusCode::NOT_FOUND.into_response());
    }

    if let Some(ref raw_name) = body.name
        && !raw_name.trim().is_empty()
    {
        let trimmed = raw_name.trim();
        let target_norm = normalize_artist_name(trimmed);

        let collision: Option<(i64, String)> = sqlx::query_as(
            "SELECT id, COALESCE(override_name, cached_name)
             FROM artists
             WHERE normalized_name = ? AND id != ?
             LIMIT 1",
        )
        .bind(&target_norm)
        .bind(id)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

        if let Some((target_id, target_name)) = collision {
            if !body.confirm_merge {
                return Ok((
                    StatusCode::CONFLICT,
                    Json(MergeConflictResp {
                        conflict: true,
                        entity_type: "artist",
                        target_id,
                        target_name,
                    }),
                )
                    .into_response());
            }

            if body.sort_name.is_some() {
                let ovr_sort_val = body
                    .sort_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                sqlx::query(
                    "UPDATE artists SET override_sort_name = ?, updated_at = datetime('now') WHERE id = ?",
                )
                .bind(ovr_sort_val)
                .bind(id)
                .execute(&state.db.write)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
            }
            if let Some(ref inputs) = body.plugin_inputs {
                save_plugin_inputs(&state, "artist", id, inputs)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
            }

            merge_artists(&state.db, id, target_id)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;

            let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
            return Ok((
                StatusCode::OK,
                Json(EditEntityResp {
                    id: target_id,
                    merged: true,
                }),
            )
                .into_response());
        }

        let target_sort_name = compute_sort_name(trimmed);
        sqlx::query(
            "UPDATE artists SET
                override_name = ?,
                normalized_name = ?,
                sort_name = ?,
                updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(trimmed)
        .bind(&target_norm)
        .bind(&target_sort_name)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
    }

    if body.sort_name.is_some() {
        let ovr_sort_val = body
            .sort_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        sqlx::query(
            "UPDATE artists SET override_sort_name = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(ovr_sort_val)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
    }

    if let Some(show_name) = body.show_name_with_logo {
        sqlx::query(
            "UPDATE artists SET show_name_with_logo = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(if show_name { 1i64 } else { 0i64 })
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
    }

    if let Some(ref inputs) = body.plugin_inputs {
        save_plugin_inputs(&state, "artist", id, inputs)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
    }

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok((StatusCode::OK, Json(EditEntityResp { id, merged: false })).into_response())
}

/// Persists per-plugin semistructured `input_json` into SQLite and invalidates ONLY
/// the modified plugin's cache row (does NOT auto-trigger an external rescan).
async fn save_plugin_inputs(
    state: &AppState,
    entity_type: &str,
    entity_id: i64,
    plugin_inputs: &HashMap<String, serde_json::Value>,
) -> anyhow::Result<()> {
    for (plugin_name, val) in plugin_inputs {
        let mut cleaned = serde_json::Map::new();
        if let Some(obj) = val.as_object() {
            for (k, v) in obj {
                match v {
                    serde_json::Value::String(s) if s.trim().is_empty() => {}
                    serde_json::Value::String(s) => {
                        cleaned.insert(k.clone(), serde_json::Value::String(s.trim().to_string()));
                    }
                    serde_json::Value::Null => {}
                    other => {
                        cleaned.insert(k.clone(), other.clone());
                    }
                }
            }
        }
        let json_str = serde_json::to_string(&serde_json::Value::Object(cleaned))?;

        sqlx::query(
            "INSERT INTO entity_plugin_data (entity_type, entity_id, plugin_name, input_json)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(entity_type, entity_id, plugin_name) DO UPDATE SET
                input_json = excluded.input_json,
                updated_at = datetime('now')",
        )
        .bind(entity_type)
        .bind(entity_id)
        .bind(plugin_name)
        .bind(&json_str)
        .execute(&state.db.write)
        .await?;

        sqlx::query(
            "DELETE FROM plugin_cache WHERE entity_type = ? AND entity_id = ? AND plugin_name = ?",
        )
        .bind(entity_type)
        .bind(entity_id)
        .bind(plugin_name)
        .execute(&state.db.write)
        .await?;
    }
    Ok(())
}

pub async fn list_plugins(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<Vec<PluginInfo>>, StatusCode> {
    require_admin(&state, &jar).await?;
    let cfg = state.config.load();
    if !cfg.features.plugins {
        return Ok(Json(Vec::new()));
    }
    let loaded = crate::plugins::discover_all_plugins(&cfg).await;
    Ok(Json(loaded.into_iter().map(|p| p.info).collect()))
}

pub async fn get_entity_plugin_data(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
) -> Result<Json<Vec<EntityPluginDataDto>>, StatusCode> {
    require_admin(&state, &jar).await?;
    let normalized = match entity_type.as_str() {
        "artist" | "artists" => "artist",
        "album" | "albums" => "album",
        "track" | "tracks" => "track",
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    crate::db::library::get_entity_plugin_data(&state.db, normalized, id)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn upload_art(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
    mut multipart: Multipart,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;

    let mut image_bytes: Option<(Vec<u8>, String)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        let mime = field
            .content_type()
            .unwrap_or("image/jpeg")
            .to_string();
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

    let sql = match entity_type.as_str() {
        "tracks" | "track" => "UPDATE tracks SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        "albums" | "album" => "UPDATE albums SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        "artists" | "artist" => "UPDATE artists SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        "playlists" | "playlist" => "UPDATE playlists SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    sqlx::query(sql)
        .bind(art_id)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct ArtCandidateDto {
    pub id: String,
    pub label: String,
    pub source: String,
    pub mime: String,
}

pub async fn list_art_candidates(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
) -> Result<Json<Vec<ArtCandidateDto>>, StatusCode> {
    require_admin(&state, &jar).await?;
    let cfg = state.config.load();

    let tracks: Vec<(i64, String, String)> = match entity_type.as_str() {
        "track" | "tracks" => sqlx::query_as(
            "SELECT t.id, mf.media_folder_id, mf.relative_path
             FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ? AND mf.missing = 0 AND mf.is_placeholder = 0",
        )
        .bind(id)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        "album" | "albums" => sqlx::query_as(
            "SELECT t.id, mf.media_folder_id, mf.relative_path
             FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.album_id = ? AND mf.missing = 0 AND mf.is_placeholder = 0
             ORDER BY COALESCE(t.override_disc_number, t.cached_disc_number, 1),
                      COALESCE(t.override_track_number, t.cached_track_number, 9999)",
        )
        .bind(id)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        "artist" | "artists" => sqlx::query_as(
            "SELECT DISTINCT t.id, mf.media_folder_id, mf.relative_path
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             LEFT JOIN albums al ON al.id = t.album_id
             WHERE (t.artist_id = ? OR al.album_artist_id = ?) AND mf.missing = 0 AND mf.is_placeholder = 0
             LIMIT 40",
        )
        .bind(id)
        .bind(id)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        "playlist" | "playlists" => sqlx::query_as(
            "SELECT t.id, mf.media_folder_id, mf.relative_path
             FROM playlist_tracks pt
             JOIN tracks t ON t.id = pt.track_id
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE pt.playlist_id = ? AND mf.missing = 0 AND mf.is_placeholder = 0
             ORDER BY pt.position ASC
             LIMIT 40",
        )
        .bind(id)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let mut candidates = Vec::new();
    let mut seen_dirs: HashSet<(String, String)> = HashSet::new();
    let mut seen_hashes: HashSet<String> = HashSet::new();

    // 1. Directory images in any folder containing this entity's tracks
    for (_, fid, rel) in &tracks {
        let dir_rel = StdPath::new(rel)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if !seen_dirs.insert((fid.clone(), dir_rel.clone())) {
            continue;
        }
        let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == *fid) else {
            continue;
        };
        let abs_dir = if dir_rel.is_empty() {
            folder.path.clone()
        } else {
            folder.path.join(&dir_rel)
        };
        let Ok(entries) = std::fs::read_dir(&abs_dir) else {
            continue;
        };
        let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for p in files {
            if !p.is_file() {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if fname.starts_with("._") || fname.starts_with('.') {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp") {
                continue;
            }
            let img_rel = if dir_rel.is_empty() {
                fname.to_string()
            } else {
                format!("{dir_rel}/{fname}")
            };
            let mime = mime_guess::from_path(&p)
                .first_or_octet_stream()
                .essence_str()
                .to_string();
            candidates.push(ArtCandidateDto {
                id: format!("file:{fid}:{img_rel}"),
                label: format!("Folder: {fname}"),
                source: "file".to_string(),
                mime,
            });
        }
    }

    // 2. Embedded pictures from audio file tags (deduplicated by content hash)
    for (tid, fid, rel) in tracks.iter().take(40) {
        let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == *fid) else {
            continue;
        };
        let abs = folder.path.join(rel);
        let Ok(probe) = Probe::open(&abs) else {
            continue;
        };
        let Ok(tagged) = probe.read() else {
            continue;
        };
        let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
            continue;
        };
        let fname = StdPath::new(rel)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(rel);
        for (idx, pic) in tag.pictures().iter().enumerate() {
            if pic.data().is_empty() {
                continue;
            }
            let hash = xxhash64_bytes(pic.data());
            if !seen_hashes.insert(hash) {
                continue;
            }
            let mime = pic
                .mime_type()
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "image/jpeg".to_string());
            let pic_label = format!("{:?}", pic.pic_type());
            candidates.push(ArtCandidateDto {
                id: format!("tag:{tid}:{idx}"),
                label: format!("Tag ({pic_label}): {fname}"),
                source: "tag".to_string(),
                mime,
            });
        }
    }

    Ok(Json(candidates))
}

#[derive(Deserialize)]
pub struct CandidateQuery {
    pub id: String,
}

pub async fn preview_art_candidate(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<CandidateQuery>,
) -> Result<Response, StatusCode> {
    require_admin(&state, &jar).await?;
    let (bytes, mime) = load_art_candidate_bytes(&state, &q.id).await?;
    Ok(image_response(bytes, &mime))
}

#[derive(Deserialize)]
pub struct ProxyArtQuery {
    pub url: String,
}

pub async fn proxy_art_url(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<ProxyArtQuery>,
) -> Result<Response, StatusCode> {
    require_admin(&state, &jar).await?;
    let (bytes, mime) = fetch_remote_image(&q.url).await?;
    Ok(image_response(bytes, &mime))
}

pub async fn proxy_art_url_open(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<ProxyArtQuery>,
) -> Result<Response, StatusCode> {
    let cfg = state.config.load();
    if !cfg.features.playlists && !is_admin(&state, &jar).await {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let (bytes, mime) = fetch_remote_image(&q.url).await?;
    Ok(image_response(bytes, &mime))
}

#[derive(Deserialize)]
pub struct QueryPluginArtReq {
    pub plugin_name: String,
}

#[derive(Serialize)]
pub struct PluginArtOptionDto {
    pub url: Option<String>,
    pub data_url: Option<String>,
    pub preview_url: Option<String>,
    pub label: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub likes: Option<i64>,
}

#[derive(Serialize)]
pub struct QueryPluginArtResp {
    pub found: bool,
    pub art_url: Option<String>,
    pub data_url: Option<String>,
    pub permalink: Option<String>,
    pub options: Vec<PluginArtOptionDto>,
}

fn build_plugin_media_response(
    primary_url: Option<&str>,
    primary_path: Option<&str>,
    primary_mime: Option<&str>,
    fallback_mime: &str,
    raw_options: &[crate::plugins::PluginMediaOption],
    permalink: Option<String>,
) -> QueryPluginArtResp {
    let mut options: Vec<PluginArtOptionDto> = Vec::new();
    let mut seen_urls = std::collections::HashSet::<String>::new();

    for opt in raw_options {
        let u = opt.url.trim();
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            continue;
        }
        if !seen_urls.insert(u.to_string()) {
            continue;
        }
        let preview_url = opt
            .preview_url
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .map(ToString::to_string);
        options.push(PluginArtOptionDto {
            url: Some(u.to_string()),
            data_url: None,
            preview_url,
            label: opt.label.clone(),
            width: opt.width,
            height: opt.height,
            likes: opt.likes,
        });
    }

    if let Some(u) = primary_url.map(str::trim)
        && (u.starts_with("http://") || u.starts_with("https://"))
        && seen_urls.insert(u.to_string())
    {
        options.insert(
            0,
            PluginArtOptionDto {
                url: Some(u.to_string()),
                data_url: None,
                preview_url: None,
                label: None,
                width: None,
                height: None,
                likes: None,
            },
        );
    }

    let mut data_url: Option<String> = None;
    if options.is_empty()
        && let Some(p) = primary_path
        && let Ok(bytes) = std::fs::read(p)
        && !bytes.is_empty()
    {
        let mime = primary_mime.unwrap_or(fallback_mime);
        let b64 = encode_base64(&bytes);
        let du = format!("data:{mime};base64,{b64}");
        options.push(PluginArtOptionDto {
            url: None,
            data_url: Some(du.clone()),
            preview_url: None,
            label: None,
            width: None,
            height: None,
            likes: None,
        });
        data_url = Some(du);
    }

    let art_url = options.first().and_then(|o| o.url.clone());
    let found = !options.is_empty();

    QueryPluginArtResp {
        found,
        art_url,
        data_url,
        permalink,
        options,
    }
}

pub async fn query_plugin_art(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
    Json(body): Json<QueryPluginArtReq>,
) -> Result<Json<QueryPluginArtResp>, StatusCode> {
    require_admin(&state, &jar).await?;
    let cfg = state.config.load();
    let normalized = match entity_type.as_str() {
        "album" | "albums" => "album",
        "artist" | "artists" => "artist",
        "track" | "tracks" => "track",
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let resp = crate::plugins::query_single_plugin_for_entity(
        &state.db,
        &cfg,
        &body.plugin_name,
        normalized,
        id,
    )
    .await
    .map_err(|_| StatusCode::BAD_GATEWAY)?;

    let Some(resp) = resp else {
        return Ok(Json(QueryPluginArtResp {
            found: false,
            art_url: None,
            data_url: None,
            permalink: None,
            options: Vec::new(),
        }));
    };

    Ok(Json(build_plugin_media_response(
        resp.art_url.as_deref(),
        resp.art_path.as_deref(),
        resp.art_mime.as_deref(),
        "image/jpeg",
        &resp.art_options,
        resp.permalink,
    )))
}

pub async fn upload_artist_logo(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;

    let mut image_bytes: Option<(Vec<u8>, String)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        let mime = field.content_type().unwrap_or("image/png").to_string();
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

    let res = sqlx::query(
        "UPDATE artists SET logo_art_id = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(art_id)
    .bind(id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if res.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_artist_logo(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;

    sqlx::query("UPDATE artists SET logo_art_id = NULL, updated_at = datetime('now') WHERE id = ?")
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SaveArtistLogoUrlReq {
    pub url: String,
}

pub async fn save_artist_logo_from_url(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<SaveArtistLogoUrlReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    let (bytes, mime) = fetch_remote_image(&body.url).await?;

    let art_dir = state.config.load().paths.art_cache_dir.clone();
    let art_id = store_art_asset(&state.db, &art_dir, &bytes, &mime, "plugin")
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    sqlx::query("UPDATE artists SET logo_art_id = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(art_id)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn query_plugin_artist_logo(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<QueryPluginArtReq>,
) -> Result<Json<QueryPluginArtResp>, StatusCode> {
    require_admin(&state, &jar).await?;
    let cfg = state.config.load();
    let resp = crate::plugins::query_plugin_logo_for_artist(&state.db, &cfg, &body.plugin_name, id)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;

    let Some(resp) = resp else {
        return Ok(Json(QueryPluginArtResp {
            found: false,
            art_url: None,
            data_url: None,
            permalink: None,
            options: Vec::new(),
        }));
    };

    Ok(Json(build_plugin_media_response(
        resp.logo_url.as_deref(),
        resp.logo_path.as_deref(),
        resp.logo_mime.as_deref(),
        "image/png",
        &resp.logo_options,
        resp.permalink,
    )))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SaveArtSourceReq {
    Url { url: String },
    Candidate { id: String },
    DataUrl { data_url: String },
}

pub async fn save_art_from_source(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
    Json(body): Json<SaveArtSourceReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;

    let (bytes, mime) = match body {
        SaveArtSourceReq::Url { url } => fetch_remote_image(&url).await?,
        SaveArtSourceReq::Candidate { id: cid } => load_art_candidate_bytes(&state, &cid).await?,
        SaveArtSourceReq::DataUrl { data_url } => decode_data_url(&data_url)?,
    };

    let art_dir = state.config.load().paths.art_cache_dir.clone();
    let art_id = store_art_asset(&state.db, &art_dir, &bytes, &mime, "admin")
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let sql = match entity_type.as_str() {
        "tracks" | "track" => "UPDATE tracks SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        "albums" | "album" => "UPDATE albums SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        "artists" | "artist" => "UPDATE artists SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        "playlists" | "playlist" => "UPDATE playlists SET override_art_id = ?, updated_at = datetime('now') WHERE id = ?",
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    sqlx::query(sql)
        .bind(art_id)
        .bind(id)
        .execute(&state.db.write)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

fn image_response(bytes: Vec<u8>, mime: &str) -> Response {
    let mut resp = Response::new(Body::from(bytes));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("image/jpeg")),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    resp
}

async fn load_art_candidate_bytes(
    state: &AppState,
    candidate_id: &str,
) -> Result<(Vec<u8>, String), StatusCode> {
    let cfg = state.config.load();

    if let Some(rest) = candidate_id.strip_prefix("file:") {
        let Some((fid, rel)) = rest.split_once(':') else {
            return Err(StatusCode::BAD_REQUEST);
        };
        let rel_path = StdPath::new(rel);
        if rel_path.is_absolute()
            || rel_path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == fid) else {
            return Err(StatusCode::NOT_FOUND);
        };
        let abs = folder.path.join(rel_path);
        let bytes = tokio::fs::read(&abs).await.map_err(|_| StatusCode::NOT_FOUND)?;
        let mime = mime_guess::from_path(&abs)
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        return Ok((bytes, mime));
    }

    if let Some(rest) = candidate_id.strip_prefix("tag:") {
        let Some((tid_s, idx_s)) = rest.split_once(':') else {
            return Err(StatusCode::BAD_REQUEST);
        };
        let tid: i64 = tid_s.parse().map_err(|_| StatusCode::BAD_REQUEST)?;
        let pic_idx: usize = idx_s.parse().map_err(|_| StatusCode::BAD_REQUEST)?;

        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT mf.media_folder_id, mf.relative_path
             FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ? AND mf.missing = 0 AND mf.is_placeholder = 0",
        )
        .bind(tid)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let Some((fid, rel)) = row else {
            return Err(StatusCode::NOT_FOUND);
        };
        let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == fid) else {
            return Err(StatusCode::NOT_FOUND);
        };
        let abs = folder.path.join(&rel);
        let tagged = Probe::open(&abs)
            .map_err(|_| StatusCode::NOT_FOUND)?
            .read()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let tag = tagged
            .primary_tag()
            .or_else(|| tagged.first_tag())
            .ok_or(StatusCode::NOT_FOUND)?;
        let pic = tag.pictures().get(pic_idx).ok_or(StatusCode::NOT_FOUND)?;
        let mime = pic
            .mime_type()
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| "image/jpeg".to_string());
        return Ok((pic.data().to_vec(), mime));
    }

    Err(StatusCode::BAD_REQUEST)
}

pub(crate) async fn fetch_remote_image(url: &str) -> Result<(Vec<u8>, String), StatusCode> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let resp = client
        .get(trimmed)
        .header(
            reqwest::header::ACCEPT,
            "image/png,image/webp,image/jpeg,image/*;q=0.8,*/*;q=0.5",
        )
        .send()
        .await
        .map_err(|e| {
            tracing::warn!(url = %trimmed, error = %e, "remote image proxy request failed");
            StatusCode::BAD_GATEWAY
        })?;
    if !resp.status().is_success() {
        tracing::warn!(url = %trimmed, status = %resp.status(), "remote image proxy returned non-200");
        return Err(StatusCode::BAD_GATEWAY);
    }
    let header_mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());
    let bytes = resp.bytes().await.map_err(|e| {
        tracing::warn!(url = %trimmed, error = %e, "failed to read remote image body");
        StatusCode::BAD_GATEWAY
    })?;
    if bytes.is_empty() || bytes.len() > 15 * 1024 * 1024 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let guessed = image::guess_format(&bytes)
        .ok()
        .map(|f| f.to_mime_type().to_string());
    let mime = match (guessed, header_mime) {
        (Some(g), _) => g,
        (None, Some(m)) if m.starts_with("image/") => m,
        _ => {
            tracing::warn!(url = %trimmed, "remote image payload is not a recognized image format");
            return Err(StatusCode::BAD_REQUEST);
        }
    };
    Ok((bytes.to_vec(), mime))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((triple >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

pub(crate) fn decode_data_url(data_url: &str) -> Result<(Vec<u8>, String), StatusCode> {
    let rest = data_url.strip_prefix("data:").ok_or(StatusCode::BAD_REQUEST)?;
    let (meta, b64) = rest.split_once(',').ok_or(StatusCode::BAD_REQUEST)?;
    let mime = meta
        .strip_suffix(";base64")
        .ok_or(StatusCode::BAD_REQUEST)?
        .to_string();
    let bytes = decode_base64(b64).ok_or(StatusCode::BAD_REQUEST)?;
    if bytes.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok((bytes, mime))
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u8;
    for &b in input.as_bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(buf)
}

#[derive(Deserialize)]
pub struct RescanEncodingReq {
    pub encoding: String,
}

pub async fn rescan_encoding(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
    Json(body): Json<RescanEncodingReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    let track_ids = resolve_entity_track_ids(&state, &entity_type, id).await?;
    if track_ids.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    state.jobs.enqueue(JobKind::EncodingRescan {
        track_ids,
        encoding: body.encoding,
    });
    Ok(StatusCode::ACCEPTED)
}

pub async fn rescan_entity(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    let normalized = match entity_type.as_str() {
        "album" | "albums" => "album",
        "artist" | "artists" => "artist",
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    state.jobs.enqueue(JobKind::EntityRescan {
        entity_type: normalized.to_string(),
        entity_id: id,
    });
    Ok(StatusCode::ACCEPTED)
}

pub async fn write_tags(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((entity_type, id)): Path<(String, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.tag_writeback)?;
    let track_ids = resolve_entity_track_ids(&state, &entity_type, id).await?;
    if track_ids.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    state.jobs.enqueue(JobKind::WriteTags { track_ids });
    Ok(StatusCode::ACCEPTED)
}

async fn resolve_entity_track_ids(
    state: &AppState,
    entity_type: &str,
    id: i64,
) -> Result<Vec<i64>, StatusCode> {
    let ids = match entity_type {
        "track" | "tracks" => vec![id],
        "album" | "albums" => sqlx::query_scalar::<_, i64>("SELECT id FROM tracks WHERE album_id = ?")
            .bind(id)
            .fetch_all(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        "artist" | "artists" => sqlx::query_scalar::<_, i64>("SELECT id FROM tracks WHERE artist_id = ?")
            .bind(id)
            .fetch_all(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    Ok(ids)
}

#[derive(Deserialize)]
pub struct PreviewTracksPluginActionReq {
    pub plugin_name: String,
    pub action_id: String,
    pub track_ids: Vec<i64>,
}

pub async fn preview_tracks_plugin_action(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<PreviewTracksPluginActionReq>,
) -> Result<Json<crate::plugins::PluginTrackAlbumPreviewDto>, StatusCode> {
    require_admin(&state, &jar).await?;
    let cfg = state.config.load();
    let preview = crate::plugins::preview_tracks_plugin_action(
        &state.db,
        &cfg,
        &body.plugin_name,
        &body.action_id,
        &body.track_ids,
    )
    .await
    .map_err(|_| StatusCode::BAD_GATEWAY)?
    .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(preview))
}

#[derive(Deserialize)]
pub struct RecognizeTracksReq {
    #[serde(default)]
    pub plugin_names: Vec<String>,
    pub track_ids: Vec<i64>,
}

pub async fn recognize_tracks(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<RecognizeTracksReq>,
) -> Result<axum::response::Response, StatusCode> {
    require_admin(&state, &jar).await?;
    let cfg = state.config.load_full();
    let db = state.db.clone();
    let (tx, rx) = tokio::sync::mpsc::channel::<crate::plugins::RecognizeTrackEvent>(32);

    tokio::spawn(async move {
        crate::plugins::recognize_tracks_stream(db, cfg, body.plugin_names, body.track_ids, tx)
            .await;
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        let ev = rx.recv().await?;
        let line = match serde_json::to_string(&ev) {
            Ok(s) => format!("{s}\n"),
            Err(_) => return None,
        };
        Some((Ok::<String, std::io::Error>(line), rx))
    });

    axum::response::Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "application/x-ndjson")
        .header(axum::http::header::CACHE_CONTROL, "no-store")
        .header("X-Accel-Buffering", "no")
        .body(axum::body::Body::from_stream(stream))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn list_duplicates(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<Vec<crate::dedup::DuplicateGroupDto>>, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    crate::dedup::list_duplicate_groups(&state.db)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn rescan_duplicates(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    state.jobs.enqueue(JobKind::RescanDuplicates);
    Ok(StatusCode::ACCEPTED)
}

pub async fn dismiss_duplicate(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(group_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    crate::dedup::record_group_ignores(&state.db, group_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sqlx::query(
        "UPDATE duplicate_groups SET status = 'dismissed', updated_at = datetime('now') WHERE id = ?",
    )
    .bind(group_id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn mark_strong_duplicate(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(group_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    sqlx::query(
        "UPDATE duplicate_groups SET status = 'strong', updated_at = datetime('now') WHERE id = ?",
    )
    .bind(group_id)
    .execute(&state.db.write)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
pub struct PruneReq {
    pub winner_track_id: Option<i64>,
    #[serde(default)]
    pub exclude_track_ids: Vec<i64>,
}

pub async fn prune_duplicate(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(group_id): Path<i64>,
    body: Option<Json<PruneReq>>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    let cfg = state.config.load();
    let (winner, exclude_ids) = match body {
        Some(Json(b)) => (b.winner_track_id, b.exclude_track_ids),
        None => (None, Vec::new()),
    };
    crate::dedup::prune_duplicate_group(&state.db, &cfg, group_id, winner, &exclude_ids)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_track_duplicates(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(track_id): Path<i64>,
) -> Result<Json<Vec<crate::dedup::DuplicateGroupDto>>, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    let cfg = state.config.load();
    crate::dedup::get_track_duplicates(&state.db, &cfg, track_id)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn restore_duplicate_member(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((group_id, track_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    let cfg = state.config.load();
    crate::dedup::restore_duplicate_member(&state.db, &cfg, group_id, track_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn duplicate_canonical_member(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((group_id, track_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.deduplication)?;
    let cfg = state.config.load();
    crate::dedup::copy_canonical_to_member(&state.db, &cfg, group_id, track_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct DeleteConfirmReq {
    pub confirm_name: String,
}

#[derive(Serialize)]
pub struct DeleteEntityResp {
    pub deleted_tracks: usize,
    pub deleted_albums: usize,
    pub deleted_artists: usize,
}

fn remove_trashed_entries(trash_dir: &std::path::Path, media_folder_id: &str, relative_path: &str) {
    let orig_rel = relative_path.strip_suffix(".upnplay").unwrap_or(relative_path);
    let base = trash_dir.join(media_folder_id).join(orig_rel);
    if base.is_file() {
        let _ = std::fs::remove_file(&base);
    }
    if let (Some(parent), Some(file_name)) = (base.parent(), base.file_name().and_then(|n| n.to_str())) {
        let prefix = format!("{file_name}.");
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(&prefix))
                {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
}

fn repoint_placeholder_on_disk(
    abs_path: &std::path::Path,
    new_folder_id: &str,
    new_rel_path: &str,
) {
    if !abs_path.is_file() {
        return;
    }
    if let Ok(mut ph) = crate::scanner::placeholder::read_placeholder(abs_path) {
        ph.target_media_folder_id = new_folder_id.to_string();
        ph.target_relative_path = new_rel_path.to_string();
        let _ = crate::scanner::placeholder::write_placeholder(abs_path, &ph);
    }
}

async fn delete_tracks_and_prune_parents(
    state: &AppState,
    track_ids: &[i64],
    extra_album_ids: &[i64],
    extra_artist_ids: &[i64],
) -> Result<DeleteEntityResp, StatusCode> {
    let cfg = state.config.load();
    let resolve_abs = |folder_id: &str, rel: &str| -> Option<std::path::PathBuf> {
        cfg.paths
            .media_folders
            .iter()
            .find(|f| f.id == folder_id)
            .map(|f| f.path.join(rel))
    };

    let mut affected_albums: std::collections::HashSet<i64> =
        extra_album_ids.iter().copied().collect();
    let mut affected_artists: std::collections::HashSet<i64> =
        extra_artist_ids.iter().copied().collect();

    struct TrackToDelete {
        track_id: i64,
        media_file_id: i64,
        media_folder_id: String,
        relative_path: String,
        is_placeholder: bool,
    }

    let mut targets: Vec<TrackToDelete> = Vec::with_capacity(track_ids.len());
    for &tid in track_ids {
        let row: Option<(i64, Option<i64>, Option<i64>, String, String, bool)> = sqlx::query_as(
            "SELECT t.media_file_id, t.album_id, t.artist_id, mf.media_folder_id, mf.relative_path, (mf.is_placeholder != 0)
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ?",
        )
        .bind(tid)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        if let Some((mf_id, album_id, artist_id, folder_id, rel_path, is_placeholder)) = row {
            if let Some(aid) = album_id {
                affected_albums.insert(aid);
            }
            if let Some(arid) = artist_id {
                affected_artists.insert(arid);
            }
            let extra_arids: Vec<i64> =
                sqlx::query_scalar("SELECT artist_id FROM track_artists WHERE track_id = ?")
                    .bind(tid)
                    .fetch_all(&state.db.read)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            for e_arid in extra_arids {
                affected_artists.insert(e_arid);
            }
            targets.push(TrackToDelete {
                track_id: tid,
                media_file_id: mf_id,
                media_folder_id: folder_id,
                relative_path: rel_path,
                is_placeholder,
            });
        }
    }

    let deleting_mf_ids: std::collections::HashSet<i64> =
        targets.iter().map(|t| t.media_file_id).collect();

    let mut tx = state
        .db
        .write
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    for t in &targets {
        if !t.is_placeholder {
            // Hard-link semantics: if any surviving .upnplay placeholder still points to this
            // physical file, promote one survivor to own the physical file and repoint the rest.
            let survivors: Vec<(i64, String, String)> = sqlx::query_as(
                "SELECT id, media_folder_id, relative_path
                 FROM media_files
                 WHERE target_file_id = ? AND is_placeholder != 0
                 ORDER BY id ASC",
            )
            .bind(t.media_file_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            let surviving: Vec<(i64, String, String)> = survivors
                .into_iter()
                .filter(|(id, _, _)| !deleting_mf_ids.contains(id))
                .collect();

            if let Some((keeper_mf_id, keeper_folder, keeper_rel)) = surviving.first() {
                let src_abs = resolve_abs(&t.media_folder_id, &t.relative_path);
                let keeper_ph_abs = resolve_abs(keeper_folder, keeper_rel);
                let new_rel = keeper_rel
                    .strip_suffix(".upnplay")
                    .unwrap_or(keeper_rel)
                    .to_string();
                let dst_abs = resolve_abs(keeper_folder, &new_rel);

                if let (Some(src), Some(dst)) = (src_abs.as_ref(), dst_abs.as_ref())
                    && src.exists()
                    && src != dst
                {
                    if let Some(parent) = dst.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::rename(src, dst).is_err() {
                        std::fs::copy(src, dst).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                        let _ = std::fs::remove_file(src);
                    }
                }
                if let (Some(ph_abs), Some(dst)) = (keeper_ph_abs.as_ref(), dst_abs.as_ref())
                    && ph_abs.exists()
                    && ph_abs != dst
                {
                    let _ = std::fs::remove_file(ph_abs);
                }
                remove_trashed_entries(&cfg.paths.trash_dir, keeper_folder, keeper_rel);

                sqlx::query(
                    "UPDATE media_files SET
                        relative_path = ?,
                        is_placeholder = 0,
                        target_file_id = NULL,
                        target_media_folder_id = NULL,
                        target_relative_path = NULL,
                        target_xxhash64 = NULL,
                        dangling = 0,
                        size_bytes = (SELECT size_bytes FROM media_files WHERE id = ?),
                        xxhash64 = (SELECT xxhash64 FROM media_files WHERE id = ?),
                        codec = (SELECT codec FROM media_files WHERE id = ?),
                        sample_rate = (SELECT sample_rate FROM media_files WHERE id = ?),
                        bit_depth = (SELECT bit_depth FROM media_files WHERE id = ?),
                        bitrate_kbps = (SELECT bitrate_kbps FROM media_files WHERE id = ?),
                        duration_ms = (SELECT duration_ms FROM media_files WHERE id = ?),
                        updated_at = datetime('now')
                     WHERE id = ?",
                )
                .bind(&new_rel)
                .bind(t.media_file_id)
                .bind(t.media_file_id)
                .bind(t.media_file_id)
                .bind(t.media_file_id)
                .bind(t.media_file_id)
                .bind(t.media_file_id)
                .bind(t.media_file_id)
                .bind(keeper_mf_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

                for (other_id, other_folder, other_rel) in surviving.iter().skip(1) {
                    sqlx::query(
                        "UPDATE media_files
                         SET target_file_id = ?, target_media_folder_id = ?, target_relative_path = ?, updated_at = datetime('now')
                         WHERE id = ?",
                    )
                    .bind(keeper_mf_id)
                    .bind(keeper_folder)
                    .bind(&new_rel)
                    .bind(other_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

                    if let Some(other_abs) = resolve_abs(other_folder, other_rel) {
                        repoint_placeholder_on_disk(&other_abs, keeper_folder, &new_rel);
                    }
                }
            } else {
                // No surviving references: physically delete the audio file and any trashed entries.
                if let Some(abs_path) = resolve_abs(&t.media_folder_id, &t.relative_path) {
                    match std::fs::remove_file(&abs_path) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            tracing::error!(
                                path = %abs_path.display(),
                                error = %e,
                                "failed to physically delete media file"
                            );
                            return Err(StatusCode::INTERNAL_SERVER_ERROR);
                        }
                    }
                }
            }
            remove_trashed_entries(&cfg.paths.trash_dir, &t.media_folder_id, &t.relative_path);
        } else {
            // Deleting a placeholder: remove its .upnplay file and any trashed entry.
            if let Some(abs_path) = resolve_abs(&t.media_folder_id, &t.relative_path) {
                match std::fs::remove_file(&abs_path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        tracing::error!(
                            path = %abs_path.display(),
                            error = %e,
                            "failed to physically delete placeholder file"
                        );
                        return Err(StatusCode::INTERNAL_SERVER_ERROR);
                    }
                }
            }
            remove_trashed_entries(&cfg.paths.trash_dir, &t.media_folder_id, &t.relative_path);
        }

        sqlx::query("DELETE FROM favorites WHERE entity_type = 'track' AND entity_id = ?")
            .bind(t.track_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        sqlx::query("DELETE FROM entity_plugin_data WHERE entity_type = 'track' AND entity_id = ?")
            .bind(t.track_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        sqlx::query("DELETE FROM plugin_cache WHERE entity_type = 'track' AND entity_id = ?")
            .bind(t.track_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        // Cascades to tracks, playlist_tracks, and duplicate_members
        sqlx::query("DELETE FROM media_files WHERE id = ?")
            .bind(t.media_file_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    // Remove duplicate groups that now have fewer than 2 members
    sqlx::query(
        "DELETE FROM duplicate_groups
         WHERE (SELECT COUNT(*) FROM duplicate_members dm WHERE dm.group_id = duplicate_groups.id) < 2",
    )
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Prune any affected albums that now have 0 tracks
    let mut deleted_albums = 0usize;
    for aid in affected_albums {
        let remaining_tracks: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM tracks WHERE album_id = ?")
                .bind(aid)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if remaining_tracks == 0 {
            let album_artist: Option<Option<i64>> =
                sqlx::query_scalar("SELECT album_artist_id FROM albums WHERE id = ?")
                    .bind(aid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if let Some(Some(arid)) = album_artist {
                affected_artists.insert(arid);
            }
            sqlx::query("DELETE FROM favorites WHERE entity_type = 'album' AND entity_id = ?")
                .bind(aid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sqlx::query(
                "DELETE FROM entity_plugin_data WHERE entity_type = 'album' AND entity_id = ?",
            )
            .bind(aid)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sqlx::query("DELETE FROM plugin_cache WHERE entity_type = 'album' AND entity_id = ?")
                .bind(aid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let res = sqlx::query("DELETE FROM albums WHERE id = ?")
                .bind(aid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if res.rows_affected() > 0 {
                deleted_albums += 1;
            }
        }
    }

    // Prune any affected artists that now have 0 tracks and 0 albums
    let mut deleted_artists = 0usize;
    for arid in affected_artists {
        let remaining_tracks: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM tracks WHERE artist_id = ?")
                .bind(arid)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let remaining_albums: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM albums WHERE album_artist_id = ?")
                .bind(arid)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let remaining_contributing: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM track_artists WHERE artist_id = ?")
                .bind(arid)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if remaining_tracks == 0 && remaining_albums == 0 && remaining_contributing == 0 {
            sqlx::query("DELETE FROM favorites WHERE entity_type = 'artist' AND entity_id = ?")
                .bind(arid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sqlx::query(
                "DELETE FROM entity_plugin_data WHERE entity_type = 'artist' AND entity_id = ?",
            )
            .bind(arid)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sqlx::query("DELETE FROM plugin_cache WHERE entity_type = 'artist' AND entity_id = ?")
                .bind(arid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let res = sqlx::query("DELETE FROM artists WHERE id = ?")
                .bind(arid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if res.rows_affected() > 0 {
                deleted_artists += 1;
            }
        }
    }

    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(DeleteEntityResp {
        deleted_tracks: targets.len(),
        deleted_albums,
        deleted_artists,
    })
}

#[derive(Deserialize)]
pub struct PreviewTwinsReq {
    pub track_ids: Vec<i64>,
    #[serde(default)]
    pub scope_track_ids: Option<Vec<i64>>,
}

#[derive(Serialize)]
pub struct DigitalTwinMemberDto {
    pub track_id: i64,
    pub media_file_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub disc_number: Option<i32>,
    pub track_number: Option<i32>,
    pub relative_path: String,
    pub media_folder_id: String,
    pub is_placeholder: bool,
    pub in_selection: bool,
}

#[derive(Serialize)]
pub struct DigitalTwinGroupDto {
    pub effective_file_id: i64,
    pub canonical_path: String,
    pub codec: String,
    pub bitrate_kbps: Option<i64>,
    pub duration_ms: i64,
    pub members: Vec<DigitalTwinMemberDto>,
}

#[derive(Serialize)]
pub struct PreviewTwinsResp {
    pub groups: Vec<DigitalTwinGroupDto>,
    pub skipped_unique_count: usize,
}

pub async fn preview_track_twins(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<PreviewTwinsReq>,
) -> Result<Json<PreviewTwinsResp>, StatusCode> {
    require_admin(&state, &jar).await?;
    if body.track_ids.is_empty() {
        return Ok(Json(PreviewTwinsResp {
            groups: Vec::new(),
            skipped_unique_count: 0,
        }));
    }

    let selected_set: std::collections::HashSet<i64> = body.track_ids.iter().copied().collect();
    let scope_set: Option<std::collections::HashSet<i64>> = body
        .scope_track_ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| ids.into_iter().collect());
    let mut effective_ids: Vec<i64> = Vec::new();
    let mut seen_eff = std::collections::HashSet::<i64>::new();

    for &tid in &body.track_ids {
        let eff: Option<i64> = sqlx::query_scalar(
            "SELECT COALESCE(mf.target_file_id, mf.id)
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ? AND mf.missing = 0",
        )
        .bind(tid)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if let Some(eid) = eff
            && seen_eff.insert(eid)
        {
            effective_ids.push(eid);
        }
    }

    #[derive(sqlx::FromRow)]
    struct TwinRow {
        track_id: i64,
        media_file_id: i64,
        title: String,
        artist: String,
        album: String,
        disc_number: Option<i32>,
        track_number: Option<i32>,
        relative_path: String,
        media_folder_id: String,
        is_placeholder: bool,
        codec: String,
        bitrate_kbps: Option<i64>,
        duration_ms: i64,
    }

    let mut groups = Vec::new();
    let mut skipped_unique_count = 0usize;

    for eid in effective_ids {
        let mut rows = sqlx::query_as::<_, TwinRow>(
            "SELECT
                t.id AS track_id,
                mf.id AS media_file_id,
                COALESCE(t.override_title, t.cached_title) AS title,
                COALESCE(ar.override_name, ar.cached_name, t.override_artist, t.cached_artist, 'Unknown Artist') AS artist,
                COALESCE(al.override_title, al.cached_title, t.override_album, t.cached_album, 'Unknown Album') AS album,
                COALESCE(t.override_disc_number, t.cached_disc_number) AS disc_number,
                COALESCE(t.override_track_number, t.cached_track_number) AS track_number,
                mf.relative_path,
                mf.media_folder_id,
                (mf.is_placeholder != 0) AS is_placeholder,
                COALESCE(target.codec, mf.codec) AS codec,
                COALESCE(target.bitrate_kbps, mf.bitrate_kbps) AS bitrate_kbps,
                COALESCE(target.duration_ms, mf.duration_ms) AS duration_ms
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             LEFT JOIN media_files target ON target.id = mf.target_file_id
             LEFT JOIN albums al ON al.id = t.album_id
             LEFT JOIN artists ar ON ar.id = COALESCE(t.artist_id, al.album_artist_id)
             WHERE mf.missing = 0
               AND COALESCE(mf.target_file_id, mf.id) = ?
             ORDER BY mf.is_placeholder ASC, t.id ASC",
        )
        .bind(eid)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        if let Some(ref scope) = scope_set {
            rows.retain(|r| scope.contains(&r.track_id));
        }

        if rows.len() < 2 {
            skipped_unique_count += rows
                .iter()
                .filter(|r| selected_set.contains(&r.track_id))
                .count();
            continue;
        }

        let canonical_path = rows
            .iter()
            .find(|r| !r.is_placeholder)
            .or_else(|| rows.first())
            .map(|r| r.relative_path.clone())
            .unwrap_or_default();
        let codec = rows[0].codec.clone();
        let bitrate_kbps = rows[0].bitrate_kbps;
        let duration_ms = rows[0].duration_ms;

        let members = rows
            .into_iter()
            .map(|r| DigitalTwinMemberDto {
                track_id: r.track_id,
                media_file_id: r.media_file_id,
                title: r.title,
                artist: r.artist,
                album: r.album,
                disc_number: r.disc_number,
                track_number: r.track_number,
                relative_path: r.relative_path,
                media_folder_id: r.media_folder_id,
                is_placeholder: r.is_placeholder,
                in_selection: selected_set.contains(&r.track_id),
            })
            .collect();

        groups.push(DigitalTwinGroupDto {
            effective_file_id: eid,
            canonical_path,
            codec,
            bitrate_kbps,
            duration_ms,
            members,
        });
    }

    Ok(Json(PreviewTwinsResp {
        groups,
        skipped_unique_count,
    }))
}

#[derive(Deserialize)]
pub struct PruneTwinsReq {
    pub delete_track_ids: Vec<i64>,
}

pub async fn prune_track_twins(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<PruneTwinsReq>,
) -> Result<Json<DeleteEntityResp>, StatusCode> {
    require_admin(&state, &jar).await?;
    if body.delete_track_ids.is_empty() {
        return Ok(Json(DeleteEntityResp {
            deleted_tracks: 0,
            deleted_albums: 0,
            deleted_artists: 0,
        }));
    }

    let delete_set: std::collections::HashSet<i64> =
        body.delete_track_ids.iter().copied().collect();

    #[derive(sqlx::FromRow, Clone)]
    struct TwinMeta {
        track_id: i64,
        media_file_id: i64,
        media_folder_id: String,
        relative_path: String,
        is_placeholder: bool,
        album_id: Option<i64>,
        artist_id: Option<i64>,
        stream_count: i64,
    }

    // 1. Resolve all affected effective_file_ids
    let mut eff_ids = std::collections::HashSet::<i64>::new();
    for &tid in &delete_set {
        let eff: Option<i64> = sqlx::query_scalar(
            "SELECT COALESCE(mf.target_file_id, mf.id)
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ? AND mf.missing = 0",
        )
        .bind(tid)
        .fetch_optional(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if let Some(eid) = eff {
            eff_ids.insert(eid);
        }
    }

    // 2. Verify safety invariant: EVERY affected effective_file_id MUST have >= 1 surviving track!
    let mut plan: Vec<(Vec<TwinMeta>, Vec<TwinMeta>)> = Vec::new();
    for eid in eff_ids {
        let all = sqlx::query_as::<_, TwinMeta>(
            "SELECT
                t.id AS track_id,
                mf.id AS media_file_id,
                mf.media_folder_id,
                mf.relative_path,
                (mf.is_placeholder != 0) AS is_placeholder,
                t.album_id,
                t.artist_id,
                t.stream_count
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE mf.missing = 0 AND COALESCE(mf.target_file_id, mf.id) = ?
             ORDER BY mf.is_placeholder ASC, t.id ASC",
        )
        .bind(eid)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let mut keepers = Vec::new();
        let mut to_delete = Vec::new();
        for row in all {
            if delete_set.contains(&row.track_id) {
                to_delete.push(row);
            } else {
                keepers.push(row);
            }
        }
        if to_delete.is_empty() {
            continue;
        }
        if keepers.is_empty() {
            // Refusing to dereference a file completely without typed confirmation!
            return Err(StatusCode::BAD_REQUEST);
        }
        plan.push((keepers, to_delete));
    }

    let cfg = state.config.load();
    let resolve_abs = |folder_id: &str, rel: &str| -> Option<std::path::PathBuf> {
        cfg.paths
            .media_folders
            .iter()
            .find(|f| f.id == folder_id)
            .map(|f| f.path.join(rel))
    };

    let mut tx = state
        .db
        .write
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut deleted_tracks = 0usize;
    let mut affected_albums = std::collections::HashSet::<i64>::new();
    let mut affected_artists = std::collections::HashSet::<i64>::new();

    for (keepers, to_delete) in plan {
        let keeper = &keepers[0];

        // If the physical file itself is being pruned while the chosen keeper is a placeholder,
        // promote the keeper to own the physical file on disk so no audio is lost.
        if let Some(phys_del) = to_delete.iter().find(|t| !t.is_placeholder)
            && keeper.is_placeholder
        {
            let src_abs = resolve_abs(&phys_del.media_folder_id, &phys_del.relative_path)
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
            let keeper_ph_abs = resolve_abs(&keeper.media_folder_id, &keeper.relative_path)
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
            let new_rel = keeper
                .relative_path
                .strip_suffix(".upnplay")
                .unwrap_or(&keeper.relative_path)
                .to_string();
            let dst_abs = resolve_abs(&keeper.media_folder_id, &new_rel)
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

            if src_abs.exists() && src_abs != dst_abs {
                if let Some(parent) = dst_abs.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::rename(&src_abs, &dst_abs).is_err() {
                    std::fs::copy(&src_abs, &dst_abs)
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    let _ = std::fs::remove_file(&src_abs);
                }
            }
            if keeper_ph_abs.exists() && keeper_ph_abs != dst_abs {
                let _ = std::fs::remove_file(&keeper_ph_abs);
            }
            remove_trashed_entries(&cfg.paths.trash_dir, &keeper.media_folder_id, &keeper.relative_path);

            // Copy technical metadata & mark keeper as physical file
            sqlx::query(
                "UPDATE media_files SET
                    relative_path = ?,
                    is_placeholder = 0,
                    target_file_id = NULL,
                    target_media_folder_id = NULL,
                    target_relative_path = NULL,
                    target_xxhash64 = NULL,
                    dangling = 0,
                    size_bytes = (SELECT size_bytes FROM media_files WHERE id = ?),
                    xxhash64 = (SELECT xxhash64 FROM media_files WHERE id = ?),
                    codec = (SELECT codec FROM media_files WHERE id = ?),
                    sample_rate = (SELECT sample_rate FROM media_files WHERE id = ?),
                    bit_depth = (SELECT bit_depth FROM media_files WHERE id = ?),
                    bitrate_kbps = (SELECT bitrate_kbps FROM media_files WHERE id = ?),
                    duration_ms = (SELECT duration_ms FROM media_files WHERE id = ?),
                    updated_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(&new_rel)
            .bind(phys_del.media_file_id)
            .bind(phys_del.media_file_id)
            .bind(phys_del.media_file_id)
            .bind(phys_del.media_file_id)
            .bind(phys_del.media_file_id)
            .bind(phys_del.media_file_id)
            .bind(phys_del.media_file_id)
            .bind(keeper.media_file_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            // Repoint any other surviving placeholders to the newly promoted physical file (DB + disk)
            let other_placeholders: Vec<(i64, String, String)> = sqlx::query_as(
                "SELECT id, media_folder_id, relative_path
                 FROM media_files
                 WHERE target_file_id = ? AND id != ?",
            )
            .bind(phys_del.media_file_id)
            .bind(keeper.media_file_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            for (other_id, other_folder, other_rel) in other_placeholders {
                sqlx::query(
                    "UPDATE media_files
                     SET target_file_id = ?, target_media_folder_id = ?, target_relative_path = ?, updated_at = datetime('now')
                     WHERE id = ?",
                )
                .bind(keeper.media_file_id)
                .bind(&keeper.media_folder_id)
                .bind(&new_rel)
                .bind(other_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

                if let Some(other_abs) = resolve_abs(&other_folder, &other_rel) {
                    repoint_placeholder_on_disk(&other_abs, &keeper.media_folder_id, &new_rel);
                }
            }
        }

        for del in to_delete {
            if let Some(aid) = del.album_id {
                affected_albums.insert(aid);
            }
            if let Some(arid) = del.artist_id {
                affected_artists.insert(arid);
            }

            // If deleting a placeholder, remove its .upnplay file from disk
            if del.is_placeholder
                && let Some(abs) = resolve_abs(&del.media_folder_id, &del.relative_path)
                && abs.exists()
            {
                let _ = std::fs::remove_file(&abs);
            }
            remove_trashed_entries(&cfg.paths.trash_dir, &del.media_folder_id, &del.relative_path);

            // Transfer stream_count, favorites, and playlist entries to the keeper track
            if del.stream_count > 0 {
                sqlx::query("UPDATE tracks SET stream_count = stream_count + ? WHERE id = ?")
                    .bind(del.stream_count)
                    .bind(keeper.track_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            }
            sqlx::query(
                "INSERT OR IGNORE INTO favorites (username, entity_type, entity_id)
                 SELECT username, 'track', ? FROM favorites
                 WHERE entity_type = 'track' AND entity_id = ?",
            )
            .bind(keeper.track_id)
            .bind(del.track_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sqlx::query("DELETE FROM favorites WHERE entity_type = 'track' AND entity_id = ?")
                .bind(del.track_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            sqlx::query(
                "UPDATE playlist_tracks SET track_id = ?
                 WHERE track_id = ?
                   AND playlist_id NOT IN (SELECT playlist_id FROM playlist_tracks WHERE track_id = ?)",
            )
            .bind(keeper.track_id)
            .bind(del.track_id)
            .bind(keeper.track_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            sqlx::query("DELETE FROM entity_plugin_data WHERE entity_type = 'track' AND entity_id = ?")
                .bind(del.track_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sqlx::query("DELETE FROM plugin_cache WHERE entity_type = 'track' AND entity_id = ?")
                .bind(del.track_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            // Cascades to tracks, playlist_tracks, duplicate_members, duplicate_ignores
            sqlx::query("DELETE FROM media_files WHERE id = ?")
                .bind(del.media_file_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            deleted_tracks += 1;
        }
    }

    // Remove duplicate groups that now have < 2 members
    sqlx::query(
        "DELETE FROM duplicate_groups
         WHERE (SELECT COUNT(*) FROM duplicate_members dm WHERE dm.group_id = duplicate_groups.id) < 2",
    )
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Prune any affected albums that now have 0 tracks
    let mut deleted_albums = 0usize;
    for aid in affected_albums {
        let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tracks WHERE album_id = ?")
            .bind(aid)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if remaining == 0 {
            if let Ok(Some(Some(arid))) = sqlx::query_scalar::<_, Option<i64>>(
                "SELECT album_artist_id FROM albums WHERE id = ?",
            )
            .bind(aid)
            .fetch_optional(&mut *tx)
            .await
            {
                affected_artists.insert(arid);
            }
            let _ = sqlx::query("DELETE FROM favorites WHERE entity_type = 'album' AND entity_id = ?")
                .bind(aid)
                .execute(&mut *tx)
                .await;
            let res = sqlx::query("DELETE FROM albums WHERE id = ?")
                .bind(aid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if res.rows_affected() > 0 {
                deleted_albums += 1;
            }
        }
    }

    // Prune any affected artists that now have 0 tracks and 0 albums
    let mut deleted_artists = 0usize;
    for arid in affected_artists {
        let rt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tracks WHERE artist_id = ?")
            .bind(arid)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let ra: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM albums WHERE album_artist_id = ?")
            .bind(arid)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rc: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM track_artists WHERE artist_id = ?")
            .bind(arid)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if rt == 0 && ra == 0 && rc == 0 {
            let _ = sqlx::query("DELETE FROM favorites WHERE entity_type = 'artist' AND entity_id = ?")
                .bind(arid)
                .execute(&mut *tx)
                .await;
            let res = sqlx::query("DELETE FROM artists WHERE id = ?")
                .bind(arid)
                .execute(&mut *tx)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if res.rows_affected() > 0 {
                deleted_artists += 1;
            }
        }
    }

    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(Json(DeleteEntityResp {
        deleted_tracks,
        deleted_albums,
        deleted_artists,
    }))
}

pub async fn delete_track(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<DeleteConfirmReq>,
) -> Result<Json<DeleteEntityResp>, StatusCode> {
    require_admin(&state, &jar).await?;

    let expected_title: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(override_title, cached_title) FROM tracks WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(expected_title) = expected_title else {
        return Err(StatusCode::NOT_FOUND);
    };

    if body.confirm_name.trim() != expected_title.trim() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let resp = delete_tracks_and_prune_parents(&state, &[id], &[], &[]).await?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(Json(resp))
}

pub async fn delete_album(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<DeleteConfirmReq>,
) -> Result<Json<DeleteEntityResp>, StatusCode> {
    require_admin(&state, &jar).await?;

    let album_row: Option<(String, Option<i64>)> = sqlx::query_as(
        "SELECT COALESCE(override_title, cached_title), album_artist_id FROM albums WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db.read)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((expected_title, album_artist_id)) = album_row else {
        return Err(StatusCode::NOT_FOUND);
    };

    if body.confirm_name.trim() != expected_title.trim() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let track_ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM tracks WHERE album_id = ?")
        .bind(id)
        .fetch_all(&state.db.read)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let extra_artists: Vec<i64> = album_artist_id.into_iter().collect();
    let resp = delete_tracks_and_prune_parents(&state, &track_ids, &[id], &extra_artists).await?;
    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(Json(resp))
}

#[derive(Deserialize)]
pub struct MergeAlbumsReq {
    pub target_album_id: i64,
    pub source_album_ids: Vec<i64>,
    #[serde(default)]
    pub mark_as_compilation: bool,
}

#[derive(Serialize)]
pub struct MergeAlbumsResp {
    pub id: i64,
    pub merged_count: usize,
    pub is_compilation: bool,
}

pub async fn get_album_merge_candidates(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<Vec<crate::db::library::AlbumDto>>, StatusCode> {
    require_admin(&state, &jar).await?;
    let user = resolve_current_user(&state, &jar).await;
    let Some(albums) = crate::db::library::list_same_title_albums(&state.db, &user, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    Ok(Json(albums))
}

pub async fn merge_albums_bulk(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<MergeAlbumsReq>,
) -> Result<Json<MergeAlbumsResp>, StatusCode> {
    require_admin(&state, &jar).await?;

    let target_exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM albums WHERE id = ?")
            .bind(body.target_album_id)
            .fetch_optional(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if target_exists.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }

    let sources: Vec<i64> = body
        .source_album_ids
        .into_iter()
        .filter(|&sid| sid != body.target_album_id)
        .collect();
    if sources.is_empty() && !body.mark_as_compilation {
        return Err(StatusCode::BAD_REQUEST);
    }

    let merged_count = merge_albums_into_target(
        &state.db,
        body.target_album_id,
        &sources,
        body.mark_as_compilation,
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let is_compilation: bool =
        sqlx::query_scalar::<_, i64>("SELECT is_compilation FROM albums WHERE id = ?")
            .bind(body.target_album_id)
            .fetch_optional(&state.db.read)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .unwrap_or(0)
            != 0;

    let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    Ok(Json(MergeAlbumsResp {
        id: body.target_album_id,
        merged_count,
        is_compilation,
    }))
}

#[derive(Deserialize)]
pub struct RunAlbumPluginActionReq {
    pub plugin_name: String,
    pub action_id: String,
}

pub async fn run_album_plugin_action(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(album_id): Path<i64>,
    Json(body): Json<RunAlbumPluginActionReq>,
) -> Result<Json<crate::plugins::PluginTrackSyncPreviewDto>, StatusCode> {
    require_admin(&state, &jar).await?;
    require_feature(state.config.load().features.plugins)?;
    let cfg = state.config.load();
    let Some(preview) = crate::plugins::preview_album_track_sync(
        &state.db,
        &cfg,
        body.plugin_name.trim(),
        body.action_id.trim(),
        album_id,
    )
    .await
    .map_err(|e| {
        tracing::warn!(error = %e, album_id, plugin = %body.plugin_name, "album plugin action failed");
        StatusCode::BAD_GATEWAY
    })?
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    Ok(Json(preview))
}

#[derive(Deserialize)]
pub struct TrackUpdateItem {
    pub track_id: i64,
    pub title: Option<String>,
    pub disc_number: Option<i32>,
    pub track_number: Option<i32>,
    pub disc_subtitle: Option<String>,
}

#[derive(Deserialize)]
pub struct AlbumMetadataUpdateItem {
    pub title: Option<String>,
    pub year: Option<i32>,
    pub label: Option<String>,
    pub release_date: Option<String>,
    pub release_country: Option<String>,
    pub catalog_number: Option<String>,
    pub release_format: Option<String>,
    pub description: Option<String>,
    pub genres: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct ApplyAlbumTrackUpdatesReq {
    #[serde(default)]
    pub album: Option<AlbumMetadataUpdateItem>,
    #[serde(default)]
    pub updates: Vec<TrackUpdateItem>,
}

#[derive(Serialize)]
pub struct ApplyAlbumTrackUpdatesResp {
    pub updated: usize,
    pub album_updated: bool,
}

pub async fn apply_album_track_updates(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(album_id): Path<i64>,
    Json(body): Json<ApplyAlbumTrackUpdatesReq>,
) -> Result<Json<ApplyAlbumTrackUpdatesResp>, StatusCode> {
    require_admin(&state, &jar).await?;

    let mut tx = state
        .db
        .write
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut album_updated = false;
    if let Some(ref album_meta) = body.album {
        let new_title = album_meta
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let new_label = album_meta
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let new_release_date = album_meta
            .release_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let new_release_country = album_meta
            .release_country
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let new_catalog_number = album_meta
            .catalog_number
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let new_release_format = album_meta
            .release_format
            .as_deref()
            .map(str::trim)
            .filter(|s| matches!(*s, "CD" | "LP" | "Digital"));
        let new_description = album_meta
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let new_genres_json = album_meta
            .genres
            .as_ref()
            .filter(|g| !g.is_empty())
            .and_then(|g| serde_json::to_string(g).ok());
        let new_norm_title = new_title.map(crate::db::merge::normalize_album_title);
        let new_sort_name = new_title.map(compute_sort_name);

        let res = sqlx::query(
            "UPDATE albums SET
                override_title = COALESCE(?, override_title),
                normalized_title = COALESCE(?, normalized_title),
                sort_name = COALESCE(?, sort_name),
                override_year = COALESCE(?, override_year),
                label = COALESCE(?, label),
                override_label = COALESCE(?, override_label),
                release_date = COALESCE(?, release_date),
                release_country = COALESCE(?, release_country),
                catalog_number = COALESCE(?, catalog_number),
                release_format = COALESCE(?, release_format),
                description = COALESCE(?, description),
                genres = COALESCE(?, genres),
                updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(new_title)
        .bind(new_norm_title)
        .bind(new_sort_name)
        .bind(album_meta.year.filter(|&y| y > 0))
        .bind(new_label)
        .bind(new_label)
        .bind(new_release_date)
        .bind(new_release_country)
        .bind(new_catalog_number)
        .bind(new_release_format)
        .bind(new_description)
        .bind(new_genres_json)
        .bind(album_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        album_updated = res.rows_affected() > 0;
    }

    let mut updated = 0usize;
    for item in &body.updates {
        let title = item
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let disc_sub = item
            .disc_subtitle
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let res = sqlx::query(
            "UPDATE tracks SET
                override_title = COALESCE(?, override_title),
                override_disc_number = COALESCE(?, override_disc_number),
                override_track_number = COALESCE(?, override_track_number),
                override_disc_subtitle = COALESCE(?, override_disc_subtitle),
                updated_at = datetime('now')
             WHERE id = ? AND album_id = ?",
        )
        .bind(title)
        .bind(item.disc_number)
        .bind(item.track_number)
        .bind(disc_sub)
        .bind(item.track_id)
        .bind(album_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if res.rows_affected() > 0 {
            updated += 1;
        }
    }

    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if updated > 0 || album_updated {
        let _ = state.jobs.events.send(ServerEvent::LibraryUpdated);
    }

    Ok(Json(ApplyAlbumTrackUpdatesResp {
        updated,
        album_updated,
    }))
}

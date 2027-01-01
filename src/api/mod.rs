pub mod admin;
pub mod cast;
pub mod external;
pub mod library;
pub mod playlists;
pub mod spa;
pub mod stream;
pub mod ws;

use crate::api::external::{LoginRateLimiter, external_access_middleware};
use crate::api::stream::StreamTracker;
use crate::auth::{LEGACY_SESSION_COOKIE_NAME, SESSION_COOKIE_NAME};
use crate::config::{ANONYMOUS_USERNAME, AppConfig, PathFilter, UserRole};
use crate::db::Database;
use crate::jobs::JobExecutor;
use crate::upnp::control_point::ControlPoint;
use crate::upnp::media_server;
use arc_swap::ArcSwap;
use axum::Router;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware;
use axum::routing::{delete, get, patch, post, put};
use axum_extra::extract::CookieJar;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub config: Arc<ArcSwap<AppConfig>>,
    pub jobs: Arc<JobExecutor>,
    pub control_point: Arc<ControlPoint>,
    pub udn: String,
    pub login_limiter: Arc<LoginRateLimiter>,
    pub stream_tracker: Arc<StreamTracker>,
}

pub fn require_feature(enabled: bool) -> Result<(), StatusCode> {
    if enabled {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub username: String,
    pub role: UserRole,
    pub path_filter: PathFilter,
    pub tabs: Option<Vec<String>>,
}

impl CurrentUser {
    pub fn anonymous(cfg: &AppConfig) -> Self {
        Self {
            username: ANONYMOUS_USERNAME.to_string(),
            role: UserRole::Anonymous,
            path_filter: PathFilter::from_config(
                &cfg.anonymous.include_paths,
                &cfg.anonymous.exclude_paths,
                &cfg.paths.media_folders,
            ),
            tabs: cfg.anonymous.tabs.clone(),
        }
    }

    pub fn is_admin(&self) -> bool {
        self.role == UserRole::Admin
    }

    pub fn is_authenticated(&self) -> bool {
        self.role != UserRole::Anonymous
    }
}

pub async fn resolve_current_user(state: &AppState, jar: &CookieJar) -> CurrentUser {
    let cfg = state.config.load();
    let token = jar
        .get(SESSION_COOKIE_NAME)
        .or_else(|| jar.get(LEGACY_SESSION_COOKIE_NAME))
        .map(|c| c.value().to_string());

    let Some(token) = token else {
        return CurrentUser::anonymous(&cfg);
    };

    let username: Option<String> = sqlx::query_scalar(
        "SELECT username FROM user_sessions WHERE token = ? AND expires_at > datetime('now')",
    )
    .bind(&token)
    .fetch_optional(&state.db.read)
    .await
    .ok()
    .flatten();

    let Some(username) = username else {
        return CurrentUser::anonymous(&cfg);
    };

    if let Some(user_cfg) = cfg
        .effective_users()
        .into_iter()
        .find(|u| u.username == username)
    {
        return CurrentUser {
            username: user_cfg.username,
            role: user_cfg.role,
            path_filter: PathFilter::from_config(
                &user_cfg.include_paths,
                &user_cfg.exclude_paths,
                &cfg.paths.media_folders,
            ),
            tabs: user_cfg.tabs,
        };
    }

    CurrentUser::anonymous(&cfg)
}

pub async fn is_admin(state: &AppState, jar: &CookieJar) -> bool {
    let cfg = state.config.load();
    if !cfg.features.admin_ui {
        return false;
    }
    resolve_current_user(state, jar).await.is_admin()
}

pub async fn require_admin(state: &AppState, jar: &CookieJar) -> Result<(), StatusCode> {
    if !state.config.load().features.admin_ui {
        return Err(StatusCode::NOT_FOUND);
    }
    if is_admin(state, jar).await {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

pub fn build_api_router(state: AppState) -> Router {
    build_api_router_with_external(state, false)
}

pub fn build_api_router_with_external(state: AppState, force_external: bool) -> Router {
    let cors_origins: Vec<HeaderValue> = state
        .config
        .load()
        .external_access
        .cors_allowed_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o.trim()).ok())
        .collect();

    let mw_state = (state.clone(), force_external);

    let router = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/ui-config", get(library::get_ui_config))
        .route("/api/albums", get(library::get_albums))
        .route("/api/albums/{id}", get(library::get_album))
        .route("/api/artists", get(library::get_artists))
        .route("/api/artists/{id}", get(library::get_artist))
        .route("/api/artists/{id}/tracks", get(library::get_artist_tracks))
        .route("/api/tracks", get(library::get_tracks))
        .route("/api/files", get(library::get_files))
        .route("/api/files/tracks", post(library::get_files_tracks))
        .route("/api/tracks/{id}/played", post(library::mark_track_played))
        .route("/api/tracks/{id}/info", get(library::get_track_info))
        .route("/api/search", get(library::search))
        .route("/api/art/{id}", get(library::serve_art))
        .route("/api/scan/refresh", post(library::trigger_refresh))
        .route("/stream/{track_id}", get(stream::stream_track))
        // Auth (multi-user login/logout; /api/admin/login kept as alias)
        .route("/api/auth/login", post(admin::login))
        .route("/api/auth/logout", post(admin::logout))
        .route("/api/art/proxy", get(admin::proxy_art_url_open))
        // Playlists & Favorites
        .route("/api/playlists", get(playlists::list).post(playlists::create))
        .route(
            "/api/playlists/shared/{token}",
            get(playlists::get_shared),
        )
        .route(
            "/api/playlists/{id}",
            get(playlists::get_one)
                .patch(playlists::rename)
                .delete(playlists::delete_one),
        )
        .route(
            "/api/playlists/{id}/share",
            post(playlists::create_share).delete(playlists::revoke_share),
        )
        .route("/api/playlists/{id}/art", post(playlists::upload_art))
        .route(
            "/api/playlists/{id}/art/from-source",
            post(playlists::save_art_from_source),
        )
        .route("/api/playlists/{id}/tracks", post(playlists::add_tracks))
        .route("/api/playlists/{id}/tracks/order", put(playlists::reorder_tracks))
        .route(
            "/api/playlists/{id}/tracks/{entry_id}",
            delete(playlists::remove_track),
        )
        .route("/api/favorites", get(playlists::list_favorites))
        .route(
            "/api/favorites/{entity_type}/{id}",
            put(playlists::add_favorite).delete(playlists::remove_favorite),
        )
        // Admin
        .route("/api/admin/login", post(admin::login))
        .route("/api/admin/logout", post(admin::logout))
        .route("/api/admin/plugins", get(admin::list_plugins))
        .route(
            "/api/admin/{entity_type}/{id}/plugin-data",
            get(admin::get_entity_plugin_data),
        )
        .route(
            "/api/admin/tracks/{id}",
            patch(admin::edit_track).delete(admin::delete_track),
        )
        .route(
            "/api/admin/tracks/{id}/trash-stream",
            get(stream::stream_trashed_track),
        )
        .route(
            "/api/admin/albums/{id}",
            patch(admin::edit_album).delete(admin::delete_album),
        )
        .route(
            "/api/admin/albums/{id}/merge-candidates",
            get(admin::get_album_merge_candidates),
        )
        .route("/api/admin/albums/merge", post(admin::merge_albums_bulk))
        .route(
            "/api/admin/albums/{id}/discs/{disc_number}",
            patch(admin::edit_album_disc),
        )
        .route(
            "/api/admin/albums/{id}/plugin-action",
            post(admin::run_album_plugin_action),
        )
        .route(
            "/api/admin/albums/{id}/apply-track-updates",
            post(admin::apply_album_track_updates),
        )
        .route("/api/admin/artists/{id}", patch(admin::edit_artist))
        .route(
            "/api/admin/artists/{id}/logo",
            post(admin::upload_artist_logo).delete(admin::delete_artist_logo),
        )
        .route(
            "/api/admin/artists/{id}/logo/from-url",
            post(admin::save_artist_logo_from_url),
        )
        .route(
            "/api/admin/artists/{id}/logo/query-plugin",
            post(admin::query_plugin_artist_logo),
        )
        .route("/api/admin/{entity_type}/{id}/art", post(admin::upload_art))
        .route(
            "/api/admin/{entity_type}/{id}/art/from-source",
            post(admin::save_art_from_source),
        )
        .route(
            "/api/admin/{entity_type}/{id}/art-candidates",
            get(admin::list_art_candidates),
        )
        .route(
            "/api/admin/{entity_type}/{id}/art/query-plugin",
            post(admin::query_plugin_art),
        )
        .route("/api/admin/art/candidate", get(admin::preview_art_candidate))
        .route("/api/admin/art/proxy", get(admin::proxy_art_url))
        .route(
            "/api/admin/{entity_type}/{id}/rescan",
            post(admin::rescan_entity),
        )
        .route(
            "/api/admin/{entity_type}/{id}/rescan-encoding",
            post(admin::rescan_encoding),
        )
        .route(
            "/api/admin/{entity_type}/{id}/write-tags",
            post(admin::write_tags),
        )
        .route(
            "/api/admin/tracks/plugin-action/preview",
            post(admin::preview_tracks_plugin_action),
        )
        .route(
            "/api/admin/tracks/recognize",
            post(admin::recognize_tracks),
        )
        .route(
            "/api/admin/tracks/twins/preview",
            post(admin::preview_track_twins),
        )
        .route(
            "/api/admin/tracks/twins/prune",
            post(admin::prune_track_twins),
        )
        .route("/api/admin/duplicates", get(admin::list_duplicates))
        .route(
            "/api/admin/duplicates/rescan",
            post(admin::rescan_duplicates),
        )
        .route(
            "/api/admin/tracks/{id}/duplicates",
            get(admin::list_track_duplicates),
        )
        .route(
            "/api/admin/duplicates/{group_id}/members/{track_id}/restore",
            post(admin::restore_duplicate_member),
        )
        .route(
            "/api/admin/duplicates/{group_id}/members/{track_id}/duplicate",
            post(admin::duplicate_canonical_member),
        )
        .route(
            "/api/admin/duplicates/{group_id}/dismiss",
            post(admin::dismiss_duplicate),
        )
        .route(
            "/api/admin/duplicates/{group_id}/mark-strong",
            post(admin::mark_strong_duplicate),
        )
        .route(
            "/api/admin/duplicates/{group_id}/prune",
            post(admin::prune_duplicate),
        )
        // UPnP Cast (Control Point)
        .route("/api/cast/renderers", get(cast::list_renderers))
        .route("/api/cast/{renderer_id}/status", get(cast::transport_status))
        .route("/api/cast/{renderer_id}/session", get(cast::transport_session))
        .route("/api/cast/{renderer_id}/play-queue", post(cast::play_queue))
        .route("/api/cast/{renderer_id}/play", post(cast::transport_play))
        .route("/api/cast/{renderer_id}/pause", post(cast::transport_pause))
        .route("/api/cast/{renderer_id}/next", post(cast::transport_next))
        .route("/api/cast/{renderer_id}/prev", post(cast::transport_prev))
        .route("/api/cast/{renderer_id}/seek", post(cast::transport_seek))
        .route("/api/cast/{renderer_id}/volume", post(cast::transport_volume))
        .route("/api/cast/{renderer_id}/queue/next", post(cast::queue_next))
        .route("/api/cast/{renderer_id}/queue/append", post(cast::queue_append))
        // UPnP MediaServer (DLNA)
        .route("/upnp/device.xml", get(media_server::device_xml))
        .route("/upnp/icon/{file}", get(media_server::serve_icon))
        .route("/favicon.ico", get(media_server::serve_favicon_ico))
        .route("/favicon.png", get(media_server::serve_favicon_png))
        .route(
            "/apple-touch-icon.png",
            get(media_server::serve_apple_touch_icon),
        )
        .route("/upnp/ContentDirectory.xml", get(media_server::content_directory_scpd))
        .route("/upnp/ConnectionManager.xml", get(media_server::connection_manager_scpd))
        .route("/upnp/MediaReceiverRegistrar.xml", get(media_server::media_receiver_scpd))
        .route("/upnp/control/ContentDirectory", post(media_server::control_content_directory))
        .route("/upnp/control/ConnectionManager", post(media_server::control_connection_manager))
        .route("/upnp/control/MediaReceiverRegistrar", post(media_server::control_media_receiver))
        // WebSocket live updates
        .route("/api/ws", get(ws::ws_handler))
        // Embedded Svelte 5 SPA fallback
        .fallback(spa::serve_spa)
        .layer(middleware::from_fn_with_state(
            mw_state,
            external_access_middleware,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    if cors_origins.is_empty() {
        router
    } else {
        router.layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(cors_origins))
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                    Method::OPTIONS,
                ])
                .allow_headers([header::CONTENT_TYPE, header::ACCEPT])
                .allow_credentials(true),
        )
    }
}

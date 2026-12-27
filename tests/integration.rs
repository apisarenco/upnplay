use arc_swap::ArcSwap;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use upnplay::api::{AppState, build_api_router};
use upnplay::config::{AppConfig, MediaFolderConfig};
use upnplay::db::Database;
use upnplay::jobs::JobExecutor;
use upnplay::scanner::placeholder::{PlaceholderFile, write_placeholder};
use upnplay::scanner::scan_all_folders;
use upnplay::upnp::control_point::ControlPoint;
use std::sync::Arc;
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

async fn test_app(cfg: AppConfig) -> (axum::Router, Database, CancellationToken) {
    let db = Database::connect(&cfg.paths.db_path).await.unwrap();
    let udn = db.get_or_create_udn(None).await.unwrap();
    let shared_cfg = Arc::new(ArcSwap::from_pointee(cfg));
    let shutdown = CancellationToken::new();
    let jobs = JobExecutor::start(db.clone(), shared_cfg.clone(), shutdown.clone());
    let cp = ControlPoint::new();
    let state = AppState {
        db: db.clone(),
        config: shared_cfg,
        jobs,
        control_point: cp,
        udn,
    };
    (build_api_router(state), db, shutdown)
}

#[tokio::test]
async fn barebones_mode_disables_optional_endpoints_and_serves_embedded_spa() {
    let dir = tempdir().unwrap();
    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("barebones.sqlite");
    cfg.features.playlists = false;
    cfg.features.favorites = false;
    cfg.features.search = false;
    cfg.features.upnp_media_server = false;
    cfg.features.admin_ui = false;

    let (app, _db, shutdown) = test_app(cfg).await;

    // Embedded Svelte SPA root serves HTML
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // /api/ui-config reports filtered tabs
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/ui-config")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 64).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["tabs"], serde_json::json!(["albums", "artists", "tracks"]));

    // Disabled features return 404
    for uri in ["/api/playlists", "/api/favorites", "/api/search?q=test", "/upnp/device.xml"] {
        let r = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "expected 404 for {uri}");
    }

    shutdown.cancel();
}

#[tokio::test]
async fn upnp_device_xml_and_content_directory_browse_work() {
    let dir = tempdir().unwrap();
    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("upnp.sqlite");

    let (app, _db, shutdown) = test_app(cfg).await;

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/upnp/device.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let xml = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 1024 * 64)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(xml.contains("urn:schemas-upnp-org:device:MediaServer:1"));

    let browse_body = r#"<s:Envelope><s:Body><u:Browse><ObjectID>0</ObjectID></u:Browse></s:Body></s:Envelope>"#;
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/upnp/control/ContentDirectory")
                .header("SOAPACTION", "\"urn:schemas-upnp-org:service:ContentDirectory:1#Browse\"")
                .body(Body::from(browse_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let soap = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 1024 * 64)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(soap.contains("BrowseResponse"));
    assert!(soap.contains("Albums"));

    shutdown.cancel();
}

#[tokio::test]
async fn placeholder_upnplay_preserves_album_tracklist_on_fresh_scan() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(media.join("Compilation")).unwrap();

    let ph = PlaceholderFile {
        version: 1,
        target_media_folder_id: "main".into(),
        target_relative_path: "Studio/01 - Track.flac".into(),
        target_xxhash64: "deadbeef01234567".into(),
        title: "Careless Whisper".into(),
        artist: "George Michael".into(),
        album: "Ladies & Gentlemen".into(),
        album_artist: Some("George Michael".into()),
        year: Some(1998),
        disc_number: Some(1),
        disc_subtitle: Some("For the Heart".into()),
        track_number: Some(1),
    };
    write_placeholder(&media.join("Compilation/01 - Careless Whisper.mp3.upnplay"), &ph).unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("fresh.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media,
    }];

    let db = Database::connect(&cfg.paths.db_path).await.unwrap();
    let stats = scan_all_folders(&db, &cfg).await.unwrap();
    assert_eq!(stats.placeholders_resolved, 1);

    let albums = upnplay::db::library::list_albums(&db, None, None).await.unwrap();
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].title, "Ladies & Gentlemen");

    let detail = upnplay::db::library::get_album_detail(&db, albums[0].id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.tracks.len(), 1);
    assert_eq!(detail.tracks[0].title, "Careless Whisper");
    assert_eq!(detail.tracks[0].disc_subtitle.as_deref(), Some("For the Heart"));
    assert!(detail.tracks[0].is_placeholder);
    assert!(detail.tracks[0].dangling); // Target studio file not present in this fixture
}

#[tokio::test]
async fn upnp_device_xml_advertises_and_serves_configured_icon() {
    let dir = tempdir().unwrap();
    let icon_path = dir.path().join("flower.png");
    let img: image::ImageBuffer<image::Rgb<u8>, Vec<u8>> =
        image::ImageBuffer::from_pixel(64, 64, image::Rgb([200, 109, 59]));
    img.save(&icon_path).unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("icon.sqlite");
    cfg.server.icon_path = Some(icon_path);

    let (app, _db, shutdown) = test_app(cfg).await;

    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/upnp/device.xml").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let xml = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 1024 * 64)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(xml.contains("<iconList>"));
    assert!(xml.contains("/upnp/icon/120.png"));

    let icon_resp = app
        .clone()
        .oneshot(Request::builder().uri("/upnp/icon/120.png").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(icon_resp.status(), StatusCode::OK);
    assert_eq!(
        icon_resp.headers().get(axum::http::header::CONTENT_TYPE).unwrap(),
        "image/png"
    );
    let png_bytes = axum::body::to_bytes(icon_resp.into_body(), 1024 * 256)
        .await
        .unwrap();
    let decoded = image::load_from_memory(&png_bytes).unwrap();
    assert_eq!(decoded.width(), 120);
    assert_eq!(decoded.height(), 120);

    shutdown.cancel();
}

use arc_swap::ArcSwap;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use upnplay::api::external::LoginRateLimiter;
use upnplay::api::{AppState, CurrentUser, build_api_router};
use upnplay::config::{AppConfig, MediaFolderConfig, UserConfig, UserRole};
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
        login_limiter: Arc::new(LoginRateLimiter::new()),
        stream_tracker: Arc::new(upnplay::api::stream::StreamTracker::new()),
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

    let anon = CurrentUser::anonymous(&cfg);
    let albums = upnplay::db::library::list_albums(&db, &anon, None, None).await.unwrap();
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].title, "Ladies & Gentlemen");

    let detail = upnplay::db::library::get_album_detail(&db, &anon, albums[0].id)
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

#[tokio::test]
async fn rescan_preserves_artist_and_album_ids_and_merges_converging_entries() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(media.join("dirA")).unwrap();
    std::fs::create_dir_all(media.join("dirB")).unwrap();

    let ph_a_path = media.join("dirA/01.mp3.upnplay");
    let ph_a = PlaceholderFile {
        version: 1,
        target_media_folder_id: "main".into(),
        target_relative_path: "dirA/01.flac".into(),
        target_xxhash64: "aaaa1111".into(),
        title: "Track 1".into(),
        artist: "Zemfira".into(),
        album: "Prosti".into(),
        album_artist: Some("Zemfira".into()),
        year: Some(2000),
        disc_number: Some(1),
        disc_subtitle: None,
        track_number: Some(1),
    };
    write_placeholder(&ph_a_path, &ph_a).unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("rescan_preserve.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media.clone(),
    }];

    let db = Database::connect(&cfg.paths.db_path).await.unwrap();
    scan_all_folders(&db, &cfg).await.unwrap();

    let (orig_track_id, orig_artist_id, orig_album_id): (i64, i64, i64) =
        sqlx::query_as("SELECT id, artist_id, album_id FROM tracks LIMIT 1")
            .fetch_one(&db.read)
            .await
            .unwrap();

    // Add favorite for alice and add track to a playlist
    sqlx::query(
        "INSERT INTO favorites (username, entity_type, entity_id) VALUES
         ('alice', 'artist', ?),
         ('alice', 'album', ?)",
    )
    .bind(orig_artist_id)
    .bind(orig_album_id)
    .execute(&db.write)
    .await
    .unwrap();
    let pl_id: i64 = sqlx::query_scalar("INSERT INTO playlists (title) VALUES ('Favs') RETURNING id")
        .fetch_one(&db.write)
        .await
        .unwrap();
    sqlx::query("INSERT INTO playlist_tracks (playlist_id, track_id, position) VALUES (?, ?, 0)")
        .bind(pl_id)
        .bind(orig_track_id)
        .execute(&db.write)
        .await
        .unwrap();

    // Update tags to a brand-new Unicode name (simulating KOI-8 encoding fix) and re-scan
    let mut ph_a_fixed = ph_a.clone();
    ph_a_fixed.artist = "Земфира".into();
    ph_a_fixed.album_artist = Some("Земфира".into());
    ph_a_fixed.album = "Прости меня моя любовь".into();
    write_placeholder(&ph_a_path, &ph_a_fixed).unwrap();

    scan_all_folders(&db, &cfg).await.unwrap();

    // Verify original artist_id and album_id were PRESERVED in-place!
    let (new_artist_id, new_album_id): (i64, i64) =
        sqlx::query_as("SELECT artist_id, album_id FROM tracks WHERE id = ?")
            .bind(orig_track_id)
            .fetch_one(&db.read)
            .await
            .unwrap();
    assert_eq!(new_artist_id, orig_artist_id);
    assert_eq!(new_album_id, orig_album_id);

    // Favorites & playlist remain intact
    let fav_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM favorites WHERE username = 'alice' AND ((entity_type = 'artist' AND entity_id = ?) OR (entity_type = 'album' AND entity_id = ?))",
    )
    .bind(orig_artist_id)
    .bind(orig_album_id)
    .fetch_one(&db.read)
    .await
    .unwrap();
    assert_eq!(fav_count, 2);

    // Now add a second release with a different artist/album spelling, favorite for bob, then converge tags
    let ph_b_path = media.join("dirB/02.mp3.upnplay");
    let ph_b = PlaceholderFile {
        version: 1,
        target_media_folder_id: "main".into(),
        target_relative_path: "dirB/02.flac".into(),
        target_xxhash64: "bbbb2222".into(),
        title: "Track 2".into(),
        artist: "Zемфира".into(),
        album: "Prosti (2000)".into(),
        album_artist: Some("Zемфира".into()),
        year: Some(2000),
        disc_number: Some(1),
        disc_subtitle: None,
        track_number: Some(2),
    };
    write_placeholder(&ph_b_path, &ph_b).unwrap();
    scan_all_folders(&db, &cfg).await.unwrap();

    let (b_artist_id, b_album_id): (i64, i64) = sqlx::query_as(
        "SELECT artist_id, album_id FROM tracks WHERE id != ? LIMIT 1",
    )
    .bind(orig_track_id)
    .fetch_one(&db.read)
    .await
    .unwrap();
    assert_ne!(b_artist_id, orig_artist_id);
    assert_ne!(b_album_id, orig_album_id);

    sqlx::query(
        "INSERT INTO favorites (username, entity_type, entity_id) VALUES
         ('bob', 'artist', ?),
         ('bob', 'album', ?)",
    )
    .bind(b_artist_id)
    .bind(b_album_id)
    .execute(&db.write)
    .await
    .unwrap();

    // Update dirB's tags to converge onto Земфира / Прости меня моя любовь and re-scan
    let mut ph_b_fixed = ph_b.clone();
    ph_b_fixed.artist = "ЗЕМФИРА".into(); // uppercase Cyrillic should normalize identically!
    ph_b_fixed.album_artist = Some("ЗЕМФИРА".into());
    ph_b_fixed.album = "ПРОСТИ МЕНЯ МОЯ ЛЮБОВЬ".into();
    write_placeholder(&ph_b_path, &ph_b_fixed).unwrap();
    scan_all_folders(&db, &cfg).await.unwrap();

    // Only 1 artist and 1 album remain, and both alice & bob's favorites are preserved
    let artist_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM artists")
        .fetch_one(&db.read)
        .await
        .unwrap();
    let album_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM albums")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(artist_count, 1);
    assert_eq!(album_count, 1);

    let fav_users: Vec<String> = sqlx::query_scalar(
        "SELECT username FROM favorites WHERE entity_type = 'album' AND entity_id = ? ORDER BY username",
    )
    .bind(orig_album_id)
    .fetch_all(&db.read)
    .await
    .unwrap();
    assert_eq!(fav_users, vec!["alice", "bob"]);
}

#[tokio::test]
async fn admin_edit_artist_and_album_conflict_and_confirm_merge() {
    let dir = tempdir().unwrap();
    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("admin_merge.sqlite");
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret123".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let (app, db, shutdown) = test_app(cfg).await;

    // Log in as admin to obtain session cookie
    let login_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret123"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_resp.status(), StatusCode::NO_CONTENT);
    let cookie = login_resp
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // Seed two artists and albums
    let ar1: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name) VALUES ('Zemfira', 'zemfira') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let ar2: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name) VALUES ('Земфира', 'земфира') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al1: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title) VALUES (?, 'Альбом', 'альбом') RETURNING id",
    )
    .bind(ar1)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al2: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title) VALUES (?, 'Альбом', 'альбом') RETURNING id",
    )
    .bind(ar2)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al3: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title) VALUES (?, 'Альбом 2', 'альбом 2') RETURNING id",
    )
    .bind(ar2)
    .fetch_one(&db.write)
    .await
    .unwrap();

    sqlx::query("INSERT INTO favorites (username, entity_type, entity_id) VALUES ('alice', 'artist', ?)")
        .bind(ar1)
        .execute(&db.write)
        .await
        .unwrap();

    // 1. Rename artist ar1 -> "Земфира" without confirm_merge => 409 Conflict
    let conflict_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/artists/{ar1}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"name":"Земфира"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict_resp.status(), StatusCode::CONFLICT);
    let cbody: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(conflict_resp.into_body(), 1024 * 64)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cbody["conflict"], true);
    assert_eq!(cbody["entity_type"], "artist");
    assert_eq!(cbody["target_id"], ar2);
    assert_eq!(cbody["target_name"], "Земфира");

    // 2. Confirm merge => 200 OK { id: ar2, merged: true }
    let merge_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/artists/{ar1}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"name":"Земфира","confirm_merge":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(merge_resp.status(), StatusCode::OK);
    let mbody: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(merge_resp.into_body(), 1024 * 64)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(mbody["id"], ar2);
    assert_eq!(mbody["merged"], true);

    // alice's favorite migrated to ar2, and al1/al2 cascade-merged into a single album
    let fav_migrated: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM favorites WHERE username = 'alice' AND entity_type = 'artist' AND entity_id = ?",
    )
    .bind(ar2)
    .fetch_one(&db.read)
    .await
    .unwrap();
    assert_eq!(fav_migrated, 1);

    let remaining_albums: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM albums")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(remaining_albums, 2); // merged(al1, al2) + al3

    // 3. Rename al3 -> "Альбом" without confirm_merge => 409 Conflict
    let al_conflict = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al3}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"title":"Альбом"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(al_conflict.status(), StatusCode::CONFLICT);
    let al_cbody: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(al_conflict.into_body(), 1024 * 64)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(al_cbody["entity_type"], "album");
    assert_eq!(al_cbody["target_name"], "Альбом");

    // 4. Confirm album merge => 200 OK, only 1 album left
    let al_merge = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al3}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"title":"Альбом","confirm_merge":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(al_merge.status(), StatusCode::OK);
    let final_albums: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM albums")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(final_albums, 1);
    let _ = (al1, al2);

    shutdown.cancel();
}

#[tokio::test]
async fn artists_and_albums_sort_by_sortable_name_neglecting_articles() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(&media).unwrap();

    let entries = [
        ("01.mp3.upnplay", "The Beatles", "The White Album"),
        ("02.mp3.upnplay", "A Perfect Circle", "...And Justice for All"),
        ("03.mp3.upnplay", "David Bowie", "An Evening"),
        ("04.mp3.upnplay", "Arctic Monkeys", "AM"),
    ];
    for (idx, (fname, artist, album)) in entries.iter().enumerate() {
        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: format!("src/{fname}.flac"),
            target_xxhash64: format!("hash{idx}"),
            title: format!("Song {idx}"),
            artist: (*artist).into(),
            album: (*album).into(),
            album_artist: Some((*artist).into()),
            year: Some(2000),
            disc_number: Some(1),
            disc_subtitle: None,
            track_number: Some(1),
        };
        write_placeholder(&media.join(fname), &ph).unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("sort_names.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media,
    }];

    let db = Database::connect(&cfg.paths.db_path).await.unwrap();
    scan_all_folders(&db, &cfg).await.unwrap();

    let anon = CurrentUser::anonymous(&cfg);
    let artists = upnplay::db::library::list_artists(&db, &anon, Some("name"), Some("asc"))
        .await
        .unwrap();
    let artist_names: Vec<&str> = artists.iter().map(|a| a.name.as_str()).collect();
    // "Arctic Monkeys" (arctic monkeys), "The Beatles" (beatles), "David Bowie" (david bowie), "A Perfect Circle" (perfect circle)
    assert_eq!(
        artist_names,
        vec!["Arctic Monkeys", "The Beatles", "David Bowie", "A Perfect Circle"]
    );

    let albums = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    let album_titles: Vec<&str> = albums.iter().map(|a| a.title.as_str()).collect();
    // "AM" (am), "...And Justice for All" (and justice for all), "An Evening" (evening), "The White Album" (white album)
    assert_eq!(
        album_titles,
        vec!["AM", "...And Justice for All", "An Evening", "The White Album"]
    );

    // Override David Bowie's sort_name to "bowie, david" -> should now sort before "The Beatles" ("beatles" < "bowie, david" < "perfect circle")
    // and override "The White Album" to "aaa white" -> should now sort first!
    let white_id = albums.iter().find(|a| a.title == "The White Album").unwrap().id;
    sqlx::query("UPDATE albums SET override_sort_name = 'aaa white' WHERE id = ?")
        .bind(white_id)
        .execute(&db.write)
        .await
        .unwrap();

    let albums_after = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(albums_after[0].title, "The White Album");
    assert_eq!(albums_after[0].sort_name, "aaa white");
}

#[tokio::test]
async fn album_variants_keep_separate_metadata_and_reconcile_safety() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(&media).unwrap();

    for (fname, title, album, year) in [
        ("01.flac.upnplay", "Still Loving You", "Love at First Sting", 1984),
        ("02.flac.upnplay", "Still Loving You", "Love at First Sting (2015)", 2015),
    ] {
        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: format!("src/{fname}.flac"),
            target_xxhash64: format!("h_{fname}"),
            title: title.into(),
            artist: "Scorpions".into(),
            album: album.into(),
            album_artist: Some("Scorpions".into()),
            year: Some(year),
            disc_number: Some(1),
            disc_subtitle: None,
            track_number: Some(9),
        };
        write_placeholder(&media.join(fname), &ph).unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("variants.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media,
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let anon = CurrentUser::anonymous(&cfg);
    let (app, db, shutdown) = test_app(cfg.clone()).await;
    scan_all_folders(&db, &cfg).await.unwrap();

    let albums = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(albums.len(), 2);
    let al_orig = albums.iter().find(|a| a.title == "Love at First Sting").unwrap().id;
    let al_remaster = albums
        .iter()
        .find(|a| a.title == "Love at First Sting (2015)")
        .unwrap()
        .id;

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // 1. Invalid format returns 400 Bad Request
    let bad_fmt = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al_orig}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"release_format":"8-Track"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_fmt.status(), StatusCode::BAD_REQUEST);

    // 2. Renaming al_remaster to "Love at First Sting" triggers 409 Conflict
    let conflict = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al_remaster}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    r#"{"title":"Love at First Sting","release_country":"Germany","label":"BMG","catalog_number":"538159282","release_format":"CD"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);

    // 3. Retry with keep_separate: true -> 200 OK, merged: false, both albums remain distinct
    let keep = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al_remaster}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    r#"{"title":"Love at First Sting","release_country":"Germany","label":"BMG","catalog_number":"538159282","release_format":"CD","keep_separate":true}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(keep.status(), StatusCode::OK);
    let keep_body = axum::body::to_bytes(keep.into_body(), usize::MAX).await.unwrap();
    let keep_json: serde_json::Value = serde_json::from_slice(&keep_body).unwrap();
    assert_eq!(keep_json["merged"], false);
    assert_eq!(keep_json["id"], al_remaster);

    // 4. Editing variant fields on al_orig (without changing artist/title) does NOT trigger 409
    let edit_orig = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al_orig}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    r#"{"release_country":"West Germany","label":"Harvest","catalog_number":"CDP 7 46025 2","release_format":"CD"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(edit_orig.status(), StatusCode::OK);

    // 5. Reconcile duplicate albums does NOT auto-merge the two variants
    let merged = upnplay::db::merge::reconcile_duplicate_albums(&db).await.unwrap();
    assert_eq!(merged, 0);

    let after = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(after.len(), 2);
    let a1 = after.iter().find(|a| a.id == al_orig).unwrap();
    let a2 = after.iter().find(|a| a.id == al_remaster).unwrap();
    assert_eq!(a1.release_country.as_deref(), Some("West Germany"));
    assert_eq!(a1.label.as_deref(), Some("Harvest"));
    assert_eq!(a1.catalog_number.as_deref(), Some("CDP 7 46025 2"));
    assert_eq!(a1.release_format.as_deref(), Some("CD"));
    assert!(a1.is_variant);
    assert_eq!(a2.release_country.as_deref(), Some("Germany"));
    assert_eq!(a2.label.as_deref(), Some("BMG"));
    assert_eq!(a2.catalog_number.as_deref(), Some("538159282"));
    assert_eq!(a2.release_format.as_deref(), Some("CD"));
    assert!(a2.is_variant);

    // 6. Clearing variant fields and year works
    let clear_req = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/albums/{al_remaster}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    r#"{"clear_year":true,"release_country":"","label":"","catalog_number":"","release_format":""}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(clear_req.status(), StatusCode::OK);

    let cleared = upnplay::db::library::get_album_detail(&db, &anon, al_remaster)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cleared.album.year, None);
    assert_eq!(cleared.album.release_country, None);
    assert_eq!(cleared.album.label, None);
    assert_eq!(cleared.album.catalog_number, None);
    assert_eq!(cleared.album.release_format, None);

    shutdown.cancel();
}

#[tokio::test]
async fn delete_track_and_album_physically_removes_files_and_prunes_parents() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(&media).unwrap();

    let f1 = media.join("01.flac.upnplay");
    let f2 = media.join("02.flac.upnplay");
    let f3 = media.join("03.flac.upnplay");

    for (path, title, album) in [
        (&f1, "Track One", "Album A"),
        (&f2, "Track Two", "Album A"),
        (&f3, "Track Three", "Album B"),
    ] {
        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: format!("src/{title}.flac"),
            target_xxhash64: format!("h_{title}"),
            title: title.into(),
            artist: "Solo Artist".into(),
            album: album.into(),
            album_artist: Some("Solo Artist".into()),
            year: Some(1999),
            disc_number: Some(1),
            disc_subtitle: None,
            track_number: Some(1),
        };
        write_placeholder(path, &ph).unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("delete_test.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media,
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let anon = CurrentUser::anonymous(&cfg);
    let (app, db, shutdown) = test_app(cfg.clone()).await;
    scan_all_folders(&db, &cfg).await.unwrap();

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let tracks = upnplay::db::library::list_tracks(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    let t1 = tracks.iter().find(|t| t.title == "Track One").unwrap().id;
    let t3 = tracks.iter().find(|t| t.title == "Track Three").unwrap().id;
    let albums = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    let album_a = albums.iter().find(|a| a.title == "Album A").unwrap().id;

    // 1. Wrong confirmation name -> 400 Bad Request, file still exists
    let bad = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/tracks/{t1}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Wrong Name"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert!(f1.exists());

    // 2. Delete Track One -> file deleted, Album A still has Track Two
    let del_t1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/tracks/{t1}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Track One"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_t1.status(), StatusCode::OK);
    let body1: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(del_t1.into_body(), usize::MAX).await.unwrap(),
    )
    .unwrap();
    assert_eq!(body1["deleted_tracks"], 1);
    assert_eq!(body1["deleted_albums"], 0);
    assert_eq!(body1["deleted_artists"], 0);
    assert!(!f1.exists());
    assert!(f2.exists());

    // 3. Delete Track Three (sole track of Album B) -> file & Album B pruned, Solo Artist remains
    let del_t3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/tracks/{t3}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Track Three"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_t3.status(), StatusCode::OK);
    let body3: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(del_t3.into_body(), usize::MAX).await.unwrap(),
    )
    .unwrap();
    assert_eq!(body3["deleted_tracks"], 1);
    assert_eq!(body3["deleted_albums"], 1);
    assert_eq!(body3["deleted_artists"], 0);
    assert!(!f3.exists());

    // 4. Delete Album A -> Track Two file deleted, Album A and Solo Artist both pruned
    let del_album = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/albums/{album_a}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Album A"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_album.status(), StatusCode::OK);
    let body_al: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(del_album.into_body(), usize::MAX).await.unwrap(),
    )
    .unwrap();
    assert_eq!(body_al["deleted_tracks"], 1);
    assert_eq!(body_al["deleted_albums"], 1);
    assert_eq!(body_al["deleted_artists"], 1);
    assert!(!f2.exists());

    let rem_albums: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM albums")
        .fetch_one(&db.read)
        .await
        .unwrap();
    let rem_artists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM artists")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(rem_albums, 0);
    assert_eq!(rem_artists, 0);

    shutdown.cancel();
}

#[tokio::test]
async fn track_additional_artists_discography_search_merge_and_delete() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(&media).unwrap();

    let f1 = media.join("private_emotion.flac.upnplay");
    write_placeholder(
        &f1,
        &PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: "src/private_emotion.flac".into(),
            target_xxhash64: "h_pe".into(),
            title: "Private Emotion".into(),
            artist: "Ricky Martin".into(),
            album: "Sound Loaded".into(),
            album_artist: Some("Ricky Martin".into()),
            year: Some(2000),
            disc_number: Some(1),
            disc_subtitle: None,
            track_number: Some(3),
        },
    )
    .unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("multi_artist.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media,
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let anon = CurrentUser::anonymous(&cfg);
    let (app, db, shutdown) = test_app(cfg.clone()).await;
    scan_all_folders(&db, &cfg).await.unwrap();

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let tracks = upnplay::db::library::list_tracks(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(tracks.len(), 1);
    let tid = tracks[0].id;
    let album_id = tracks[0].album_id.unwrap();

    // 1. Add Meja (and duplicate Ricky Martin which should be ignored) as additional artists
    let edit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/admin/tracks/{tid}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    r#"{"additional_artists":["Meja","Ricky Martin","meja"]}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(edit_resp.status(), StatusCode::NO_CONTENT);

    // 2. Meja appears in list_artists with 0 albums and 1 track
    let artists = upnplay::db::library::list_artists(&db, &anon, Some("name"), Some("asc"))
        .await
        .unwrap();
    let meja = artists.iter().find(|a| a.name == "Meja").expect("Meja should appear in artists");
    assert_eq!(meja.album_count, 0);
    assert_eq!(meja.track_count, 1);

    // 3. Meja's artist detail has NO albums, but shows Private Emotion in top_tracks & all_tracks
    let meja_detail = upnplay::db::library::get_artist_detail(&db, &anon, meja.id)
        .await
        .unwrap()
        .unwrap();
    assert!(meja_detail.albums.is_empty());
    assert_eq!(meja_detail.top_tracks.len(), 1);
    assert_eq!(meja_detail.top_tracks[0].title, "Private Emotion");
    assert_eq!(meja_detail.top_tracks[0].album_title, "Sound Loaded");
    assert_eq!(meja_detail.top_tracks[0].additional_artists.len(), 1);
    assert_eq!(meja_detail.top_tracks[0].additional_artists[0].name, "Meja");

    let meja_all = upnplay::db::library::list_artist_tracks(&db, &anon, meja.id, None, None)
        .await
        .unwrap();
    assert_eq!(meja_all.len(), 1);
    assert_eq!(meja_all[0].id, tid);

    // 4. Album detail still has 1 album with hydrated additional_artists
    let al_detail = upnplay::db::library::get_album_detail(&db, &anon, album_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(al_detail.tracks.len(), 1);
    assert_eq!(al_detail.tracks[0].additional_artists.len(), 1);
    assert_eq!(al_detail.tracks[0].additional_artists[0].name, "Meja");

    // 5. Search for "Meja" finds artist Meja directly; cross-field "Meja Private" finds Private Emotion
    let search = upnplay::db::library::search_library(&db, &anon, "Meja", false)
        .await
        .unwrap();
    assert!(search.artists.iter().any(|a| a.name == "Meja"));
    let cross_search = upnplay::db::library::search_library(&db, &anon, "Meja Private", false)
        .await
        .unwrap();
    assert!(cross_search.tracks.iter().any(|t| t.id == tid));

    // 6. Deleting Private Emotion prunes album + both Ricky Martin and Meja
    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/tracks/{tid}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Private Emotion"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::OK);
    let del_body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(del_resp.into_body(), usize::MAX).await.unwrap(),
    )
    .unwrap();
    assert_eq!(del_body["deleted_tracks"], 1);
    assert_eq!(del_body["deleted_albums"], 1);
    assert_eq!(del_body["deleted_artists"], 2);

    shutdown.cancel();
}

#[tokio::test]
async fn apply_album_track_updates_modifies_only_target_album_tracks() {
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(&media).unwrap();

    for (fname, title, album) in [
        ("01.flac.upnplay", "stil lovin you", "Love at First Sting"),
        ("02.flac.upnplay", "other song", "Other Album"),
    ] {
        write_placeholder(
            &media.join(fname),
            &PlaceholderFile {
                version: 1,
                target_media_folder_id: "main".into(),
                target_relative_path: format!("src/{fname}.flac"),
                target_xxhash64: format!("h_{fname}"),
                title: title.into(),
                artist: "Scorpions".into(),
                album: album.into(),
                album_artist: Some("Scorpions".into()),
                year: Some(1984),
                disc_number: None,
                disc_subtitle: None,
                track_number: None,
            },
        )
        .unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("plugin_apply.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media,
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let anon = CurrentUser::anonymous(&cfg);
    let (app, db, shutdown) = test_app(cfg.clone()).await;
    scan_all_folders(&db, &cfg).await.unwrap();

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let tracks = upnplay::db::library::list_tracks(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    let t1 = tracks.iter().find(|t| t.title == "stil lovin you").unwrap();
    let t2 = tracks.iter().find(|t| t.title == "other song").unwrap();
    let al1 = t1.album_id.unwrap();

    let payload = serde_json::json!({
        "updates": [
            {
                "track_id": t1.id,
                "title": "Still Loving You",
                "disc_number": 2,
                "track_number": 9,
                "disc_subtitle": "Bonus Disc"
            },
            {
                "track_id": t2.id,
                "title": "Should Not Change",
                "disc_number": 3,
                "track_number": 1
            }
        ]
    });

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/albums/{al1}/apply-track-updates"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
    )
    .unwrap();
    assert_eq!(body["updated"], 1);

    let after = upnplay::db::library::list_tracks(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    let u1 = after.iter().find(|t| t.id == t1.id).unwrap();
    let u2 = after.iter().find(|t| t.id == t2.id).unwrap();
    assert_eq!(u1.title, "Still Loving You");
    assert_eq!(u1.disc_number, Some(2));
    assert_eq!(u1.track_number, Some(9));
    assert_eq!(u1.disc_subtitle.as_deref(), Some("Bonus Disc"));
    assert_eq!(u2.title, "other song");
    assert_eq!(u2.disc_number, None);

    shutdown.cancel();
}

#[tokio::test]
async fn prune_track_twins_enforces_safety_and_promotes_placeholder() {
    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media");
    std::fs::create_dir_all(media_dir.join("a")).unwrap();
    std::fs::create_dir_all(media_dir.join("b")).unwrap();

    // Create a physical file and a .upnplay placeholder pointing to it, plus a unique file
    let phys_path = media_dir.join("a/song.mp3");
    let link_path = media_dir.join("b/song.mp3.upnplay");
    let unique_path = media_dir.join("a/unique.mp3");
    std::fs::write(&phys_path, b"AUDIO-BYTES").unwrap();
    std::fs::write(&link_path, b"{}").unwrap();
    std::fs::write(&unique_path, b"UNIQUE-BYTES").unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("db.sqlite");
    cfg.paths.art_cache_dir = dir.path().join("art");
    cfg.paths.trash_dir = dir.path().join("trash");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media_dir.clone(),
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "changeme".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let (app, db, shutdown) = test_app(cfg).await;

    let ar_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name, sort_name) VALUES ('Band', 'band', 'Band') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title, sort_name) VALUES (?, 'Alb', 'alb', 'Alb') RETURNING id",
    )
    .bind(ar_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mf_phys: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, codec, duration_ms)
         VALUES ('main', 'a/song.mp3', 0, 11, 'mp3', 180000) RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let mf_link: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, target_file_id, target_media_folder_id, target_relative_path, size_bytes, codec, duration_ms)
         VALUES ('main', 'b/song.mp3.upnplay', 1, ?, 'main', 'a/song.mp3', 2, 'mp3', 180000) RETURNING id",
    )
    .bind(mf_phys)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let mf_uniq: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, codec, duration_ms)
         VALUES ('main', 'a/unique.mp3', 0, 12, 'mp3', 120000) RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();

    let t_phys: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album, stream_count)
         VALUES (?, ?, ?, 'Song', 'Band', 'Alb', 7) RETURNING id",
    )
    .bind(mf_phys)
    .bind(ar_id)
    .bind(al_id)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let t_link: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album, stream_count)
         VALUES (?, ?, ?, 'Song', 'Band', 'Alb', 3) RETURNING id",
    )
    .bind(mf_link)
    .bind(ar_id)
    .bind(al_id)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let t_uniq: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
         VALUES (?, ?, ?, 'Unique', 'Band', 'Alb') RETURNING id",
    )
    .bind(mf_uniq)
    .bind(ar_id)
    .bind(al_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let login_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"changeme"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login_resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // 1. Preview groups t_phys + t_link and skips t_uniq
    let prev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/tracks/twins/preview")
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "track_ids": [t_phys, t_link, t_uniq] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prev_resp.status(), StatusCode::OK);
    let prev_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(prev_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(prev_json["groups"].as_array().unwrap().len(), 1);
    assert_eq!(prev_json["groups"][0]["members"].as_array().unwrap().len(), 2);
    assert_eq!(prev_json["skipped_unique_count"], 1);

    // 2. Trying to prune BOTH twins (leaving 0 refs) MUST fail with 400 Bad Request
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/tracks/twins/prune")
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "delete_track_ids": [t_phys, t_link] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
    assert!(phys_path.exists());

    // 3. Pruning t_phys while keeping t_link promotes t_link to physical file & transfers stream_count
    let ok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/tracks/twins/prune")
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "delete_track_ids": [t_phys] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    assert!(!phys_path.exists());
    assert!(!link_path.exists());
    let promoted_path = media_dir.join("b/song.mp3");
    assert!(promoted_path.exists());
    assert_eq!(std::fs::read(&promoted_path).unwrap(), b"AUDIO-BYTES");

    let (is_ph, streams): (i64, i64) = sqlx::query_as(
        "SELECT mf.is_placeholder, t.stream_count FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id WHERE t.id = ?",
    )
    .bind(t_link)
    .fetch_one(&db.read)
    .await
    .unwrap();
    assert_eq!(is_ph, 0);
    assert_eq!(streams, 10);

    shutdown.cancel();
}

#[tokio::test]
async fn prune_duplicate_respects_temporary_exclusions() {
    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media");
    std::fs::create_dir_all(&media_dir).unwrap();

    let f1 = media_dir.join("a1.mp3");
    let f2 = media_dir.join("a2.mp3");
    let f3 = media_dir.join("b1.mp3");
    std::fs::write(&f1, b"STUDIO-BEST").unwrap();
    std::fs::write(&f2, b"STUDIO-COPY").unwrap();
    std::fs::write(&f3, b"ACOUSTIC-VER").unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("db.sqlite");
    cfg.paths.art_cache_dir = dir.path().join("art");
    cfg.paths.trash_dir = dir.path().join("trash");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media_dir.clone(),
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "changeme".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let (app, db, shutdown) = test_app(cfg).await;

    let ar_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name, sort_name) VALUES ('Band', 'band', 'Band') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title, sort_name) VALUES (?, 'Alb', 'alb', 'Alb') RETURNING id",
    )
    .bind(ar_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mut tids = Vec::new();
    for (rel, sz) in [("a1.mp3", 11i64), ("a2.mp3", 11i64), ("b1.mp3", 12i64)] {
        let mf_id: i64 = sqlx::query_scalar(
            "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, codec, duration_ms)
             VALUES ('main', ?, 0, ?, 'mp3', 180000) RETURNING id",
        )
        .bind(rel)
        .bind(sz)
        .fetch_one(&db.write)
        .await
        .unwrap();
        let t_id: i64 = sqlx::query_scalar(
            "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
             VALUES (?, ?, ?, 'Song', 'Band', 'Alb') RETURNING id",
        )
        .bind(mf_id)
        .bind(ar_id)
        .bind(al_id)
        .fetch_one(&db.write)
        .await
        .unwrap();
        tids.push(t_id);
    }

    let gid: i64 = sqlx::query_scalar(
        "INSERT INTO duplicate_groups (status, winner_track_id, similarity_score) VALUES ('weak', ?, 1.0) RETURNING id",
    )
    .bind(tids[0])
    .fetch_one(&db.write)
    .await
    .unwrap();
    for &tid in &tids {
        sqlx::query("INSERT INTO duplicate_members (group_id, track_id) VALUES (?, ?)")
            .bind(gid)
            .bind(tid)
            .execute(&db.write)
            .await
            .unwrap();
    }

    let login_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"changeme"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login_resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // Keep tids[0], exclude tids[2] temporarily -> only tids[1] should be pruned
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/duplicates/{gid}/prune"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({
                        "winner_track_id": tids[0],
                        "exclude_track_ids": [tids[2]]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    // f1 (kept) and f3 (excluded) remain untouched physical files; f2 became a .upnplay link
    assert!(f1.exists());
    assert!(!f2.exists());
    assert!(media_dir.join("a2.mp3.upnplay").exists());
    assert!(f3.exists());
    assert!(!media_dir.join("b1.mp3.upnplay").exists());

    // Zero permanent records written to duplicate_ignores
    let ignore_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM duplicate_ignores")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(ignore_count, 0);

    // Group remains active ('weak') because 2 physical tracks (winner + excluded) remain
    let status: String = sqlx::query_scalar("SELECT status FROM duplicate_groups WHERE id = ?")
        .bind(gid)
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(status, "weak");

    shutdown.cancel();
}

#[tokio::test]
async fn placeholder_hard_link_semantics_on_prune_and_delete() {
    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media");
    let trash_dir = dir.path().join("trash");
    std::fs::create_dir_all(media_dir.join("AlbumA")).unwrap();
    std::fs::create_dir_all(media_dir.join("AlbumB")).unwrap();
    std::fs::create_dir_all(media_dir.join("AlbumC")).unwrap();
    std::fs::create_dir_all(trash_dir.join("main/AlbumB")).unwrap();
    std::fs::create_dir_all(trash_dir.join("main/AlbumC")).unwrap();

    let payload = b"REAL-AUDIO-PAYLOAD-HARDLINK-TEST";
    let phys_a = media_dir.join("AlbumA/01 - Song.flac");
    std::fs::write(&phys_a, payload).unwrap();

    let link_b = media_dir.join("AlbumB/01 - Song.flac.upnplay");
    let link_c = media_dir.join("AlbumC/01 - Song.flac.upnplay");
    for (path, album) in [(&link_b, "Album B"), (&link_c, "Album C")] {
        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: "AlbumA/01 - Song.flac".into(),
            target_xxhash64: "deadbeef".into(),
            title: "Shared Song".into(),
            artist: "Test Artist".into(),
            album: album.into(),
            album_artist: Some("Test Artist".into()),
            year: Some(2020),
            disc_number: Some(1),
            disc_subtitle: None,
            track_number: Some(1),
        };
        write_placeholder(path, &ph).unwrap();
    }

    // Seed trashed entries (as created by deduplication pruning) for both placeholder tracks
    let trash_b = trash_dir.join("main/AlbumB/01 - Song.flac");
    let trash_c = trash_dir.join("main/AlbumC/01 - Song.flac");
    let trash_c_extra = trash_dir.join("main/AlbumC/01 - Song.flac.12345");
    std::fs::write(&trash_b, b"trashed-b").unwrap();
    std::fs::write(&trash_c, b"trashed-c").unwrap();
    std::fs::write(&trash_c_extra, b"trashed-c-2").unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("hardlink.sqlite");
    cfg.paths.trash_dir = trash_dir.clone();
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media_dir.clone(),
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let (app, db, shutdown) = test_app(cfg).await;

    let ar_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name) VALUES ('Test Artist', 'test artist') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title) VALUES (?, 'Shared Album', 'shared album') RETURNING id",
    )
    .bind(ar_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mf_a: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, xxhash64, codec, duration_ms)
         VALUES ('main', 'AlbumA/01 - Song.flac', 0, ?, 'deadbeef', 'flac', 180000) RETURNING id",
    )
    .bind(payload.len() as i64)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let mf_b: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, target_file_id, target_media_folder_id, target_relative_path, size_bytes, codec, duration_ms)
         VALUES ('main', 'AlbumB/01 - Song.flac.upnplay', 1, ?, 'main', 'AlbumA/01 - Song.flac', 0, 'flac', 180000) RETURNING id",
    )
    .bind(mf_a)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let mf_c: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, target_file_id, target_media_folder_id, target_relative_path, size_bytes, codec, duration_ms)
         VALUES ('main', 'AlbumC/01 - Song.flac.upnplay', 1, ?, 'main', 'AlbumA/01 - Song.flac', 0, 'flac', 180000) RETURNING id",
    )
    .bind(mf_a)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mut tids = Vec::new();
    for mf_id in [mf_a, mf_b, mf_c] {
        let tid: i64 = sqlx::query_scalar(
            "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
             VALUES (?, ?, ?, 'Shared Song', 'Test Artist', 'Shared Album') RETURNING id",
        )
        .bind(mf_id)
        .bind(ar_id)
        .bind(al_id)
        .fetch_one(&db.write)
        .await
        .unwrap();
        tids.push(tid);
    }
    let (t_a, t_b, t_c) = (tids[0], tids[1], tids[2]);

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // 1. Prune the physical track (t_a) while keeping both links (t_b, t_c):
    //    t_b is promoted to own the physical file; t_c is repointed (DB + .upnplay file) to t_b.
    let prune_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/tracks/twins/prune")
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "delete_track_ids": [t_a] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prune_resp.status(), StatusCode::OK);

    let phys_b = media_dir.join("AlbumB/01 - Song.flac");
    assert!(!phys_a.exists(), "original physical path should be moved");
    assert!(phys_b.exists(), "promoted track B should own the physical file");
    assert_eq!(std::fs::read(&phys_b).unwrap(), payload);
    assert!(!link_b.exists(), "promoted track B .upnplay should be removed");
    assert!(!trash_b.exists(), "promoted track B trashed entry should be cleaned up");

    let (b_is_ph, b_dangling): (i64, i64) = sqlx::query_as(
        "SELECT is_placeholder, dangling FROM media_files WHERE id = ?",
    )
    .bind(mf_b)
    .fetch_one(&db.read)
    .await
    .unwrap();
    assert_eq!((b_is_ph, b_dangling), (0, 0));

    let (c_is_ph, c_dangling, c_target, c_target_rel): (i64, i64, Option<i64>, Option<String>) =
        sqlx::query_as(
            "SELECT is_placeholder, dangling, target_file_id, target_relative_path FROM media_files WHERE id = ?",
        )
        .bind(mf_c)
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(c_is_ph, 1);
    assert_eq!(c_dangling, 0);
    assert_eq!(c_target, Some(mf_b));
    assert_eq!(c_target_rel.as_deref(), Some("AlbumB/01 - Song.flac"));

    let ph_c_disk = upnplay::scanner::placeholder::read_placeholder(&link_c).unwrap();
    assert_eq!(ph_c_disk.target_relative_path, "AlbumB/01 - Song.flac");

    // 2. Delete the now-physical track (t_b) via DELETE /api/admin/tracks/{id}:
    //    Hard-link semantics: t_c still references the audio, so t_c is promoted to own it!
    let del_b = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/tracks/{t_b}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Shared Song"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_b.status(), StatusCode::OK);

    let phys_c = media_dir.join("AlbumC/01 - Song.flac");
    assert!(!phys_b.exists(), "deleted track B physical file should be moved to C");
    assert!(phys_c.exists(), "surviving link C should be promoted to own the physical file");
    assert_eq!(std::fs::read(&phys_c).unwrap(), payload);
    assert!(!link_c.exists(), "promoted track C .upnplay should be removed");
    assert!(!trash_c.exists(), "promoted track C trashed entry should be removed");
    assert!(!trash_c_extra.exists(), "all trashed variants for C should be removed");

    let (c_is_ph2, c_dangling2, c_target2): (i64, i64, Option<i64>) = sqlx::query_as(
        "SELECT is_placeholder, dangling, target_file_id FROM media_files WHERE id = ?",
    )
    .bind(mf_c)
    .fetch_one(&db.read)
    .await
    .unwrap();
    assert_eq!((c_is_ph2, c_dangling2, c_target2), (0, 0, None));

    // 3. Delete the final remaining track (t_c):
    //    Now that zero references remain, the physical file, links, trashed entries, and DB rows are all gone.
    let del_c = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/admin/tracks/{t_c}"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(r#"{"confirm_name":"Shared Song"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_c.status(), StatusCode::OK);

    assert!(!phys_a.exists());
    assert!(!phys_b.exists());
    assert!(!phys_c.exists());
    assert!(!link_b.exists());
    assert!(!link_c.exists());
    assert!(!trash_b.exists());
    assert!(!trash_c.exists());
    assert!(!trash_c_extra.exists());

    let remaining_tracks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tracks")
        .fetch_one(&db.read)
        .await
        .unwrap();
    let remaining_files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_files")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(remaining_tracks, 0);
    assert_eq!(remaining_files, 0);

    shutdown.cancel();
}

#[tokio::test]
async fn merge_compilation_albums_and_preserve_across_rescan() {
    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media/PulpFiction");
    std::fs::create_dir_all(&media_dir).unwrap();

    // 3 soundtrack tracks with different artists, no Album Artist tag, sharing the same album title
    for (fname, title, artist, track_no) in [
        ("01.flac.upnplay", "Misirlou", "Dick Dale", 1),
        ("02.flac.upnplay", "You Never Can Tell", "Chuck Berry", 2),
        ("03.flac.upnplay", "Girl, You'll Be a Woman Soon", "Urge Overkill", 3),
    ] {
        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: format!("src/{fname}"),
            target_xxhash64: format!("h_{track_no}"),
            title: title.into(),
            artist: artist.into(),
            album: "Pulp Fiction".into(),
            album_artist: None,
            year: Some(1994),
            disc_number: Some(1),
            disc_subtitle: None,
            track_number: Some(track_no),
        };
        write_placeholder(&media_dir.join(fname), &ph).unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("compilation.sqlite");
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: dir.path().join("media"),
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let anon = CurrentUser::anonymous(&cfg);
    let (app, db, shutdown) = test_app(cfg.clone()).await;
    scan_all_folders(&db, &cfg).await.unwrap();

    // Initially split into 3 separate 1-track albums sharing the same title
    let initial_albums = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(initial_albums.len(), 3);
    assert!(initial_albums.iter().all(|a| a.track_count == 1));

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let target_id = initial_albums[0].id;
    let source_ids: Vec<i64> = initial_albums[1..].iter().map(|a| a.id).collect();

    // 1. GET merge-candidates returns all 3 albums sharing "Pulp Fiction"
    let cand_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/admin/albums/{target_id}/merge-candidates"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cand_resp.status(), StatusCode::OK);
    let cand_bytes = axum::body::to_bytes(cand_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let cand_json: serde_json::Value = serde_json::from_slice(&cand_bytes).unwrap();
    assert_eq!(cand_json.as_array().unwrap().len(), 3);
    assert_eq!(cand_json[0]["id"].as_i64(), Some(target_id));

    // 2. POST /api/admin/albums/merge merges all 3 into one compilation album
    let merge_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/albums/merge")
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({
                        "target_album_id": target_id,
                        "source_album_ids": source_ids,
                        "mark_as_compilation": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(merge_resp.status(), StatusCode::OK);

    let after_albums = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(after_albums.len(), 1);
    assert_eq!(after_albums[0].id, target_id);
    assert_eq!(after_albums[0].track_count, 3);
    assert!(after_albums[0].is_compilation);
    assert_eq!(after_albums[0].artist_id, None);
    assert_eq!(after_albums[0].artist_name, "Various Artists");

    // Each track retains its own individual artist
    let detail = upnplay::db::library::get_album_detail(&db, &anon, target_id)
        .await
        .unwrap()
        .unwrap();
    let track_artists: std::collections::HashSet<&str> =
        detail.tracks.iter().map(|t| t.artist_name.as_str()).collect();
    assert!(track_artists.contains("Dick Dale"));
    assert!(track_artists.contains("Chuck Berry"));
    assert!(track_artists.contains("Urge Overkill"));

    // 3. Re-scanning the library preserves the merged compilation album (does NOT re-split!)
    scan_all_folders(&db, &cfg).await.unwrap();
    let rescan_albums = upnplay::db::library::list_albums(&db, &anon, Some("title"), Some("asc"))
        .await
        .unwrap();
    assert_eq!(rescan_albums.len(), 1);
    assert_eq!(rescan_albums[0].track_count, 3);
    assert!(rescan_albums[0].is_compilation);
    assert_eq!(rescan_albums[0].artist_name, "Various Artists");

    shutdown.cancel();
}

#[tokio::test]
async fn pruning_file_duplicate_to_another_album_keeps_track_in_album_across_rescan() {
    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media");
    let trash_dir = dir.path().join("trash");
    std::fs::create_dir_all(media_dir.join("AlbumA")).unwrap();
    std::fs::create_dir_all(media_dir.join("AlbumB")).unwrap();

    let file_a = media_dir.join("AlbumA/01 - Track.mp3");
    let file_b = media_dir.join("AlbumB/01 - Track.flac");
    std::fs::write(&file_a, b"lossy-copy").unwrap();
    std::fs::write(&file_b, b"lossless-canonical").unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("dedup_keep_in_album.sqlite");
    cfg.paths.trash_dir = trash_dir;
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media_dir.clone(),
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let anon = CurrentUser::anonymous(&cfg);
    let (app, db, shutdown) = test_app(cfg.clone()).await;

    let ar_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name) VALUES ('Band X', 'band x') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    // Album A has an edited override title and is a compilation/variant; track's cached_album differs
    let album_a: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, override_title, normalized_title, is_compilation)
         VALUES (NULL, 'Raw Comp', 'Movie Soundtrack', 'movie soundtrack', 1) RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let album_b: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title)
         VALUES (?, 'Studio Album', 'studio album') RETURNING id",
    )
    .bind(ar_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mf_a: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, xxhash64, codec, duration_ms)
         VALUES ('main', 'AlbumA/01 - Track.mp3', 0, 10, 'hash_a', 'mp3', 200000) RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let mf_b: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, xxhash64, codec, duration_ms)
         VALUES ('main', 'AlbumB/01 - Track.flac', 0, 18, 'hash_b', 'flac', 200000) RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();

    let t_a: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
         VALUES (?, ?, ?, 'Hit Song', 'Band X', 'Stale Tag Album') RETURNING id",
    )
    .bind(mf_a)
    .bind(ar_id)
    .bind(album_a)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let t_b: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
         VALUES (?, ?, ?, 'Hit Song', 'Band X', 'Studio Album') RETURNING id",
    )
    .bind(mf_b)
    .bind(ar_id)
    .bind(album_b)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let gid: i64 = sqlx::query_scalar(
        "INSERT INTO duplicate_groups (status, winner_track_id, similarity_score) VALUES ('weak', ?, 1.0) RETURNING id",
    )
    .bind(t_b)
    .fetch_one(&db.write)
    .await
    .unwrap();
    for tid in [t_a, t_b] {
        sqlx::query("INSERT INTO duplicate_members (group_id, track_id) VALUES (?, ?)")
            .bind(gid)
            .bind(tid)
            .execute(&db.write)
            .await
            .unwrap();
    }

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // Prune duplicate choosing t_b (in Album B, NOT in Album A) as the canonical file
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/duplicates/{gid}/prune"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "winner_track_id": t_b }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    // 1. Track t_a MUST remain in Album A as a linked placeholder
    let detail_before = upnplay::db::library::get_album_detail(&db, &anon, album_a)
        .await
        .unwrap()
        .expect("Album A must still exist");
    assert_eq!(detail_before.tracks.len(), 1);
    assert_eq!(detail_before.tracks[0].id, t_a);
    assert!(detail_before.tracks[0].is_placeholder);
    assert!(!detail_before.tracks[0].dangling);

    // Written .upnplay file must reflect the true effective album title ("Movie Soundtrack")
    let ph_path = media_dir.join("AlbumA/01 - Track.mp3.upnplay");
    let ph = upnplay::scanner::placeholder::read_placeholder(&ph_path).unwrap();
    assert_eq!(ph.album, "Movie Soundtrack");
    assert_eq!(ph.target_relative_path, "AlbumB/01 - Track.flac");

    // 2. Simulate inotify/rescan running scan_placeholder_file on the newly created .upnplay
    upnplay::scanner::scan_placeholder_file(
        &db,
        "main",
        "AlbumA/01 - Track.mp3.upnplay",
        &ph_path,
    )
    .await
    .unwrap();

    let detail_after = upnplay::db::library::get_album_detail(&db, &anon, album_a)
        .await
        .unwrap()
        .expect("Album A must still exist after rescan");
    assert_eq!(
        detail_after.tracks.len(),
        1,
        "track must NOT disappear from Album A after rescan"
    );
    assert_eq!(detail_after.tracks[0].id, t_a);
    assert!(detail_after.tracks[0].is_placeholder);
    assert!(!detail_after.tracks[0].dangling);

    shutdown.cancel();
}

#[tokio::test]
async fn duplicate_trash_stream_and_restore_preserves_high_quality_copy() {
    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media");
    let trash_dir = dir.path().join("trash");
    std::fs::create_dir_all(&media_dir).unwrap();

    let low_bytes = b"LOW-QUALITY-MP3-BYTES";
    let high_bytes = b"HIGH-QUALITY-FLAC-BYTES-LOSSLESS";
    let low_path = media_dir.join("low.mp3");
    let high_path = media_dir.join("high.flac");
    std::fs::write(&low_path, low_bytes).unwrap();
    std::fs::write(&high_path, high_bytes).unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("trash_restore.sqlite");
    cfg.paths.trash_dir = trash_dir;
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media_dir.clone(),
    }];
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "secret".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let (app, db, shutdown) = test_app(cfg).await;

    let ar_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name) VALUES ('Artist Q', 'artist q') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title) VALUES (?, 'Album Q', 'album q') RETURNING id",
    )
    .bind(ar_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mf_low: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, xxhash64, codec, bitrate_kbps, duration_ms)
         VALUES ('main', 'low.mp3', 0, ?, 'h_low', 'mp3', 128, 180000) RETURNING id",
    )
    .bind(low_bytes.len() as i64)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let mf_high: i64 = sqlx::query_scalar(
        "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, xxhash64, codec, sample_rate, bit_depth, duration_ms)
         VALUES ('main', 'high.flac', 0, ?, 'h_high', 'flac', 44100, 16, 180000) RETURNING id",
    )
    .bind(high_bytes.len() as i64)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let t_low: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
         VALUES (?, ?, ?, 'Song Q', 'Artist Q', 'Album Q') RETURNING id",
    )
    .bind(mf_low)
    .bind(ar_id)
    .bind(al_id)
    .fetch_one(&db.write)
    .await
    .unwrap();
    let t_high: i64 = sqlx::query_scalar(
        "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
         VALUES (?, ?, ?, 'Song Q', 'Artist Q', 'Album Q') RETURNING id",
    )
    .bind(mf_high)
    .bind(ar_id)
    .bind(al_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let gid: i64 = sqlx::query_scalar(
        "INSERT INTO duplicate_groups (status, winner_track_id, similarity_score) VALUES ('weak', ?, 1.0) RETURNING id",
    )
    .bind(t_high)
    .fetch_one(&db.write)
    .await
    .unwrap();
    for tid in [t_low, t_high] {
        sqlx::query("INSERT INTO duplicate_members (group_id, track_id) VALUES (?, ?)")
            .bind(gid)
            .bind(tid)
            .execute(&db.write)
            .await
            .unwrap();
    }

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"secret"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("upnplay_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // 1. Accidentally pick low.mp3 as canonical -> high.flac moves to Trash
    let prune_wrong = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/duplicates/{gid}/prune"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "winner_track_id": t_low }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prune_wrong.status(), StatusCode::NO_CONTENT);
    assert!(!high_path.exists());
    assert!(media_dir.join("high.flac.upnplay").exists());

    // Simulate scan_placeholder_file overwriting placeholder codec with target's 'mp3'
    sqlx::query("UPDATE media_files SET codec = 'mp3' WHERE id = ?")
        .bind(mf_high)
        .execute(&db.write)
        .await
        .unwrap();

    // Duplicates view must still report the trashed original's own format ('flac'), not 'mp3'
    let dup_view_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/admin/tracks/{t_high}/duplicates"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_view_resp.status(), StatusCode::OK);
    let dup_view_bytes = axum::body::to_bytes(dup_view_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let dup_groups: serde_json::Value = serde_json::from_slice(&dup_view_bytes).unwrap();
    let high_member = dup_groups[0]["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["track_id"].as_i64() == Some(t_high))
        .unwrap();
    assert_eq!(high_member["codec"].as_str(), Some("flac"));
    assert_eq!(high_member["trash_exists"].as_bool(), Some(true));

    // 2. Previewing trashed high.flac via /api/admin/tracks/{t_high}/trash-stream returns HIGH-QUALITY bytes,
    //    while normal /stream/{t_high} returns canonical LOW-QUALITY bytes.
    let trash_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/admin/tracks/{t_high}/trash-stream"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trash_resp.status(), StatusCode::OK);
    let trash_body = axum::body::to_bytes(trash_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(trash_body.as_ref(), high_bytes);

    let live_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/stream/{t_high}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(live_resp.status(), StatusCode::OK);
    let live_body = axum::body::to_bytes(live_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(live_body.as_ref(), low_bytes);

    // 3. Restore high.flac from Trash -> original high.flac bytes & codec='flac' restored, group re-opened ('weak')
    let restore_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/duplicates/{gid}/members/{t_high}/restore"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(restore_resp.status(), StatusCode::NO_CONTENT);
    assert!(high_path.exists());
    assert_eq!(std::fs::read(&high_path).unwrap(), high_bytes);

    let (restored_is_ph, restored_codec): (i64, String) =
        sqlx::query_as("SELECT is_placeholder, codec FROM media_files WHERE id = ?")
            .bind(mf_high)
            .fetch_one(&db.read)
            .await
            .unwrap();
    assert_eq!(restored_is_ph, 0);
    assert_eq!(restored_codec, "flac");

    let status_after_restore: String =
        sqlx::query_scalar("SELECT status FROM duplicate_groups WHERE id = ?")
            .bind(gid)
            .fetch_one(&db.read)
            .await
            .unwrap();
    assert_eq!(status_after_restore, "weak");

    // 4. Now correctly pick high.flac as canonical -> low.mp3 links to high.flac
    let prune_right = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/duplicates/{gid}/prune"))
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "winner_track_id": t_high }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prune_right.status(), StatusCode::NO_CONTENT);
    assert!(high_path.exists());
    assert_eq!(std::fs::read(&high_path).unwrap(), high_bytes);

    let final_stream = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/stream/{t_low}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(final_stream.status(), StatusCode::OK);
    let final_body = axum::body::to_bytes(final_stream.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(final_body.as_ref(), high_bytes);

    shutdown.cancel();
}

#[cfg(unix)]
#[tokio::test]
async fn audio_recognition_plugins_hide_unconfigured_and_stream_parallel_results() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let media_dir = dir.path().join("media");
    let plugins_dir = dir.path().join("plugins");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::create_dir_all(&plugins_dir).unwrap();

    let t1_path = media_dir.join("Track 1.mp3");
    let t2_path = media_dir.join("Track 2.mp3");
    std::fs::write(&t1_path, b"AUDIO-1").unwrap();
    std::fs::write(&t2_path, b"AUDIO-2").unwrap();

    // Plugin 1: requires api_key (unconfigured -> must be hidden from /api/admin/plugins)
    let keyed_plugin = plugins_dir.join("mock-keyed");
    std::fs::write(
        &keyed_plugin,
        r#"#!/bin/sh
if [ "$2" = "--info" ]; then
  echo '{"name":"mock_keyed","display_name":"Mock Keyed","version":"1.0.0","required_config":["api_key"],"capabilities":["track"],"provides":{"track":["title"]},"actions":{"track":[{"id":"recognize_track","label":"Identify","kind":"recognize_track"}]}}'
  exit 0
fi
echo '{"matched":false}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&keyed_plugin, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Plugin 2: no key required -> must be visible and receive resolved file_path
    let open_plugin = plugins_dir.join("mock-open");
    std::fs::write(
        &open_plugin,
        r#"#!/bin/sh
if [ "$2" = "--info" ]; then
  echo '{"name":"mock_open","display_name":"Mock Open","version":"1.0.0","required_config":[],"capabilities":["track"],"provides":{"track":["title","artist","album","year"]},"actions":{"track":[{"id":"recognize_track","label":"Identify","kind":"recognize_track"}]}}'
  exit 0
fi
INPUT=$(cat)
case "$INPUT" in
  *"Track 1.mp3"*)
    echo '{"matched":true,"title":"Группа крови","artist":"Кино","album":"Группа крови","year":1988,"confidence":0.97}'
    ;;
  *"Track 2.mp3"*)
    echo '{"matched":true,"title":"Кукушка","artist":"Кино","album":"Чёрный альбом","year":1990,"confidence":0.93}'
    ;;
  *)
    echo '{"matched":false}'
    ;;
esac
"#,
    )
    .unwrap();
    std::fs::set_permissions(&open_plugin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut cfg = AppConfig::default();
    cfg.paths.db_path = dir.path().join("db.sqlite");
    cfg.paths.art_cache_dir = dir.path().join("art");
    cfg.paths.trash_dir = dir.path().join("trash");
    cfg.paths.plugins_dir = plugins_dir.clone();
    cfg.paths.media_folders = vec![MediaFolderConfig {
        id: "main".into(),
        path: media_dir.clone(),
    }];
    cfg.plugins
        .insert("mock_keyed".into(), serde_json::json!({ "api_key": "" }));
    cfg.users.push(UserConfig {
        username: "admin".into(),
        password: "changeme".into(),
        role: UserRole::Admin,
        include_paths: Vec::new(),
        exclude_paths: Vec::new(),
        tabs: None,
    });

    let (app, db, shutdown) = test_app(cfg).await;

    let ar_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (cached_name, normalized_name, sort_name) VALUES ('Unknown', 'unknown', 'Unknown') RETURNING id",
    )
    .fetch_one(&db.write)
    .await
    .unwrap();
    let al_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title, sort_name) VALUES (?, ',,,', ',,,', ',,,') RETURNING id",
    )
    .bind(ar_id)
    .fetch_one(&db.write)
    .await
    .unwrap();

    let mut track_ids = Vec::new();
    for (idx, rel) in ["Track 1.mp3", "Track 2.mp3"].iter().enumerate() {
        let mf_id: i64 = sqlx::query_scalar(
            "INSERT INTO media_files (media_folder_id, relative_path, is_placeholder, size_bytes, codec, duration_ms)
             VALUES ('main', ?, 0, 7, 'mp3', 200000) RETURNING id",
        )
        .bind(*rel)
        .fetch_one(&db.write)
        .await
        .unwrap();
        let tid: i64 = sqlx::query_scalar(
            "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
             VALUES (?, ?, ?, ?, 'Unknown', ',,,') RETURNING id",
        )
        .bind(mf_id)
        .bind(ar_id)
        .bind(al_id)
        .bind(format!("Track {}", idx + 1))
        .fetch_one(&db.write)
        .await
        .unwrap();
        track_ids.push(tid);
    }

    // Unauthenticated request to recognize must be rejected
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/tracks/recognize")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "plugin_names": ["mock_open"], "track_ids": track_ids })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let login_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"username":"admin","password":"changeme"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login_resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // 1. /api/admin/plugins must expose mock_open and hide unconfigured mock_keyed
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/admin/plugins")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_body = axum::body::to_bytes(list_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let listed: Vec<serde_json::Value> = serde_json::from_slice(&list_body).unwrap();
    assert!(listed.iter().any(|p| p["name"] == "mock_open"));
    assert!(!listed.iter().any(|p| p["name"] == "mock_keyed"));

    // 2. Streaming recognition resolves real file_path and returns both tracks
    let rec_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/tracks/recognize")
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(
                    serde_json::json!({ "plugin_names": ["mock_open"], "track_ids": track_ids })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rec_resp.status(), StatusCode::OK);
    let rec_bytes = axum::body::to_bytes(rec_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let events: Vec<serde_json::Value> = String::from_utf8(rec_bytes.to_vec())
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    assert_eq!(events.first().unwrap()["type"], "start");
    assert_eq!(events.last().unwrap()["type"], "done");
    let results: Vec<&serde_json::Value> = events
        .iter()
        .filter(|e| e["type"] == "result")
        .collect();
    assert_eq!(results.len(), 2);
    assert!(results.iter().any(|r| {
        r["track_id"] == track_ids[0]
            && r["matched"] == true
            && r["title"] == "Группа крови"
            && r["artist"] == "Кино"
            && r["year"] == 1988
    }));
    assert!(results.iter().any(|r| {
        r["track_id"] == track_ids[1]
            && r["matched"] == true
            && r["title"] == "Кукушка"
            && r["album"] == "Чёрный альбом"
    }));

    shutdown.cancel();
}

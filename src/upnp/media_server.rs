use crate::api::{AppState, CurrentUser, require_feature};
use crate::config::ANONYMOUS_USERNAME;
use crate::db::library as db_lib;
use crate::scanner::codec::AudioFormat;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::body::Body;
use image::ImageFormat;
use std::io::Cursor;
use tracing::debug;

pub async fn device_xml(State(state): State<AppState>) -> Result<Response, StatusCode> {
    let cfg = state.config.load();
    require_feature(cfg.features.upnp_media_server)?;
    let friendly = xml_escape(&cfg.server.friendly_name);
    let udn = xml_escape(&state.udn);
    let icon_list = match cfg.server.icon_path.as_ref() {
        Some(p) if p.is_file() => r#"
    <iconList>
      <icon>
        <mimetype>image/png</mimetype>
        <width>48</width>
        <height>48</height>
        <depth>32</depth>
        <url>/upnp/icon/48.png</url>
      </icon>
      <icon>
        <mimetype>image/png</mimetype>
        <width>120</width>
        <height>120</height>
        <depth>32</depth>
        <url>/upnp/icon/120.png</url>
      </icon>
    </iconList>"#,
        _ => "",
    };

    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<root xmlns="urn:schemas-upnp-org:device-1-0" xmlns:dlna="urn:schemas-dlna-org:device-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType>
    <friendlyName>{friendly}</friendlyName>
    <manufacturer>UPnPlay</manufacturer>
    <modelName>UPnPlay Music Server</modelName>
    <modelNumber>0.1</modelNumber>
    <UDN>{udn}</UDN>
    <dlna:X_DLNADOC xmlns:dlna="urn:schemas-dlna-org:device-1-0">DMS-1.50</dlna:X_DLNADOC>{icon_list}
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType>
        <serviceId>urn:upnp-org:serviceId:ContentDirectory</serviceId>
        <SCPDURL>/upnp/ContentDirectory.xml</SCPDURL>
        <controlURL>/upnp/control/ContentDirectory</controlURL>
        <eventSubURL>/upnp/event/ContentDirectory</eventSubURL>
      </service>
      <service>
        <serviceType>urn:schemas-upnp-org:service:ConnectionManager:1</serviceType>
        <serviceId>urn:upnp-org:serviceId:ConnectionManager</serviceId>
        <SCPDURL>/upnp/ConnectionManager.xml</SCPDURL>
        <controlURL>/upnp/control/ConnectionManager</controlURL>
        <eventSubURL>/upnp/event/ConnectionManager</eventSubURL>
      </service>
      <service>
        <serviceType>urn:microsoft.com:service:X_MS_MediaReceiverRegistrar:1</serviceType>
        <serviceId>urn:microsoft.com:serviceId:X_MS_MediaReceiverRegistrar</serviceId>
        <SCPDURL>/upnp/MediaReceiverRegistrar.xml</SCPDURL>
        <controlURL>/upnp/control/MediaReceiverRegistrar</controlURL>
        <eventSubURL>/upnp/event/MediaReceiverRegistrar</eventSubURL>
      </service>
    </serviceList>
  </device>
</root>"#
    );

    Ok(xml_response(xml))
}

/// Renders the configured `server.icon_path` resized to a square PNG of `size`×`size`.
pub async fn render_server_icon(state: &AppState, size: u32) -> Result<Response, StatusCode> {
    let cfg = state.config.load();
    let Some(ref icon_path) = cfg.server.icon_path else {
        return Err(StatusCode::NOT_FOUND);
    };

    let raw = tokio::fs::read(icon_path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let img = image::load_from_memory(&raw).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let resized = img.resize_to_fill(size, size, image::imageops::FilterType::Lanczos3);
    let mut out = Cursor::new(Vec::new());
    resized
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut resp = Response::new(Body::from(out.into_inner()));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    Ok(resp)
}

/// Serves the configured `server.icon_path` resized to DLNA-standard square PNG (`48.png` or `120.png`).
pub async fn serve_icon(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, StatusCode> {
    let cfg = state.config.load();
    require_feature(cfg.features.upnp_media_server)?;
    let size: u32 = match file.as_str() {
        "48.png" => 48,
        "120.png" => 120,
        _ => return Err(StatusCode::NOT_FOUND),
    };
    render_server_icon(&state, size).await
}

pub async fn serve_favicon_png(State(state): State<AppState>) -> Result<Response, StatusCode> {
    render_server_icon(&state, 48).await
}

pub async fn serve_favicon_ico(State(state): State<AppState>) -> Result<Response, StatusCode> {
    render_server_icon(&state, 32).await
}

pub async fn serve_apple_touch_icon(State(state): State<AppState>) -> Result<Response, StatusCode> {
    render_server_icon(&state, 180).await
}

pub async fn content_directory_scpd(State(state): State<AppState>) -> Result<Response, StatusCode> {
    require_feature(state.config.load().features.upnp_media_server)?;
    Ok(xml_response(CONTENT_DIRECTORY_SCPD.to_string()))
}

pub async fn connection_manager_scpd(State(state): State<AppState>) -> Result<Response, StatusCode> {
    require_feature(state.config.load().features.upnp_media_server)?;
    Ok(xml_response(CONNECTION_MANAGER_SCPD.to_string()))
}

pub async fn media_receiver_scpd(State(state): State<AppState>) -> Result<Response, StatusCode> {
    require_feature(state.config.load().features.upnp_media_server)?;
    Ok(xml_response(MEDIA_RECEIVER_SCPD.to_string()))
}

pub async fn control_content_directory(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, StatusCode> {
    let cfg = state.config.load();
    require_feature(cfg.features.upnp_media_server)?;

    let action = headers
        .get("SOAPACTION")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:8080");
    let base_url = format!("http://{host}");

    if action.contains("GetSearchCapabilities") {
        let caps = if cfg.features.search {
            "dc:title,upnp:artist,upnp:album"
        } else {
            ""
        };
        return Ok(soap_envelope(
            "ContentDirectory",
            "GetSearchCapabilitiesResponse",
            &format!("<SearchCaps>{caps}</SearchCaps>"),
        ));
    }

    if action.contains("GetSortCapabilities") {
        return Ok(soap_envelope(
            "ContentDirectory",
            "GetSortCapabilitiesResponse",
            "<SortCaps>dc:title,upnp:artist,dc:date</SortCaps>",
        ));
    }

    if action.contains("GetSystemUpdateID") {
        return Ok(soap_envelope(
            "ContentDirectory",
            "GetSystemUpdateIDResponse",
            "<Id>1</Id>",
        ));
    }

    if action.contains("Search") {
        let query = extract_xml_tag(&body, "SearchCriteria").unwrap_or_default();
        let clean = extract_quoted_term(&query).unwrap_or(query);
        let anon = CurrentUser::anonymous(&cfg);
        let folder = cfg.search.build_folder();
        let res = db_lib::search_library_with_folder(&state.db, &anon, &clean, cfg.features.playlists, &folder)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let total = res.tracks.len();
        let didl = render_tracks_didl(&base_url, "search", &res.tracks);
        return Ok(soap_envelope(
            "ContentDirectory",
            "SearchResponse",
            &format!(
                "<Result>{}</Result><NumberReturned>{total}</NumberReturned><TotalMatches>{total}</TotalMatches><UpdateID>1</UpdateID>",
                xml_escape(&didl)
            ),
        ));
    }

    // Default: Browse
    let raw_object_id = extract_xml_tag(&body, "ObjectID").unwrap_or_else(|| "0".to_string());
    let object_id = if raw_object_id.is_empty() {
        "0".to_string()
    } else {
        raw_object_id
    };
    let browse_flag =
        extract_xml_tag(&body, "BrowseFlag").unwrap_or_else(|| "BrowseDirectChildren".to_string());
    let start_idx: usize = extract_xml_tag(&body, "StartingIndex")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let req_count: usize = extract_xml_tag(&body, "RequestedCount")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    debug!(
        action = %action,
        object_id = %object_id,
        browse_flag = %browse_flag,
        start_idx,
        req_count,
        "UPnP ContentDirectory Browse"
    );

    let (didl, returned, total) = if browse_flag.eq_ignore_ascii_case("BrowseMetadata") {
        browse_metadata(&state, &base_url, &object_id)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        browse_object(&state, &base_url, &object_id, start_idx, req_count)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    };

    Ok(soap_envelope(
        "ContentDirectory",
        "BrowseResponse",
        &format!(
            "<Result>{}</Result><NumberReturned>{returned}</NumberReturned><TotalMatches>{total}</TotalMatches><UpdateID>1</UpdateID>",
            xml_escape(&didl)
        ),
    ))
}

pub async fn control_connection_manager(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    require_feature(state.config.load().features.upnp_media_server)?;
    let action = headers
        .get("SOAPACTION")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if action.contains("GetProtocolInfo") {
        return Ok(soap_envelope(
            "ConnectionManager",
            "GetProtocolInfoResponse",
            "<Source>http-get:*:audio/flac:*,http-get:*:audio/mpeg:*</Source><Sink></Sink>",
        ));
    }
    Ok(soap_envelope(
        "ConnectionManager",
        "GetCurrentConnectionIDsResponse",
        "<ConnectionIDs>0</ConnectionIDs>",
    ))
}

pub async fn control_media_receiver(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    require_feature(state.config.load().features.upnp_media_server)?;
    let action = headers
        .get("SOAPACTION")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let resp_name = if action.contains("IsValidated") {
        "IsValidatedResponse"
    } else {
        "IsAuthorizedResponse"
    };
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
  <s:Body><u:{resp_name} xmlns:u="urn:microsoft.com:service:X_MS_MediaReceiverRegistrar:1"><Result>1</Result></u:{resp_name}></s:Body>
</s:Envelope>"#
    );
    Ok(xml_response(xml))
}

async fn browse_metadata(
    state: &AppState,
    base_url: &str,
    object_id: &str,
) -> anyhow::Result<(String, usize, usize)> {
    let cfg = state.config.load();
    let anon = CurrentUser::anonymous(&cfg);
    let item = match object_id {
        "0" => {
            let mut count = 3usize;
            if cfg.features.playlists {
                count += 1;
            }
            if cfg.features.stream_counts {
                count += 1;
            }
            Some(container_xml(
                "0",
                "-1",
                &cfg.server.friendly_name,
                "object.container.storageFolder",
                Some(count),
            ))
        }
        "albums" => Some(container_xml(
            "albums",
            "0",
            "Albums",
            "object.container.storageFolder",
            None,
        )),
        "artists" => Some(container_xml(
            "artists",
            "0",
            "Artists",
            "object.container.storageFolder",
            None,
        )),
        "tracks" => Some(container_xml(
            "tracks",
            "0",
            "Tracks",
            "object.container.storageFolder",
            None,
        )),
        "playlists" => Some(container_xml(
            "playlists",
            "0",
            "Playlists",
            "object.container.storageFolder",
            None,
        )),
        "most_played" => Some(container_xml(
            "most_played",
            "0",
            "Most Played",
            "object.container.storageFolder",
            None,
        )),
        id if id.starts_with("album:") => {
            if let Ok(aid) = id.trim_start_matches("album:").parse::<i64>()
                && let Some(detail) = db_lib::get_album_detail(&state.db, &anon, aid).await?
            {
                Some(album_container_xml(base_url, "albums", &detail.album))
            } else {
                None
            }
        }
        id if id.starts_with("artist:") => {
            if let Ok(arid) = id.trim_start_matches("artist:").parse::<i64>()
                && let Some(detail) = db_lib::get_artist_detail(&state.db, &anon, arid).await?
            {
                Some(artist_container_xml(base_url, "artists", &detail.artist))
            } else {
                None
            }
        }
        _ => None,
    };

    let (body, returned) = match item {
        Some(xml) => (xml, 1usize),
        None => (String::new(), 0usize),
    };
    let didl = format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">{body}</DIDL-Lite>"#
    );
    Ok((didl, returned, returned))
}

async fn browse_object(
    state: &AppState,
    base_url: &str,
    object_id: &str,
    start: usize,
    count: usize,
) -> anyhow::Result<(String, usize, usize)> {
    let cfg = state.config.load();
    let anon = CurrentUser::anonymous(&cfg);
    let mut entries: Vec<String> = Vec::new();

    match object_id {
        "0" => {
            entries.push(container_xml("albums", "0", "Albums", "object.container.storageFolder", None));
            entries.push(container_xml("artists", "0", "Artists", "object.container.storageFolder", None));
            entries.push(container_xml("tracks", "0", "Tracks", "object.container.storageFolder", None));
            if cfg.features.playlists {
                entries.push(container_xml("playlists", "0", "Playlists", "object.container.storageFolder", None));
            }
            if cfg.features.stream_counts {
                entries.push(container_xml("most_played", "0", "Most Played", "object.container.storageFolder", None));
            }
        }
        "albums" => {
            for al in db_lib::list_albums(&state.db, &anon, Some("title"), Some("asc")).await? {
                entries.push(album_container_xml(base_url, "albums", &al));
            }
        }
        "artists" => {
            for ar in db_lib::list_artists(&state.db, &anon, Some("name"), Some("asc")).await? {
                entries.push(artist_container_xml(base_url, "artists", &ar));
            }
        }
        "tracks" => {
            for tr in db_lib::list_tracks(&state.db, &anon, Some("title"), Some("asc")).await? {
                entries.push(track_item_xml(base_url, "tracks", &tr));
            }
        }
        "most_played" => {
            for tr in db_lib::list_tracks(&state.db, &anon, Some("streams"), Some("desc")).await? {
                entries.push(track_item_xml(base_url, "most_played", &tr));
            }
        }
        "playlists" => {
            for pl in db_lib::list_playlists(&state.db, &anon, Some("title"), Some("asc")).await? {
                entries.push(playlist_container_xml(base_url, "playlists", &pl));
            }
        }
        id if id.starts_with("album:") => {
            if let Ok(aid) = id.trim_start_matches("album:").parse::<i64>()
                && let Some(detail) = db_lib::get_album_detail(&state.db, &anon, aid).await?
            {
                for tr in &detail.tracks {
                    entries.push(track_item_xml(base_url, id, tr));
                }
            }
        }
        id if id.starts_with("artist:") => {
            if let Ok(arid) = id.trim_start_matches("artist:").parse::<i64>()
                && let Some(detail) = db_lib::get_artist_detail(&state.db, &anon, arid).await?
            {
                for al in &detail.albums {
                    entries.push(album_container_xml(base_url, id, al));
                }
            }
        }
        id if id.starts_with("playlist:") => {
            if let Ok(pid) = id.trim_start_matches("playlist:").parse::<i64>() {
                let tracks: Vec<db_lib::TrackDto> = sqlx::query_as(
                    "SELECT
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
                        0 AS is_favorite,
                        0 AS has_duplicates
                     FROM playlist_tracks pt
                     JOIN playlists p ON p.id = pt.playlist_id
                     JOIN tracks t ON t.id = pt.track_id
                     JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
                     LEFT JOIN artists ar ON ar.id = t.artist_id
                     LEFT JOIN albums al ON al.id = t.album_id
                     WHERE pt.playlist_id = ? AND p.owner_username = ?
                     ORDER BY pt.position ASC",
                )
                .bind(pid)
                .bind(ANONYMOUS_USERNAME)
                .fetch_all(&state.db.read)
                .await?;
                for tr in &tracks {
                    entries.push(track_item_xml(base_url, id, tr));
                }
            }
        }
        _ => {}
    }

    let total = entries.len();
    let sliced: Vec<String> = if count == 0 {
        entries.into_iter().skip(start).collect()
    } else {
        entries.into_iter().skip(start).take(count).collect()
    };
    let returned = sliced.len();
    let didl = format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">{}</DIDL-Lite>"#,
        sliced.join("")
    );
    Ok((didl, returned, total))
}

fn container_xml(
    id: &str,
    parent: &str,
    title: &str,
    class: &str,
    child_count: Option<usize>,
) -> String {
    let cc = child_count
        .map(|n| format!(r#" childCount="{n}""#))
        .unwrap_or_default();
    format!(
        r#"<container id="{}" parentID="{}" restricted="1" searchable="1"{cc}><dc:title>{}</dc:title><upnp:class>{}</upnp:class></container>"#,
        xml_escape(id),
        xml_escape(parent),
        xml_escape(title),
        class
    )
}

fn album_container_xml(base_url: &str, parent: &str, al: &db_lib::AlbumDto) -> String {
    let art = al
        .art_id
        .map(|aid| format!("<upnp:albumArtURI>{base_url}/api/art/{aid}?thumb=1</upnp:albumArtURI>"))
        .unwrap_or_default();
    format!(
        r#"<container id="album:{}" parentID="{}" restricted="1" childCount="{}"><dc:title>{}</dc:title><upnp:artist>{}</upnp:artist><upnp:class>object.container.album.musicAlbum</upnp:class>{art}</container>"#,
        al.id,
        xml_escape(parent),
        al.track_count.max(0),
        xml_escape(&al.title),
        xml_escape(&al.artist_name)
    )
}

fn artist_container_xml(base_url: &str, parent: &str, ar: &db_lib::ArtistDto) -> String {
    let art = ar
        .art_id
        .map(|aid| format!("<upnp:albumArtURI>{base_url}/api/art/{aid}?thumb=1</upnp:albumArtURI>"))
        .unwrap_or_default();
    format!(
        r#"<container id="artist:{}" parentID="{}" restricted="1" searchable="1" childCount="{}"><dc:title>{}</dc:title><upnp:class>object.container.person.musicArtist</upnp:class>{art}</container>"#,
        ar.id,
        xml_escape(parent),
        ar.album_count.max(0),
        xml_escape(&ar.name)
    )
}

fn playlist_container_xml(base_url: &str, parent: &str, pl: &db_lib::PlaylistDto) -> String {
    let art = pl
        .art_id
        .map(|aid| format!("<upnp:albumArtURI>{base_url}/api/art/{aid}?thumb=1</upnp:albumArtURI>"))
        .unwrap_or_default();
    format!(
        r#"<container id="playlist:{}" parentID="{}" restricted="1" searchable="1" childCount="{}"><dc:title>{}</dc:title><upnp:class>object.container.playlistContainer</upnp:class>{art}</container>"#,
        pl.id,
        xml_escape(parent),
        pl.track_count.max(0),
        xml_escape(&pl.title)
    )
}

fn track_item_xml(base_url: &str, parent: &str, tr: &db_lib::TrackDto) -> String {
    let fmt = AudioFormat::from_str_code(&tr.codec);
    let proto = format!("http-get:*:{}:{}", fmt.mime_type(), fmt.dlna_profile());
    let dur = format_upnp_duration(tr.duration_ms);
    let art = tr
        .art_id
        .map(|aid| format!("<upnp:albumArtURI>{base_url}/api/art/{aid}?thumb=1</upnp:albumArtURI>"))
        .unwrap_or_default();
    let track_num = tr
        .track_number
        .map(|n| format!("<upnp:originalTrackNumber>{n}</upnp:originalTrackNumber>"))
        .unwrap_or_default();

    format!(
        r#"<item id="track:{}" parentID="{}" restricted="1"><dc:title>{}</dc:title><upnp:artist>{}</upnp:artist><upnp:album>{}</upnp:album>{track_num}{art}<upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo="{}" duration="{dur}">{base_url}/stream/{}</res></item>"#,
        tr.id,
        xml_escape(parent),
        xml_escape(&tr.title),
        xml_escape(&tr.artist_name),
        xml_escape(&tr.album_title),
        xml_escape(&proto),
        tr.id
    )
}

fn render_tracks_didl(base_url: &str, parent: &str, tracks: &[db_lib::TrackDto]) -> String {
    let body: String = tracks
        .iter()
        .map(|t| track_item_xml(base_url, parent, t))
        .collect();
    format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">{body}</DIDL-Lite>"#
    )
}

pub fn format_upnp_duration(ms: i64) -> String {
    let total_secs = (ms / 1000).max(0);
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    format!("{h}:{m:02}:{s:02}")
}

fn soap_envelope(service: &str, action_resp: &str, inner: &str) -> Response {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
  <s:Body><u:{action_resp} xmlns:u="urn:schemas-upnp-org:service:{service}:1">{inner}</u:{action_resp}></s:Body>
</s:Envelope>"#
    );
    let mut resp = xml_response(xml);
    resp.headers_mut()
        .insert("EXT", HeaderValue::from_static(""));
    resp.headers_mut().insert(
        header::SERVER,
        HeaderValue::from_static("UPnPlay/0.1 UPnP/1.0 DLNADOC/1.50"),
    );
    resp
}

fn xml_response(xml: String) -> Response {
    let mut resp = Response::new(Body::from(xml));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/xml; charset=\"utf-8\""),
    );
    resp
}

pub fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Extracts the inner text of an XML element by local tag name, tolerating optional
/// namespace prefixes (e.g. `<u:ObjectID>`) and attributes (e.g. `<ObjectID xmlns="">`).
fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let mut pos = 0;
    while let Some(rel_lt) = xml[pos..].find('<') {
        let lt = pos + rel_lt;
        let rest = &xml[lt + 1..];
        let Some(rel_gt) = rest.find('>') else {
            break;
        };
        let header = &rest[..rel_gt];
        let content_start = lt + 1 + rel_gt + 1;

        if !header.starts_with('/') && !header.starts_with('?') && !header.starts_with('!') && !header.ends_with('/') {
            let full_name = header.split_whitespace().next().unwrap_or("");
            let local_name = full_name.rsplit_once(':').map(|(_, l)| l).unwrap_or(full_name);
            if local_name == tag {
                let close_exact = format!("</{full_name}>");
                let close_local = format!("</{tag}>");
                let end = xml[content_start..]
                    .find(&close_exact)
                    .or_else(|| xml[content_start..].find(&close_local))?;
                return Some(xml[content_start..content_start + end].trim().to_string());
            }
        }
        pos = content_start;
    }
    None
}

fn extract_quoted_term(criteria: &str) -> Option<String> {
    let first = criteria.find('"')? + 1;
    let second = criteria[first..].find('"')? + first;
    Some(criteria[first..second].to_string())
}

const CONTENT_DIRECTORY_SCPD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<scpd xmlns="urn:schemas-upnp-org:service-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <actionList>
    <action>
      <name>Browse</name>
      <argumentList>
        <argument><name>ObjectID</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_ObjectID</relatedStateVariable></argument>
        <argument><name>BrowseFlag</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_BrowseFlag</relatedStateVariable></argument>
        <argument><name>Filter</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Filter</relatedStateVariable></argument>
        <argument><name>StartingIndex</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Index</relatedStateVariable></argument>
        <argument><name>RequestedCount</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>SortCriteria</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_SortCriteria</relatedStateVariable></argument>
        <argument><name>Result</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Result</relatedStateVariable></argument>
        <argument><name>NumberReturned</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>TotalMatches</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>UpdateID</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_UpdateID</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>Search</name>
      <argumentList>
        <argument><name>ContainerID</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_ObjectID</relatedStateVariable></argument>
        <argument><name>SearchCriteria</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_SearchCriteria</relatedStateVariable></argument>
        <argument><name>Filter</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Filter</relatedStateVariable></argument>
        <argument><name>StartingIndex</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Index</relatedStateVariable></argument>
        <argument><name>RequestedCount</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>SortCriteria</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_SortCriteria</relatedStateVariable></argument>
        <argument><name>Result</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Result</relatedStateVariable></argument>
        <argument><name>NumberReturned</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>TotalMatches</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>UpdateID</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_UpdateID</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetSearchCapabilities</name>
      <argumentList>
        <argument><name>SearchCaps</name><direction>out</direction><relatedStateVariable>SearchCapabilities</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetSortCapabilities</name>
      <argumentList>
        <argument><name>SortCaps</name><direction>out</direction><relatedStateVariable>SortCapabilities</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetSystemUpdateID</name>
      <argumentList>
        <argument><name>Id</name><direction>out</direction><relatedStateVariable>SystemUpdateID</relatedStateVariable></argument>
      </argumentList>
    </action>
  </actionList>
  <serviceStateTable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_ObjectID</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Result</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_SearchCriteria</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no">
      <name>A_ARG_TYPE_BrowseFlag</name>
      <dataType>string</dataType>
      <allowedValueList>
        <allowedValue>BrowseMetadata</allowedValue>
        <allowedValue>BrowseDirectChildren</allowedValue>
      </allowedValueList>
    </stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Filter</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_SortCriteria</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Index</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Count</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_UpdateID</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>SearchCapabilities</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>SortCapabilities</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="yes"><name>SystemUpdateID</name><dataType>ui4</dataType></stateVariable>
  </serviceStateTable>
</scpd>"#;

const CONNECTION_MANAGER_SCPD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<scpd xmlns="urn:schemas-upnp-org:service-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <actionList>
    <action>
      <name>GetProtocolInfo</name>
      <argumentList>
        <argument><name>Source</name><direction>out</direction><relatedStateVariable>SourceProtocolInfo</relatedStateVariable></argument>
        <argument><name>Sink</name><direction>out</direction><relatedStateVariable>SinkProtocolInfo</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetCurrentConnectionIDs</name>
      <argumentList>
        <argument><name>ConnectionIDs</name><direction>out</direction><relatedStateVariable>CurrentConnectionIDs</relatedStateVariable></argument>
      </argumentList>
    </action>
  </actionList>
  <serviceStateTable>
    <stateVariable sendEvents="yes"><name>SourceProtocolInfo</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="yes"><name>SinkProtocolInfo</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="yes"><name>CurrentConnectionIDs</name><dataType>string</dataType></stateVariable>
  </serviceStateTable>
</scpd>"#;

const MEDIA_RECEIVER_SCPD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<scpd xmlns="urn:schemas-upnp-org:service-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <actionList>
    <action>
      <name>IsAuthorized</name>
      <argumentList>
        <argument><name>DeviceID</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_DeviceID</relatedStateVariable></argument>
        <argument><name>Result</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Result</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>IsValidated</name>
      <argumentList>
        <argument><name>DeviceID</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_DeviceID</relatedStateVariable></argument>
        <argument><name>Result</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Result</relatedStateVariable></argument>
      </argumentList>
    </action>
  </actionList>
  <serviceStateTable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_DeviceID</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Result</name><dataType>int</dataType></stateVariable>
  </serviceStateTable>
</scpd>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_upnp_duration_and_escapes_xml() {
        assert_eq!(format_upnp_duration(245_000), "0:04:05");
        assert_eq!(xml_escape("Rock & Roll <Live>"), "Rock &amp; Roll &lt;Live&gt;");
    }

    #[test]
    fn extracts_plain_attributed_and_namespaced_xml_tags() {
        assert_eq!(extract_xml_tag("<ObjectID>albums</ObjectID>", "ObjectID"), Some("albums".into()));
        assert_eq!(
            extract_xml_tag(r#"<ObjectID xmlns="">0</ObjectID>"#, "ObjectID"),
            Some("0".into())
        );
        assert_eq!(
            extract_xml_tag("<u:BrowseFlag>BrowseDirectChildren</u:BrowseFlag>", "BrowseFlag"),
            Some("BrowseDirectChildren".into())
        );
    }
}

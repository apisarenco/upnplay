use crate::api::CurrentUser;
use crate::config::{SearchConfig, SearchFolder};
use crate::db::Database;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ArtistDto {
    pub id: i64,
    pub name: String,
    pub sort_name: String,
    pub art_id: Option<i64>,
    pub logo_art_id: Option<i64>,
    pub show_name_with_logo: bool,
    pub album_count: i64,
    pub track_count: i64,
    pub total_duration_ms: i64,
    pub stream_count: i64,
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AlbumDto {
    pub id: i64,
    pub title: String,
    pub sort_name: String,
    pub artist_id: Option<i64>,
    pub artist_name: String,
    pub year: Option<i32>,
    pub release_date: Option<String>,
    pub release_country: Option<String>,
    pub label: Option<String>,
    pub catalog_number: Option<String>,
    pub release_format: Option<String>,
    pub is_variant: bool,
    pub art_id: Option<i64>,
    pub track_count: i64,
    pub total_duration_ms: i64,
    pub stream_count: i64,
    pub is_compilation: bool,
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackArtistRef {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct TrackDto {
    pub id: i64,
    pub title: String,
    pub display_title: Option<String>,
    pub artist_id: Option<i64>,
    pub artist_name: String,
    #[sqlx(skip)]
    pub additional_artists: Vec<TrackArtistRef>,
    pub album_id: Option<i64>,
    pub album_title: String,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub disc_number: Option<i32>,
    pub disc_subtitle: Option<String>,
    pub track_number: Option<i32>,
    pub duration_ms: i64,
    pub codec: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate_kbps: Option<i64>,
    pub art_id: Option<i64>,
    pub stream_count: i64,
    pub is_placeholder: bool,
    pub dangling: bool,
    pub is_favorite: bool,
    pub has_duplicates: bool,
    pub has_cleared_duplicates: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PlaylistDto {
    pub id: i64,
    pub title: String,
    pub owner_username: String,
    pub is_owner: bool,
    pub share_token: Option<String>,
    pub art_id: Option<i64>,
    pub track_count: i64,
    pub total_duration_ms: i64,
    pub stream_count: i64,
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginPermalinkDto {
    pub plugin_name: String,
    pub permalink: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntityPluginDataDto {
    pub plugin_name: String,
    pub input: serde_json::Value,
    pub resolved: serde_json::Value,
    pub permalink: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArtistDetailDto {
    pub artist: ArtistDto,
    pub bio: Option<String>,
    pub country: Option<String>,
    pub active_years: Option<String>,
    pub genres: Vec<String>,
    pub permalinks: Vec<PluginPermalinkDto>,
    pub top_tracks: Vec<TrackDto>,
    pub albums: Vec<AlbumDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlbumDetailDto {
    pub album: AlbumDto,
    pub description: Option<String>,
    pub label: Option<String>,
    pub release_date: Option<String>,
    pub genres: Vec<String>,
    pub permalinks: Vec<PluginPermalinkDto>,
    pub tracks: Vec<TrackDto>,
    pub other_albums: Vec<AlbumDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistTrackEntryDto {
    pub entry_id: i64,
    pub position: i64,
    #[serde(flatten)]
    pub track: TrackDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistDetailDto {
    pub playlist: PlaylistDto,
    pub tracks: Vec<PlaylistTrackEntryDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResultDto {
    pub artists: Vec<ArtistDto>,
    pub albums: Vec<AlbumDto>,
    pub tracks: Vec<TrackDto>,
    pub playlists: Vec<PlaylistDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileDirectoryDto {
    pub name: String,
    pub folder_id: String,
    pub path: String,
    pub track_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileBreadcrumbDto {
    pub name: String,
    pub folder_id: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FilesListingDto {
    pub folder_id: Option<String>,
    pub path: String,
    pub breadcrumbs: Vec<FileBreadcrumbDto>,
    pub directories: Vec<FileDirectoryDto>,
    pub tracks: Vec<TrackDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FileDirRef {
    pub folder_id: String,
    #[serde(default)]
    pub path: String,
}

fn push_track_select(qb: &mut QueryBuilder<'_, Sqlite>, username: &str) {
    qb.push(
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
            EXISTS(SELECT 1 FROM favorites f WHERE f.username = ",
    );
    qb.push_bind(username.to_string());
    qb.push(
        " AND f.entity_type = 'track' AND f.entity_id = t.id) AS is_favorite,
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
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE mf.missing = 0",
    );
}

fn push_album_select(qb: &mut QueryBuilder<'_, Sqlite>, username: &str) {
    qb.push(
        "SELECT
            al.id,
            COALESCE(al.override_title, al.cached_title) AS title,
            COALESCE(NULLIF(TRIM(al.override_sort_name), ''), NULLIF(al.sort_name, ''), COALESCE(al.override_title, al.cached_title)) AS sort_name,
            al.album_artist_id AS artist_id,
            CASE
                WHEN al.is_compilation != 0 AND al.album_artist_id IS NULL THEN 'Various Artists'
                ELSE COALESCE(ar.override_name, ar.cached_name, 'Unknown Artist')
            END AS artist_name,
            COALESCE(al.override_year, al.cached_year) AS year,
            al.release_date,
            al.release_country,
            COALESCE(NULLIF(TRIM(al.override_label), ''), al.label) AS label,
            al.catalog_number,
            al.release_format,
            (al.is_variant != 0) AS is_variant,
            COALESCE(al.override_art_id, al.art_id) AS art_id,
            COUNT(t.id) AS track_count,
            COALESCE(SUM(mf.duration_ms), 0) AS total_duration_ms,
            COALESCE(SUM(t.stream_count), 0) AS stream_count,
            (al.is_compilation != 0) AS is_compilation,
            EXISTS(SELECT 1 FROM favorites f WHERE f.username = ",
    );
    qb.push_bind(username.to_string());
    qb.push(
        " AND f.entity_type = 'album' AND f.entity_id = al.id) AS is_favorite
         FROM albums al
         LEFT JOIN artists ar ON ar.id = al.album_artist_id
         JOIN tracks t ON t.album_id = al.id
         JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
         WHERE 1 = 1",
    );
}

fn push_artist_select(qb: &mut QueryBuilder<'_, Sqlite>, username: &str) {
    qb.push(
        "SELECT
            ar.id,
            COALESCE(ar.override_name, ar.cached_name) AS name,
            COALESCE(NULLIF(TRIM(ar.override_sort_name), ''), NULLIF(ar.sort_name, ''), COALESCE(ar.override_name, ar.cached_name)) AS sort_name,
            COALESCE(ar.override_art_id, ar.art_id) AS art_id,
            ar.logo_art_id,
            (ar.show_name_with_logo != 0) AS show_name_with_logo,
            COUNT(DISTINCT at.album_id) AS album_count,
            COUNT(at.track_id) AS track_count,
            COALESCE(SUM(mf.duration_ms), 0) AS total_duration_ms,
            COALESCE(SUM(at.stream_count), 0) AS stream_count,
            EXISTS(SELECT 1 FROM favorites f WHERE f.username = ",
    );
    qb.push_bind(username.to_string());
    qb.push(
        " AND f.entity_type = 'artist' AND f.entity_id = ar.id) AS is_favorite
         FROM artists ar
         JOIN (
             SELECT id AS track_id, artist_id, album_id, media_file_id, stream_count
             FROM tracks
             WHERE artist_id IS NOT NULL
             UNION
             SELECT t.id AS track_id, ta.artist_id, NULL AS album_id, t.media_file_id, t.stream_count
             FROM track_artists ta
             JOIN tracks t ON t.id = ta.track_id
             WHERE t.artist_id IS NULL OR t.artist_id != ta.artist_id
         ) at ON at.artist_id = ar.id
         JOIN media_files mf ON mf.id = at.media_file_id AND mf.missing = 0
         WHERE 1 = 1",
    );
}

pub async fn hydrate_track_artists(db: &Database, tracks: &mut [TrackDto]) -> Result<()> {
    if tracks.is_empty() {
        return Ok(());
    }
    let mut by_track: std::collections::HashMap<i64, Vec<TrackArtistRef>> =
        std::collections::HashMap::new();
    let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
    for chunk in ids.chunks(500) {
        let mut qb = QueryBuilder::<Sqlite>::new(
            "SELECT ta.track_id, ar.id, COALESCE(ar.override_name, ar.cached_name) AS name
             FROM track_artists ta
             JOIN artists ar ON ar.id = ta.artist_id
             WHERE ta.track_id IN (",
        );
        let mut sep = qb.separated(", ");
        for id in chunk {
            sep.push_bind(*id);
        }
        qb.push(") ORDER BY ta.track_id ASC, ta.position ASC, ta.artist_id ASC");
        let rows: Vec<(i64, i64, String)> = qb.build_query_as().fetch_all(&db.read).await?;
        for (tid, aid, name) in rows {
            by_track
                .entry(tid)
                .or_default()
                .push(TrackArtistRef { id: aid, name });
        }
    }
    for t in tracks.iter_mut() {
        if let Some(list) = by_track.remove(&t.id) {
            t.additional_artists = list
                .into_iter()
                .filter(|a| Some(a.id) != t.artist_id)
                .collect();
        }
    }
    Ok(())
}

pub async fn list_albums(
    db: &Database,
    user: &CurrentUser,
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<Vec<AlbumDto>> {
    let dir_sql = if matches!(dir, Some("desc" | "DESC")) { "DESC" } else { "ASC" };
    let artist_sort_expr = "COALESCE(NULLIF(TRIM(ar.override_sort_name), ''), NULLIF(ar.sort_name, ''), artist_name)";
    let order = match sort.unwrap_or("title") {
        "artist" => format!("{artist_sort_expr} COLLATE NOCASE {dir_sql}, sort_name COLLATE NOCASE ASC"),
        "year" => format!("year {dir_sql}, sort_name COLLATE NOCASE ASC"),
        "streams" => format!("stream_count {dir_sql}, sort_name COLLATE NOCASE ASC"),
        "recent" => format!("al.created_at {dir_sql}"),
        _ => format!("sort_name COLLATE NOCASE {dir_sql}"),
    };

    let mut qb = QueryBuilder::new("");
    push_album_select(&mut qb, &user.username);
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" GROUP BY al.id ORDER BY ");
    qb.push(order);

    Ok(qb.build_query_as::<AlbumDto>().fetch_all(&db.read).await?)
}

pub async fn list_artists(
    db: &Database,
    user: &CurrentUser,
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<Vec<ArtistDto>> {
    let dir_sql = if matches!(dir, Some("desc" | "DESC")) { "DESC" } else { "ASC" };
    let order = match sort.unwrap_or("name") {
        "albums" => format!("album_count {dir_sql}, sort_name COLLATE NOCASE ASC"),
        "tracks" => format!("track_count {dir_sql}, sort_name COLLATE NOCASE ASC"),
        "streams" => format!("stream_count {dir_sql}, sort_name COLLATE NOCASE ASC"),
        _ => format!("sort_name COLLATE NOCASE {dir_sql}"),
    };

    let mut qb = QueryBuilder::new("");
    push_artist_select(&mut qb, &user.username);
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" GROUP BY ar.id ORDER BY ");
    qb.push(order);

    Ok(qb.build_query_as::<ArtistDto>().fetch_all(&db.read).await?)
}

pub async fn list_tracks(
    db: &Database,
    user: &CurrentUser,
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<Vec<TrackDto>> {
    let dir_sql = if matches!(dir, Some("desc" | "DESC")) { "DESC" } else { "ASC" };
    let artist_sort_expr = "COALESCE(NULLIF(TRIM(ar.override_sort_name), ''), NULLIF(ar.sort_name, ''), artist_name)";
    let album_sort_expr = "COALESCE(NULLIF(TRIM(al.override_sort_name), ''), NULLIF(al.sort_name, ''), album_title)";
    let order = match sort.unwrap_or("title") {
        "artist" => format!("{artist_sort_expr} COLLATE NOCASE {dir_sql}, {album_sort_expr} COLLATE NOCASE ASC, track_number ASC"),
        "album" => format!("{album_sort_expr} COLLATE NOCASE {dir_sql}, disc_number ASC, track_number ASC"),
        "year" => format!("year {dir_sql}, title COLLATE NOCASE ASC"),
        "duration" => format!("mf.duration_ms {dir_sql}"),
        "format" => format!("mf.codec {dir_sql}, mf.bitrate_kbps {dir_sql}"),
        "streams" => format!("t.stream_count {dir_sql}, title COLLATE NOCASE ASC"),
        _ => format!("title COLLATE NOCASE {dir_sql}"),
    };

    let mut qb = QueryBuilder::new("");
    push_track_select(&mut qb, &user.username);
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" ORDER BY ");
    qb.push(order);

    let mut tracks = qb.build_query_as::<TrackDto>().fetch_all(&db.read).await?;
    hydrate_track_artists(db, &mut tracks).await?;
    Ok(tracks)
}

pub async fn get_tracks_by_ids(
    db: &Database,
    user: &CurrentUser,
    ids: &[i64],
) -> Result<Vec<TrackDto>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut by_id: HashMap<i64, TrackDto> = HashMap::new();
    for chunk in ids.chunks(500) {
        let mut qb = QueryBuilder::new("");
        push_track_select(&mut qb, &user.username);
        qb.push(" AND t.id IN (");
        let mut sep = qb.separated(", ");
        for id in chunk {
            sep.push_bind(*id);
        }
        qb.push(")");
        user.path_filter.push_sql(&mut qb, "mf");
        let rows: Vec<TrackDto> = qb.build_query_as().fetch_all(&db.read).await?;
        for r in rows {
            by_id.insert(r.id, r);
        }
    }
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(t) = by_id.get(id) {
            out.push(t.clone());
        }
    }
    hydrate_track_artists(db, &mut out).await?;
    Ok(out)
}

pub async fn list_same_title_albums(
    db: &Database,
    user: &CurrentUser,
    album_id: i64,
) -> Result<Option<Vec<AlbumDto>>> {
    let norm_title: Option<String> =
        sqlx::query_scalar("SELECT normalized_title FROM albums WHERE id = ?")
            .bind(album_id)
            .fetch_optional(&db.read)
            .await?;
    let Some(norm_title) = norm_title else {
        return Ok(None);
    };

    let mut qb = QueryBuilder::new("");
    push_album_select(&mut qb, &user.username);
    qb.push(" AND al.normalized_title = ");
    qb.push_bind(norm_title);
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" GROUP BY al.id ORDER BY CASE WHEN al.id = ");
    qb.push_bind(album_id);
    qb.push(" THEN 0 ELSE 1 END ASC, track_count DESC, artist_name COLLATE NOCASE ASC");

    let rows: Vec<AlbumDto> = qb.build_query_as().fetch_all(&db.read).await?;
    Ok(Some(rows))
}

pub async fn get_album_detail(
    db: &Database,
    user: &CurrentUser,
    album_id: i64,
) -> Result<Option<AlbumDetailDto>> {
    let mut qb = QueryBuilder::new("");
    push_album_select(&mut qb, &user.username);
    qb.push(" AND al.id = ");
    qb.push_bind(album_id);
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" GROUP BY al.id");

    let album: Option<AlbumDto> = qb.build_query_as().fetch_optional(&db.read).await?;
    let Some(album) = album else {
        return Ok(None);
    };

    let mut tqb = QueryBuilder::new("");
    push_track_select(&mut tqb, &user.username);
    tqb.push(" AND t.album_id = ");
    tqb.push_bind(album_id);
    user.path_filter.push_sql(&mut tqb, "mf");
    tqb.push(" ORDER BY COALESCE(disc_number, 1) ASC, COALESCE(track_number, 9999) ASC, title COLLATE NOCASE ASC");
    let mut tracks: Vec<TrackDto> = tqb.build_query_as().fetch_all(&db.read).await?;
    hydrate_track_artists(db, &mut tracks).await?;

    let other_albums = if !album.is_compilation
        && !album.artist_name.eq_ignore_ascii_case("various artists")
        && let Some(aid) = album.artist_id
    {
        let mut oqb = QueryBuilder::new("");
        push_album_select(&mut oqb, &user.username);
        oqb.push(" AND al.album_artist_id = ");
        oqb.push_bind(aid);
        oqb.push(" AND al.id != ");
        oqb.push_bind(album_id);
        user.path_filter.push_sql(&mut oqb, "mf");
        oqb.push(" GROUP BY al.id ORDER BY year DESC, sort_name COLLATE NOCASE ASC");
        oqb.build_query_as::<AlbumDto>().fetch_all(&db.read).await?
    } else {
        Vec::new()
    };

    let (description, label, release_date, genres_raw): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT description, COALESCE(NULLIF(TRIM(override_label), ''), label), release_date, genres FROM albums WHERE id = ?",
    )
    .bind(album_id)
    .fetch_optional(&db.read)
    .await?
    .unwrap_or((None, None, None, None));

    let permalinks = get_entity_permalinks(db, "album", album_id).await?;

    Ok(Some(AlbumDetailDto {
        album,
        description,
        label,
        release_date,
        genres: parse_genres_json(genres_raw),
        permalinks,
        tracks,
        other_albums,
    }))
}

pub async fn get_artist_detail(
    db: &Database,
    user: &CurrentUser,
    artist_id: i64,
) -> Result<Option<ArtistDetailDto>> {
    let mut qb = QueryBuilder::new("");
    push_artist_select(&mut qb, &user.username);
    qb.push(" AND ar.id = ");
    qb.push_bind(artist_id);
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" GROUP BY ar.id");

    let artist: Option<ArtistDto> = qb.build_query_as().fetch_optional(&db.read).await?;
    let Some(artist) = artist else {
        return Ok(None);
    };

    let mut tqb = QueryBuilder::new("");
    push_track_select(&mut tqb, &user.username);
    tqb.push(" AND (t.artist_id = ");
    tqb.push_bind(artist_id);
    tqb.push(" OR EXISTS (SELECT 1 FROM track_artists ta WHERE ta.track_id = t.id AND ta.artist_id = ");
    tqb.push_bind(artist_id);
    tqb.push("))");
    user.path_filter.push_sql(&mut tqb, "mf");
    tqb.push(" ORDER BY t.stream_count DESC, title COLLATE NOCASE ASC LIMIT 5");
    let mut top_tracks: Vec<TrackDto> = tqb.build_query_as().fetch_all(&db.read).await?;
    hydrate_track_artists(db, &mut top_tracks).await?;

    let mut aqb = QueryBuilder::new("");
    push_album_select(&mut aqb, &user.username);
    aqb.push(" AND (al.album_artist_id = ");
    aqb.push_bind(artist_id);
    aqb.push(" OR t.artist_id = ");
    aqb.push_bind(artist_id);
    aqb.push(")");
    user.path_filter.push_sql(&mut aqb, "mf");
    aqb.push(" GROUP BY al.id ORDER BY year DESC, sort_name COLLATE NOCASE ASC");
    let albums: Vec<AlbumDto> = aqb.build_query_as().fetch_all(&db.read).await?;

    let (bio, country, active_years, genres_raw): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT bio, country, active_years, genres FROM artists WHERE id = ?",
    )
    .bind(artist_id)
    .fetch_optional(&db.read)
    .await?
    .unwrap_or((None, None, None, None));

    let permalinks = get_entity_permalinks(db, "artist", artist_id).await?;

    Ok(Some(ArtistDetailDto {
        artist,
        bio,
        country,
        active_years,
        genres: parse_genres_json(genres_raw),
        permalinks,
        top_tracks,
        albums,
    }))
}

fn parse_genres_json(raw: Option<String>) -> Vec<String> {
    raw.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

async fn get_entity_permalinks(
    db: &Database,
    entity_type: &str,
    entity_id: i64,
) -> Result<Vec<PluginPermalinkDto>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT plugin_name, permalink FROM entity_plugin_data
         WHERE entity_type = ? AND entity_id = ? AND permalink IS NOT NULL AND TRIM(permalink) != ''
         ORDER BY plugin_name ASC",
    )
    .bind(entity_type)
    .bind(entity_id)
    .fetch_all(&db.read)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(plugin_name, permalink)| PluginPermalinkDto {
            plugin_name,
            permalink,
        })
        .collect())
}

pub async fn get_entity_plugin_data(
    db: &Database,
    entity_type: &str,
    entity_id: i64,
) -> Result<Vec<EntityPluginDataDto>> {
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT plugin_name, input_json, resolved_json, permalink
         FROM entity_plugin_data
         WHERE entity_type = ? AND entity_id = ?
         ORDER BY plugin_name ASC",
    )
    .bind(entity_type)
    .bind(entity_id)
    .fetch_all(&db.read)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(plugin_name, input_s, resolved_s, permalink)| EntityPluginDataDto {
            plugin_name,
            input: serde_json::from_str(&input_s).unwrap_or_else(|_| serde_json::json!({})),
            resolved: serde_json::from_str(&resolved_s).unwrap_or_else(|_| serde_json::json!({})),
            permalink,
        })
        .collect())
}

pub async fn list_artist_tracks(
    db: &Database,
    user: &CurrentUser,
    artist_id: i64,
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<Vec<TrackDto>> {
    let dir_sql = if matches!(dir, Some("desc" | "DESC")) { "DESC" } else { "ASC" };
    let album_sort_expr = "COALESCE(NULLIF(TRIM(al.override_sort_name), ''), NULLIF(al.sort_name, ''), album_title)";
    let order = match sort.unwrap_or("streams") {
        "title" => format!("title COLLATE NOCASE {dir_sql}"),
        "album" => format!("{album_sort_expr} COLLATE NOCASE {dir_sql}, track_number ASC"),
        "year" => format!("year {dir_sql}, title COLLATE NOCASE ASC"),
        "duration" => format!("mf.duration_ms {dir_sql}"),
        _ => format!("t.stream_count {dir_sql}, title COLLATE NOCASE ASC"),
    };

    let mut qb = QueryBuilder::new("");
    push_track_select(&mut qb, &user.username);
    qb.push(" AND (t.artist_id = ");
    qb.push_bind(artist_id);
    qb.push(" OR EXISTS (SELECT 1 FROM track_artists ta WHERE ta.track_id = t.id AND ta.artist_id = ");
    qb.push_bind(artist_id);
    qb.push("))");
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" ORDER BY ");
    qb.push(order);

    let mut tracks = qb.build_query_as::<TrackDto>().fetch_all(&db.read).await?;
    hydrate_track_artists(db, &mut tracks).await?;
    Ok(tracks)
}

pub async fn list_playlists(
    db: &Database,
    user: &CurrentUser,
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<Vec<PlaylistDto>> {
    let dir_sql = if matches!(dir, Some("desc" | "DESC")) { "DESC" } else { "ASC" };
    let order = match sort.unwrap_or("title") {
        "tracks" => format!("track_count {dir_sql}, p.title COLLATE NOCASE ASC"),
        "duration" => format!("total_duration_ms {dir_sql}, p.title COLLATE NOCASE ASC"),
        "streams" => format!("stream_count {dir_sql}, p.title COLLATE NOCASE ASC"),
        _ => format!("p.title COLLATE NOCASE {dir_sql}"),
    };
    let sql = format!(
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
         WHERE p.owner_username = ?
         GROUP BY p.id
         ORDER BY {order}"
    );
    Ok(sqlx::query_as(&sql)
        .bind(&user.username)
        .bind(&user.username)
        .fetch_all(&db.read)
        .await?)
}

fn tokenize_folded(folded: &str) -> Vec<String> {
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn tokenize_query(query: &str, folder: &SearchFolder) -> (String, Vec<String>) {
    let folded = folder.fold(query);
    let raw_tokens = tokenize_folded(&folded);
    let phrase = raw_tokens.join(" ");
    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(raw_tokens.len());
    for tok in raw_tokens {
        if seen.insert(tok.clone()) {
            unique.push(tok);
        }
    }
    (phrase, unique)
}

fn score_token(token: &str, field_folded: &str, field_words: &[String]) -> i32 {
    if field_words.iter().any(|w| w == token) {
        100
    } else if field_words.iter().any(|w| w.starts_with(token)) {
        70
    } else if field_folded.contains(token) {
        35
    } else {
        0
    }
}

fn score_match(
    tokens: &[String],
    full_phrase: &str,
    primary_raw: &str,
    context_raws: &[&str],
    folder: &SearchFolder,
    require_primary_hit: bool,
) -> Option<i32> {
    if tokens.is_empty() {
        return None;
    }

    let primary_folded = folder.fold(primary_raw);
    let primary_words = tokenize_folded(&primary_folded);
    let contexts: Vec<(String, Vec<String>)> = context_raws
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let f = folder.fold(s);
            let w = tokenize_folded(&f);
            (f, w)
        })
        .collect();

    let mut total_score = 0i32;
    let mut primary_hits = 0usize;

    for token in tokens {
        let p_score = score_token(token, &primary_folded, &primary_words);
        let c_score = contexts
            .iter()
            .map(|(f, w)| score_token(token, f, w))
            .max()
            .unwrap_or(0);
        if p_score == 0 && c_score == 0 {
            return None;
        }
        if p_score > 0 {
            primary_hits += 1;
        }
        total_score += p_score * 3 + c_score;
    }

    if require_primary_hit && primary_hits == 0 {
        return None;
    }

    if !full_phrase.is_empty() {
        let primary_joined = primary_words.join(" ");
        if primary_joined == full_phrase {
            total_score += 500;
        } else if primary_joined.starts_with(full_phrase) {
            total_score += 200;
        } else if primary_joined.contains(full_phrase) {
            total_score += 100;
        }
    }

    Some(total_score)
}

fn reorder_by_ids<T, F>(items: Vec<T>, ordered_ids: &[i64], id_fn: F) -> Vec<T>
where
    F: Fn(&T) -> i64,
{
    let mut by_id: HashMap<i64, T> = items.into_iter().map(|item| (id_fn(&item), item)).collect();
    let mut out = Vec::with_capacity(ordered_ids.len());
    for id in ordered_ids {
        if let Some(item) = by_id.remove(id) {
            out.push(item);
        }
    }
    out
}

pub async fn search_library(
    db: &Database,
    user: &CurrentUser,
    query: &str,
    include_playlists: bool,
) -> Result<SearchResultDto> {
    let folder = SearchConfig::default().build_folder();
    search_library_with_folder(db, user, query, include_playlists, &folder).await
}

pub async fn search_library_with_folder(
    db: &Database,
    user: &CurrentUser,
    query: &str,
    include_playlists: bool,
    folder: &SearchFolder,
) -> Result<SearchResultDto> {
    let (phrase, tokens) = tokenize_query(query, folder);
    if tokens.is_empty() {
        return Ok(SearchResultDto {
            artists: Vec::new(),
            albums: Vec::new(),
            tracks: Vec::new(),
            playlists: Vec::new(),
        });
    }

    // 1. Artists: lightweight candidate fetch + ranked scoring
    let mut ar_cand_qb = QueryBuilder::<Sqlite>::new(
        "SELECT
            ar.id,
            COALESCE(ar.override_name, ar.cached_name) AS name,
            COALESCE(NULLIF(TRIM(ar.override_sort_name), ''), NULLIF(ar.sort_name, ''), COALESCE(ar.override_name, ar.cached_name)) AS sort_name,
            COALESCE(SUM(at.stream_count), 0) AS stream_count
         FROM artists ar
         JOIN (
             SELECT id AS track_id, artist_id, media_file_id, stream_count
             FROM tracks
             WHERE artist_id IS NOT NULL
             UNION
             SELECT t.id AS track_id, ta.artist_id, t.media_file_id, t.stream_count
             FROM track_artists ta
             JOIN tracks t ON t.id = ta.track_id
             WHERE t.artist_id IS NULL OR t.artist_id != ta.artist_id
         ) at ON at.artist_id = ar.id
         JOIN media_files mf ON mf.id = at.media_file_id AND mf.missing = 0
         WHERE 1 = 1",
    );
    user.path_filter.push_sql(&mut ar_cand_qb, "mf");
    ar_cand_qb.push(" GROUP BY ar.id");
    let ar_cands: Vec<(i64, String, String, i64)> =
        ar_cand_qb.build_query_as().fetch_all(&db.read).await?;
    let mut scored_artists: Vec<(i32, i64, String, i64)> = ar_cands
        .into_iter()
        .filter_map(|(id, name, sort_name, streams)| {
            score_match(&tokens, &phrase, &name, &[], folder, true)
                .map(|score| (score, streams, sort_name.to_lowercase(), id))
        })
        .collect();
    scored_artists.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    let artist_ids: Vec<i64> = scored_artists.into_iter().take(20).map(|x| x.3).collect();
    let artists = if artist_ids.is_empty() {
        Vec::new()
    } else {
        let mut ar_qb = QueryBuilder::new("");
        push_artist_select(&mut ar_qb, &user.username);
        ar_qb.push(" AND ar.id IN (");
        let mut sep = ar_qb.separated(", ");
        for id in &artist_ids {
            sep.push_bind(*id);
        }
        ar_qb.push(")");
        user.path_filter.push_sql(&mut ar_qb, "mf");
        ar_qb.push(" GROUP BY ar.id");
        let rows: Vec<ArtistDto> = ar_qb.build_query_as().fetch_all(&db.read).await?;
        reorder_by_ids(rows, &artist_ids, |a| a.id)
    };

    // 2. Albums: score primary=title, context=[artist_name], require >=1 primary hit
    let mut al_cand_qb = QueryBuilder::<Sqlite>::new(
        "SELECT
            al.id,
            COALESCE(al.override_title, al.cached_title) AS title,
            CASE
                WHEN al.is_compilation != 0 AND al.album_artist_id IS NULL THEN 'Various Artists'
                ELSE COALESCE(ar.override_name, ar.cached_name, '')
            END AS artist_name,
            COALESCE(NULLIF(TRIM(al.override_sort_name), ''), NULLIF(al.sort_name, ''), COALESCE(al.override_title, al.cached_title)) AS sort_name,
            COALESCE(SUM(t.stream_count), 0) AS stream_count
         FROM albums al
         LEFT JOIN artists ar ON ar.id = al.album_artist_id
         JOIN tracks t ON t.album_id = al.id
         JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
         WHERE 1 = 1",
    );
    user.path_filter.push_sql(&mut al_cand_qb, "mf");
    al_cand_qb.push(" GROUP BY al.id");
    let al_cands: Vec<(i64, String, String, String, i64)> =
        al_cand_qb.build_query_as().fetch_all(&db.read).await?;
    let mut scored_albums: Vec<(i32, i64, String, i64)> = al_cands
        .into_iter()
        .filter_map(|(id, title, artist_name, sort_name, streams)| {
            score_match(&tokens, &phrase, &title, &[&artist_name], folder, true)
                .map(|score| (score, streams, sort_name.to_lowercase(), id))
        })
        .collect();
    scored_albums.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    let album_ids: Vec<i64> = scored_albums.into_iter().take(20).map(|x| x.3).collect();
    let albums = if album_ids.is_empty() {
        Vec::new()
    } else {
        let mut al_qb = QueryBuilder::new("");
        push_album_select(&mut al_qb, &user.username);
        al_qb.push(" AND al.id IN (");
        let mut sep = al_qb.separated(", ");
        for id in &album_ids {
            sep.push_bind(*id);
        }
        al_qb.push(")");
        user.path_filter.push_sql(&mut al_qb, "mf");
        al_qb.push(" GROUP BY al.id");
        let rows: Vec<AlbumDto> = al_qb.build_query_as().fetch_all(&db.read).await?;
        reorder_by_ids(rows, &album_ids, |a| a.id)
    };

    // 3. Tracks: score primary=title (or display_title), context=[artist_name, album_title, album_artist, additional artists]
    let mut tr_cand_qb = QueryBuilder::<Sqlite>::new(
        "SELECT
            t.id,
            COALESCE(t.override_title, t.cached_title) AS title,
            t.display_title,
            COALESCE(t.override_artist, ar.override_name, t.cached_artist, '') AS artist_name,
            COALESCE(t.override_album, al.override_title, t.cached_album, '') AS album_title,
            COALESCE(t.override_album_artist, t.cached_album_artist, '') AS album_artist,
            t.stream_count
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE mf.missing = 0",
    );
    user.path_filter.push_sql(&mut tr_cand_qb, "mf");
    let tr_cands: Vec<(i64, String, Option<String>, String, String, String, i64)> =
        tr_cand_qb.build_query_as().fetch_all(&db.read).await?;

    let extra_artist_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT ta.track_id, COALESCE(ar.override_name, ar.cached_name)
         FROM track_artists ta
         JOIN artists ar ON ar.id = ta.artist_id",
    )
    .fetch_all(&db.read)
    .await?;
    let mut extra_artists_by_track: HashMap<i64, Vec<String>> = HashMap::new();
    for (tid, aname) in extra_artist_rows {
        extra_artists_by_track.entry(tid).or_default().push(aname);
    }

    let mut scored_tracks: Vec<(i32, i64, String, i64)> = tr_cands
        .into_iter()
        .filter_map(|(id, title, display_title, artist_name, album_title, album_artist, streams)| {
            let mut ctx: Vec<&str> = Vec::with_capacity(4);
            ctx.push(artist_name.as_str());
            ctx.push(album_title.as_str());
            ctx.push(album_artist.as_str());
            if let Some(extras) = extra_artists_by_track.get(&id) {
                for extra in extras {
                    ctx.push(extra.as_str());
                }
            }
            let s_title = score_match(&tokens, &phrase, &title, &ctx, folder, true);
            let s_display = display_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|dt| score_match(&tokens, &phrase, dt, &ctx, folder, true));
            let best = match (s_title, s_display) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            let sort_title = display_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&title)
                .to_lowercase();
            best.map(|score| (score, streams, sort_title, id))
        })
        .collect();
    scored_tracks.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    let track_ids: Vec<i64> = scored_tracks.into_iter().take(50).map(|x| x.3).collect();
    let tracks = if track_ids.is_empty() {
        Vec::new()
    } else {
        let mut tr_qb = QueryBuilder::new("");
        push_track_select(&mut tr_qb, &user.username);
        tr_qb.push(" AND t.id IN (");
        let mut sep = tr_qb.separated(", ");
        for id in &track_ids {
            sep.push_bind(*id);
        }
        tr_qb.push(")");
        user.path_filter.push_sql(&mut tr_qb, "mf");
        let rows: Vec<TrackDto> = tr_qb.build_query_as().fetch_all(&db.read).await?;
        let mut ordered = reorder_by_ids(rows, &track_ids, |t| t.id);
        hydrate_track_artists(db, &mut ordered).await?;
        ordered
    };

    // 4. Playlists
    let playlists = if include_playlists {
        let pl_cands: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, title FROM playlists WHERE owner_username = ?")
                .bind(&user.username)
                .fetch_all(&db.read)
                .await?;
        let mut scored_playlists: Vec<(i32, String, i64)> = pl_cands
            .into_iter()
            .filter_map(|(id, title)| {
                score_match(&tokens, &phrase, &title, &[], folder, true)
                    .map(|score| (score, title.to_lowercase(), id))
            })
            .collect();
        scored_playlists.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let pl_ids: Vec<i64> = scored_playlists.into_iter().take(20).map(|x| x.2).collect();
        if pl_ids.is_empty() {
            Vec::new()
        } else {
            let mut pl_qb = QueryBuilder::<Sqlite>::new(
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
                    EXISTS(SELECT 1 FROM favorites f WHERE f.username = ",
            );
            pl_qb.push_bind(user.username.clone());
            pl_qb.push(
                " AND f.entity_type = 'playlist' AND f.entity_id = p.id) AS is_favorite
                 FROM playlists p
                 LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
                 LEFT JOIN tracks t ON t.id = pt.track_id
                 LEFT JOIN media_files mf ON mf.id = t.media_file_id AND mf.missing = 0
                 WHERE p.owner_username = ",
            );
            pl_qb.push_bind(user.username.clone());
            pl_qb.push(" AND p.id IN (");
            let mut sep = pl_qb.separated(", ");
            for id in &pl_ids {
                sep.push_bind(*id);
            }
            pl_qb.push(") GROUP BY p.id");
            let rows: Vec<PlaylistDto> = pl_qb.build_query_as().fetch_all(&db.read).await?;
            reorder_by_ids(rows, &pl_ids, |p| p.id)
        }
    } else {
        Vec::new()
    };

    Ok(SearchResultDto {
        artists,
        albums,
        tracks,
        playlists,
    })
}

fn normalize_rel_path(raw: Option<&str>) -> String {
    raw.unwrap_or("")
        .replace('\\', "/")
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != "." && *seg != "..")
        .collect::<Vec<_>>()
        .join("/")
}

fn track_order_sql(sort: Option<&str>, dir: Option<&str>) -> String {
    let dir_sql = if matches!(dir, Some("desc" | "DESC")) { "DESC" } else { "ASC" };
    match sort.unwrap_or("title") {
        "artist" => format!("artist_name COLLATE NOCASE {dir_sql}, album_title COLLATE NOCASE ASC, track_number ASC"),
        "album" => format!("album_title COLLATE NOCASE {dir_sql}, disc_number ASC, track_number ASC"),
        "year" => format!("year {dir_sql}, title COLLATE NOCASE ASC"),
        "duration" => format!("mf.duration_ms {dir_sql}"),
        "format" => format!("mf.codec {dir_sql}, mf.bitrate_kbps {dir_sql}"),
        "streams" => format!("t.stream_count {dir_sql}, title COLLATE NOCASE ASC"),
        "filename" => format!("mf.relative_path COLLATE NOCASE {dir_sql}"),
        _ => format!("title COLLATE NOCASE {dir_sql}"),
    }
}

pub async fn list_files(
    db: &Database,
    user: &CurrentUser,
    folder_id: Option<&str>,
    path: Option<&str>,
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<FilesListingDto> {
    let active_folder = folder_id.map(str::trim).filter(|s| !s.is_empty());

    let Some(fid) = active_folder else {
        // Top level always lists visible media folders for this user.
        let mut qb = QueryBuilder::new(
            "SELECT mf.media_folder_id AS name, COUNT(t.id) AS track_count
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE mf.missing = 0",
        );
        user.path_filter.push_sql(&mut qb, "mf");
        qb.push(" GROUP BY mf.media_folder_id ORDER BY mf.media_folder_id COLLATE NOCASE ASC");

        let rows: Vec<(String, i64)> = qb.build_query_as().fetch_all(&db.read).await?;
        let directories = rows
            .into_iter()
            .map(|(name, track_count)| FileDirectoryDto {
                folder_id: name.clone(),
                name,
                path: String::new(),
                track_count,
            })
            .collect();

        return Ok(FilesListingDto {
            folder_id: None,
            path: String::new(),
            breadcrumbs: vec![FileBreadcrumbDto {
                name: "Files".to_string(),
                folder_id: None,
                path: String::new(),
            }],
            directories,
            tracks: Vec::new(),
        });
    };

    let norm_path = normalize_rel_path(path);

    let mut breadcrumbs = vec![
        FileBreadcrumbDto {
            name: "Files".to_string(),
            folder_id: None,
            path: String::new(),
        },
        FileBreadcrumbDto {
            name: fid.to_string(),
            folder_id: Some(fid.to_string()),
            path: String::new(),
        },
    ];
    if !norm_path.is_empty() {
        let mut accum = String::new();
        for seg in norm_path.split('/') {
            if !accum.is_empty() {
                accum.push('/');
            }
            accum.push_str(seg);
            breadcrumbs.push(FileBreadcrumbDto {
                name: seg.to_string(),
                folder_id: Some(fid.to_string()),
                path: accum.clone(),
            });
        }
    }

    // Immediate subdirectories
    let dir_rows: Vec<(String, i64)> = if norm_path.is_empty() {
        let mut dqb = QueryBuilder::new(
            "SELECT SUBSTR(mf.relative_path, 1, INSTR(mf.relative_path, '/') - 1) AS name,
                    COUNT(t.id) AS track_count
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE mf.missing = 0 AND mf.media_folder_id = ",
        );
        dqb.push_bind(fid.to_string());
        dqb.push(" AND INSTR(mf.relative_path, '/') > 0");
        user.path_filter.push_sql(&mut dqb, "mf");
        dqb.push(" GROUP BY name ORDER BY name COLLATE NOCASE ASC");
        dqb.build_query_as().fetch_all(&db.read).await?
    } else {
        let prefix = format!("{norm_path}/");
        let prefix_chars = prefix.chars().count() as i64;
        let rest_start = prefix_chars + 1;
        let mut dqb = QueryBuilder::new("SELECT SUBSTR(SUBSTR(mf.relative_path, ");
        dqb.push_bind(rest_start);
        dqb.push("), 1, INSTR(SUBSTR(mf.relative_path, ");
        dqb.push_bind(rest_start);
        dqb.push(
            "), '/') - 1) AS name, COUNT(t.id) AS track_count
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE mf.missing = 0 AND mf.media_folder_id = ",
        );
        dqb.push_bind(fid.to_string());
        dqb.push(" AND SUBSTR(mf.relative_path, 1, ");
        dqb.push_bind(prefix_chars);
        dqb.push(") = ");
        dqb.push_bind(prefix);
        dqb.push(" AND INSTR(SUBSTR(mf.relative_path, ");
        dqb.push_bind(rest_start);
        dqb.push("), '/') > 0");
        user.path_filter.push_sql(&mut dqb, "mf");
        dqb.push(" GROUP BY name ORDER BY name COLLATE NOCASE ASC");
        dqb.build_query_as().fetch_all(&db.read).await?
    };

    let directories = dir_rows
        .into_iter()
        .map(|(name, track_count)| {
            let child_path = if norm_path.is_empty() {
                name.clone()
            } else {
                format!("{norm_path}/{name}")
            };
            FileDirectoryDto {
                name,
                folder_id: fid.to_string(),
                path: child_path,
                track_count,
            }
        })
        .collect();

    // Immediate tracks only (non-recursive)
    let mut tqb = QueryBuilder::new("");
    push_track_select(&mut tqb, &user.username);
    tqb.push(" AND mf.media_folder_id = ");
    tqb.push_bind(fid.to_string());
    if norm_path.is_empty() {
        tqb.push(" AND INSTR(mf.relative_path, '/') = 0");
    } else {
        let prefix = format!("{norm_path}/");
        let prefix_chars = prefix.chars().count() as i64;
        let rest_start = prefix_chars + 1;
        tqb.push(" AND SUBSTR(mf.relative_path, 1, ");
        tqb.push_bind(prefix_chars);
        tqb.push(") = ");
        tqb.push_bind(prefix);
        tqb.push(" AND INSTR(SUBSTR(mf.relative_path, ");
        tqb.push_bind(rest_start);
        tqb.push("), '/') = 0");
    }
    user.path_filter.push_sql(&mut tqb, "mf");
    tqb.push(" ORDER BY ");
    tqb.push(track_order_sql(sort, dir));

    let mut tracks: Vec<TrackDto> = tqb.build_query_as().fetch_all(&db.read).await?;
    hydrate_track_artists(db, &mut tracks).await?;

    Ok(FilesListingDto {
        folder_id: Some(fid.to_string()),
        path: norm_path,
        breadcrumbs,
        directories,
        tracks,
    })
}

pub async fn list_files_tracks_for_dirs(
    db: &Database,
    user: &CurrentUser,
    dirs: &[FileDirRef],
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<Vec<TrackDto>> {
    let valid: Vec<(&str, String)> = dirs
        .iter()
        .filter_map(|d| {
            let fid = d.folder_id.trim();
            if fid.is_empty() {
                None
            } else {
                Some((fid, normalize_rel_path(Some(&d.path))))
            }
        })
        .collect();

    if valid.is_empty() {
        return Ok(Vec::new());
    }

    let mut qb = QueryBuilder::new("");
    push_track_select(&mut qb, &user.username);
    qb.push(" AND (");
    for (i, (fid, norm_path)) in valid.into_iter().enumerate() {
        if i > 0 {
            qb.push(" OR ");
        }
        if norm_path.is_empty() {
            qb.push("(mf.media_folder_id = ");
            qb.push_bind(fid.to_string());
            qb.push(")");
        } else {
            let prefix = format!("{norm_path}/");
            let prefix_chars = prefix.chars().count() as i64;
            qb.push("(mf.media_folder_id = ");
            qb.push_bind(fid.to_string());
            qb.push(" AND SUBSTR(mf.relative_path, 1, ");
            qb.push_bind(prefix_chars);
            qb.push(") = ");
            qb.push_bind(prefix);
            qb.push(")");
        }
    }
    qb.push(")");
    user.path_filter.push_sql(&mut qb, "mf");
    qb.push(" ORDER BY ");
    qb.push(track_order_sql(sort, dir));

    let mut tracks = qb.build_query_as::<TrackDto>().fetch_all(&db.read).await?;
    hydrate_track_artists(db, &mut tracks).await?;
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;

    #[test]
    fn multi_word_cross_field_matching_and_primary_hit_guard() {
        let folder = SearchConfig::default().build_folder();

        // Multi-word "metallica master" matches album/track "Master of Puppets" by Metallica
        let (phrase, tokens) = tokenize_query("metallica master", &folder);
        assert!(score_match(
            &tokens,
            &phrase,
            "Master of Puppets",
            &["Metallica"],
            &folder,
            true
        )
        .is_some());

        // But does NOT match unrelated track "Battery" even if both artist & album are context
        assert!(score_match(
            &tokens,
            &phrase,
            "Battery",
            &["Metallica", "Master of Puppets"],
            &folder,
            true
        )
        .is_none());

        // Single-word "metallica" matches Artist "Metallica" and Album "Metallica",
        // but does NOT flood results with unrelated tracks/albums like "Master of Puppets"
        let (phrase1, tokens1) = tokenize_query("metallica", &folder);
        assert!(score_match(&tokens1, &phrase1, "Metallica", &[], &folder, true).is_some());
        assert!(score_match(
            &tokens1,
            &phrase1,
            "Master of Puppets",
            &["Metallica"],
            &folder,
            true
        )
        .is_none());
    }

    #[test]
    fn diacritics_folding_matches_romanian_and_european_latin() {
        let folder = SearchConfig::default().build_folder();

        let (phrase, tokens) = tokenize_query("si", &folder);
        assert!(score_match(&tokens, &phrase, "Și totuși", &[], &folder, true).is_some());
        assert!(score_match(&tokens, &phrase, "și", &[], &folder, true).is_some());

        let (phrase2, tokens2) = tokenize_query("motorhead", &folder);
        assert!(score_match(&tokens2, &phrase2, "Motörhead", &[], &folder, true).is_some());
    }

    #[test]
    fn cyrillic_transliteration_matches_latin_queries() {
        let folder = SearchConfig::default().build_folder();

        for q in ["Aria", "Ariya", "Ария"] {
            let (phrase, tokens) = tokenize_query(q, &folder);
            assert!(
                score_match(&tokens, &phrase, "Ария", &[], &folder, true).is_some(),
                "expected query '{q}' to match 'Ария'"
            );
        }

        let (phrase_z, tokens_z) = tokenize_query("Zemfira", &folder);
        assert!(score_match(&tokens_z, &phrase_z, "Земфира", &[], &folder, true).is_some());

        // Cross-field transliterated artist + track
        let (phrase_cross, tokens_cross) = tokenize_query("aria geroi", &folder);
        assert!(score_match(
            &tokens_cross,
            &phrase_cross,
            "Герой асфальта",
            &["Ария"],
            &folder,
            true
        )
        .is_some());
    }

    #[test]
    fn external_folding_file_and_inline_overrides() {
        let mut tmp = tempfile::NamedTempFile::new().expect("temp yaml");
        writeln!(
            tmp,
            "replacements:\n  \"α\": \"a\"\n  \"β\": \"b\"\n  \"ω\": \"o\""
        )
        .unwrap();

        let mut inline = HashMap::new();
        inline.insert("λ".to_string(), "l".to_string());

        let cfg = SearchConfig {
            presets: vec!["latin".to_string()],
            folding_files: vec![tmp.path().to_path_buf()],
            replacements: inline,
        };
        let folder = cfg.build_folder();

        let (phrase, tokens) = tokenize_query("abolo", &folder);
        assert!(score_match(&tokens, &phrase, "αβωλω", &[], &folder, true).is_some());
    }

    #[test]
    fn relevance_ordering_prefers_exact_over_prefix_over_substring() {
        let folder = SearchConfig::default().build_folder();
        let (phrase, tokens) = tokenize_query("master", &folder);

        let exact = score_match(&tokens, &phrase, "Master", &[], &folder, true).unwrap();
        let prefix =
            score_match(&tokens, &phrase, "Master of Puppets", &[], &folder, true).unwrap();
        let word_mid =
            score_match(&tokens, &phrase, "The Master Plan", &[], &folder, true).unwrap();
        let substr = score_match(&tokens, &phrase, "Remastered", &[], &folder, true).unwrap();

        assert!(exact > prefix, "exact ({exact}) > prefix ({prefix})");
        assert!(
            prefix > word_mid,
            "prefix ({prefix}) > word_mid ({word_mid})"
        );
        assert!(
            word_mid > substr,
            "word_mid ({word_mid}) > substr ({substr})"
        );
    }
}

use crate::art::collage::build_playlist_collage;
use crate::art::store_art_asset;
use crate::config::AppConfig;
use crate::db::Database;
use crate::scanner::{
    RescanSnapshot, is_ignored_path, reconcile_after_rescan, scan_all_folders,
    scan_placeholder_file, scan_single_audio_file, write_displayed_tags_for_track,
};
use crate::scanner::codec::AudioFormat;
use crate::scanner::placeholder::is_placeholder_path;
use arc_swap::ArcSwap;
use chrono::Utc;
use cron::Schedule;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::{Semaphore, broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

#[derive(Debug, Clone)]
pub enum JobKind {
    FullScan,
    IncrementalPaths(Vec<PathBuf>),
    PlaylistCollage(i64),
    EncodingRescan { track_ids: Vec<i64>, encoding: String },
    EntityRescan { entity_type: String, entity_id: i64 },
    WriteTags { track_ids: Vec<i64> },
    DedupPass,
    PluginEnrich,
    DbMaintenance,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    JobStarted { job: String },
    JobProgress { job: String, progress: f32, message: String },
    JobCompleted { job: String, message: String },
    JobFailed { job: String, error: String },
    LibraryUpdated,
    CastStateChanged { renderer_id: String, state: serde_json::Value },
}

pub struct JobExecutor {
    tx: mpsc::UnboundedSender<JobKind>,
    pub events: broadcast::Sender<ServerEvent>,
}

impl JobExecutor {
    pub fn start(
        db: Database,
        config: Arc<ArcSwap<AppConfig>>,
        shutdown: CancellationToken,
    ) -> Arc<Self> {
        let (tx, mut rx) = mpsc::unbounded_channel::<JobKind>();
        let (events, _) = broadcast::channel::<ServerEvent>(256);
        let max_conc = config.load().scanning.job_concurrency.max(1);
        let semaphore = Arc::new(Semaphore::new(max_conc));

        let executor = Arc::new(Self {
            tx,
            events: events.clone(),
        });

        // Main job dispatch loop
        let worker_db = db.clone();
        let worker_cfg = config.clone();
        let worker_events = events.clone();
        let worker_shutdown = shutdown.clone();
        let worker_exec = executor.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = worker_shutdown.cancelled() => {
                        info!("async job executor shutting down");
                        break;
                    }
                    Some(job) = rx.recv() => {
                        let permit = match semaphore.clone().acquire_owned().await {
                            Ok(p) => p,
                            Err(_) => break,
                        };
                        let db = worker_db.clone();
                        let cfg = worker_cfg.clone();
                        let ev = worker_events.clone();
                        let exec = worker_exec.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            run_job(db, cfg, ev, exec, job).await;
                        });
                    }
                }
            }
        });

        // Daily cron scheduler
        let cron_cfg = config.clone();
        let cron_exec = executor.clone();
        let cron_shutdown = shutdown.clone();
        tokio::spawn(async move {
            loop {
                let expr = cron_cfg.load().scanning.daily_scan_cron.clone();
                let next_delay = Schedule::from_str(&expr)
                    .ok()
                    .and_then(|s| s.upcoming(Utc).next())
                    .and_then(|dt| (dt - Utc::now()).to_std().ok())
                    .unwrap_or(std::time::Duration::from_secs(86400));

                tokio::select! {
                    _ = cron_shutdown.cancelled() => break,
                    _ = tokio::time::sleep(next_delay) => {
                        info!("triggering scheduled daily library reconciliation scan");
                        cron_exec.enqueue(JobKind::FullScan);
                    }
                }
            }
        });

        executor
    }

    pub fn enqueue(&self, job: JobKind) {
        let _ = self.tx.send(job);
    }
}

async fn run_job(
    db: Database,
    config: Arc<ArcSwap<AppConfig>>,
    events: broadcast::Sender<ServerEvent>,
    exec: Arc<JobExecutor>,
    job: JobKind,
) {
    let cfg = config.load();
    match job {
        JobKind::FullScan => {
            let _ = events.send(ServerEvent::JobStarted { job: "full_scan".into() });
            match scan_all_folders(&db, &cfg).await {
                Ok(stats) => {
                    let msg = format!(
                        "Scanned {} files ({} updated, {} skipped, {} placeholders)",
                        stats.scanned_files, stats.updated_files, stats.skipped_unchanged, stats.placeholders_resolved
                    );
                    let _ = events.send(ServerEvent::JobCompleted {
                        job: "full_scan".into(),
                        message: msg,
                    });
                    let _ = events.send(ServerEvent::LibraryUpdated);
                    if cfg.features.deduplication {
                        exec.enqueue(JobKind::DedupPass);
                    }
                    if cfg.features.plugins {
                        exec.enqueue(JobKind::PluginEnrich);
                    }
                }
                Err(e) => {
                    error!(error = %e, "full scan failed");
                    let _ = events.send(ServerEvent::JobFailed {
                        job: "full_scan".into(),
                        error: e.to_string(),
                    });
                }
            }
        }
        JobKind::IncrementalPaths(paths) => {
            let snapshot = RescanSnapshot::for_all(&db).await.ok();
            let mut updated = 0usize;
            for p in paths {
                for folder in &cfg.paths.media_folders {
                    if let Ok(rel) = p.strip_prefix(&folder.path) {
                        if is_ignored_path(rel) {
                            continue;
                        }
                        let rel_str = rel.to_string_lossy().replace('\\', "/");
                        if !p.exists() {
                            let _ = sqlx::query(
                                "UPDATE media_files SET missing = 1, updated_at = datetime('now')
                                 WHERE media_folder_id = ? AND relative_path = ?",
                            )
                            .bind(&folder.id)
                            .bind(&rel_str)
                            .execute(&db.write)
                            .await;
                            updated += 1;
                        } else if is_placeholder_path(&p) {
                            if scan_placeholder_file(&db, &folder.id, &rel_str, &p).await.is_ok() {
                                updated += 1;
                            }
                        } else if AudioFormat::from_path(&p).is_some()
                            && scan_single_audio_file(&db, &cfg, &folder.id, &rel_str, &p, false)
                                .await
                                .is_ok()
                        {
                            updated += 1;
                        }
                    }
                }
            }
            if updated > 0 {
                if let Some(ref snap) = snapshot {
                    let _ = reconcile_after_rescan(&db, snap).await;
                }
                let _ = events.send(ServerEvent::LibraryUpdated);
                if cfg.features.plugins {
                    exec.enqueue(JobKind::PluginEnrich);
                }
            }
        }
        JobKind::PlaylistCollage(playlist_id) => {
            if let Err(e) = regenerate_playlist_collage(&db, &cfg, playlist_id).await {
                warn!(playlist_id, error = %e, "playlist collage generation failed");
            }
        }
        JobKind::EncodingRescan { track_ids, encoding } => {
            let _ = events.send(ServerEvent::JobStarted { job: "encoding_rescan".into() });
            let snapshot = RescanSnapshot::for_tracks(&db, &track_ids).await.ok();
            for tid in &track_ids {
                let row: Option<(i64, String, String)> = sqlx::query_as(
                    "SELECT mf.id, mf.media_folder_id, mf.relative_path
                     FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
                     WHERE t.id = ? AND mf.is_placeholder = 0",
                )
                .bind(tid)
                .fetch_optional(&db.read)
                .await
                .ok()
                .flatten();

                if let Some((mf_id, fid, rel)) = row {
                    let _ = sqlx::query("UPDATE media_files SET encoding_override = ? WHERE id = ?")
                        .bind(&encoding)
                        .bind(mf_id)
                        .execute(&db.write)
                        .await;
                    if let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == fid) {
                        let abs = folder.path.join(&rel);
                        let _ = scan_single_audio_file(&db, &cfg, &fid, &rel, &abs, true).await;
                    }
                }
            }
            if let Some(ref snap) = snapshot {
                let _ = reconcile_after_rescan(&db, snap).await;
            }
            let _ = events.send(ServerEvent::JobCompleted {
                job: "encoding_rescan".into(),
                message: format!("Re-scanned tracks using {encoding}"),
            });
            let _ = events.send(ServerEvent::LibraryUpdated);
        }
        JobKind::EntityRescan { entity_type, entity_id } => {
            let _ = events.send(ServerEvent::JobStarted { job: "entity_rescan".into() });
            let rows: Vec<(i64, i64, String, String)> = match entity_type.as_str() {
                "album" => sqlx::query_as(
                    "SELECT t.id, mf.id, mf.media_folder_id, mf.relative_path
                     FROM tracks t JOIN media_files mf ON mf.id = t.media_file_id
                     WHERE t.album_id = ? AND mf.is_placeholder = 0",
                )
                .bind(entity_id)
                .fetch_all(&db.read)
                .await
                .unwrap_or_default(),
                "artist" => sqlx::query_as(
                    "SELECT DISTINCT t.id, mf.id, mf.media_folder_id, mf.relative_path
                     FROM tracks t
                     JOIN media_files mf ON mf.id = t.media_file_id
                     LEFT JOIN albums al ON al.id = t.album_id
                     WHERE (t.artist_id = ? OR al.album_artist_id = ?) AND mf.is_placeholder = 0",
                )
                .bind(entity_id)
                .bind(entity_id)
                .fetch_all(&db.read)
                .await
                .unwrap_or_default(),
                _ => Vec::new(),
            };

            let initial_track_ids: Vec<i64> = rows.iter().map(|(tid, _, _, _)| *tid).collect();
            let snapshot = RescanSnapshot::for_tracks(&db, &initial_track_ids).await.ok();

            let mut rescanned = 0usize;
            let mut track_ids = Vec::with_capacity(rows.len());

            for (tid, mf_id, fid, rel) in rows {
                track_ids.push(tid);
                if let Some(folder) = cfg.paths.media_folders.iter().find(|f| f.id == fid) {
                    let abs = folder.path.join(&rel);
                    if !abs.exists() {
                        let _ = sqlx::query(
                            "UPDATE media_files SET missing = 1, updated_at = datetime('now') WHERE id = ?",
                        )
                        .bind(mf_id)
                        .execute(&db.write)
                        .await;
                    } else if scan_single_audio_file(&db, &cfg, &fid, &rel, &abs, true).await.is_ok() {
                        rescanned += 1;
                    }
                }
            }

            let surviving_entity_id = if let Some(ref snap) = snapshot {
                match reconcile_after_rescan(&db, snap).await {
                    Ok(reconcile) => match entity_type.as_str() {
                        "album" => reconcile
                            .album_redirects
                            .get(&entity_id)
                            .copied()
                            .unwrap_or(entity_id),
                        "artist" => reconcile
                            .artist_redirects
                            .get(&entity_id)
                            .copied()
                            .unwrap_or(entity_id),
                        _ => entity_id,
                    },
                    Err(_) => entity_id,
                }
            } else {
                entity_id
            };

            let mut enriched = 0usize;
            if cfg.features.plugins {
                // Strictly target ONLY the selected album or artist (never sibling albums or artists).
                let (al_vec, tr_vec, ar_vec) = match entity_type.as_str() {
                    "album" => (vec![surviving_entity_id], track_ids, Vec::new()),
                    "artist" => (Vec::new(), Vec::new(), vec![surviving_entity_id]),
                    _ => (Vec::new(), Vec::new(), Vec::new()),
                };
                match crate::plugins::run_enrichment_for_entities(&db, &cfg, &al_vec, &tr_vec, &ar_vec).await {
                    Ok(n) => enriched = n,
                    Err(e) => warn!(error = %e, "targeted plugin enrichment failed"),
                }
            }

            let msg = if enriched > 0 {
                format!("Re-scanned {rescanned} file(s) and ran {enriched} plugin update(s)")
            } else {
                format!("Re-scanned {rescanned} file(s)")
            };
            let _ = events.send(ServerEvent::JobCompleted {
                job: "entity_rescan".into(),
                message: msg,
            });
            let _ = events.send(ServerEvent::LibraryUpdated);
        }
        JobKind::WriteTags { track_ids } => {
            let _ = events.send(ServerEvent::JobStarted { job: "write_tags".into() });
            let total = track_ids.len().max(1);
            let mut ok_count = 0usize;
            for (idx, tid) in track_ids.iter().enumerate() {
                if let Err(e) = write_displayed_tags_for_track(&db, &cfg, *tid).await {
                    warn!(track_id = tid, error = %e, "failed to write UTF-8 tags");
                } else {
                    ok_count += 1;
                }
                let _ = events.send(ServerEvent::JobProgress {
                    job: "write_tags".into(),
                    progress: (idx + 1) as f32 / total as f32,
                    message: format!("Wrote {ok_count}/{total} files"),
                });
            }
            let _ = events.send(ServerEvent::JobCompleted {
                job: "write_tags".into(),
                message: format!("Wrote UTF-8 tags to {ok_count}/{total} tracks"),
            });
            let _ = events.send(ServerEvent::LibraryUpdated);
        }
        JobKind::DedupPass => {
            if cfg.features.deduplication {
                let _ = events.send(ServerEvent::JobStarted { job: "dedup_pass".into() });
                match crate::dedup::detect_duplicates(&db, &cfg).await {
                    Ok(n) => {
                        let _ = events.send(ServerEvent::JobCompleted {
                            job: "dedup_pass".into(),
                            message: format!("Detected {n} new duplicate group(s)"),
                        });
                        if n > 0 {
                            let _ = events.send(ServerEvent::LibraryUpdated);
                        }
                    }
                    Err(e) => {
                        warn!(error = %e, "dedup pass failed");
                    }
                }
            }
        }
        JobKind::PluginEnrich => {
            if cfg.features.plugins {
                let _ = events.send(ServerEvent::JobStarted { job: "plugin_enrich".into() });
                match crate::plugins::run_enrichment_pass(&db, &cfg).await {
                    Ok(n) => {
                        let _ = events.send(ServerEvent::JobCompleted {
                            job: "plugin_enrich".into(),
                            message: format!("Enriched {n} entities via plugins"),
                        });
                        if n > 0 {
                            let _ = events.send(ServerEvent::LibraryUpdated);
                        }
                    }
                    Err(e) => {
                        warn!(error = %e, "plugin enrichment failed");
                    }
                }
            }
        }
        JobKind::DbMaintenance => {
            let _ = db.checkpoint_wal().await;
        }
    }
}

pub async fn regenerate_playlist_collage(
    db: &Database,
    cfg: &AppConfig,
    playlist_id: i64,
) -> anyhow::Result<()> {
    // Do not regenerate or overwrite art when a custom playlist image is set.
    let custom_art: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT override_art_id FROM playlists WHERE id = ?")
            .bind(playlist_id)
            .fetch_optional(&db.read)
            .await?;
    if custom_art.and_then(|(id,)| id).is_some() {
        return Ok(());
    }

    // Select up to 7 distinct art paths ordered by track stream_count DESC, then playlist position ASC
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT DISTINCT
            COALESCE(t.override_art_id, t.art_id, al.override_art_id, al.art_id) AS aid,
            aa.original_path
         FROM playlist_tracks pt
         JOIN tracks t ON t.id = pt.track_id
         LEFT JOIN albums al ON al.id = t.album_id
         JOIN art_assets aa ON aa.id = COALESCE(t.override_art_id, t.art_id, al.override_art_id, al.art_id)
         WHERE pt.playlist_id = ?
         ORDER BY t.stream_count DESC, pt.position ASC
         LIMIT 7",
    )
    .bind(playlist_id)
    .fetch_all(&db.read)
    .await?;

    let key = rows
        .iter()
        .map(|(id, _)| id.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let existing_key: Option<(Option<String>,)> =
        sqlx::query_as("SELECT collage_key FROM playlists WHERE id = ?")
            .bind(playlist_id)
            .fetch_optional(&db.read)
            .await?;

    if existing_key.and_then(|(k,)| k).as_deref() == Some(key.as_str()) {
        return Ok(());
    }

    let paths: Vec<&Path> = rows.iter().map(|(_, p)| Path::new(p)).collect();
    if let Some(jpeg_bytes) = build_playlist_collage(&paths)? {
        let art_id = store_art_asset(
            db,
            &cfg.paths.art_cache_dir,
            &jpeg_bytes,
            "image/jpeg",
            "collage",
        )
        .await?;
        sqlx::query(
            "UPDATE playlists SET art_id = ?, collage_key = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(art_id)
        .bind(&key)
        .bind(playlist_id)
        .execute(&db.write)
        .await?;
    }
    Ok(())
}

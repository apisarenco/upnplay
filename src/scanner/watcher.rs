use crate::config::AppConfig;
use crate::jobs::{JobExecutor, JobKind};
use arc_swap::ArcSwap;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// Spawns a live filesystem watcher (`inotify` on Linux) for all configured media folders.
/// Debounces events so partially copied files settle before triggering incremental scans.
pub fn spawn_media_watcher(
    config: Arc<ArcSwap<AppConfig>>,
    jobs: Arc<JobExecutor>,
    shutdown: CancellationToken,
) {
    tokio::spawn(async move {
        let cfg = config.load();
        if !cfg.features.inotify || cfg.paths.media_folders.is_empty() {
            return;
        }

        let (tx, mut rx) = mpsc::channel::<PathBuf>(512);
        let mut watcher: RecommendedWatcher = match notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                let interesting = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                );
                if interesting {
                    for p in event.paths {
                        let _ = tx.try_send(p);
                    }
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                warn!(error = %e, "failed to initialize filesystem watcher; falling back to scheduled scans");
                return;
            }
        };

        for folder in &cfg.paths.media_folders {
            if folder.path.exists() {
                if let Err(e) = watcher.watch(&folder.path, RecursiveMode::Recursive) {
                    warn!(
                        folder = %folder.path.display(),
                        error = %e,
                        "failed to watch media folder (inotify watch limit or unsupported FS)"
                    );
                } else {
                    info!(folder = %folder.path.display(), "watching media folder for live changes");
                }
            }
        }

        let mut pending: HashSet<PathBuf> = HashSet::new();
        let debounce = Duration::from_millis(cfg.scanning.inotify_debounce_ms.max(250));
        let mut interval = tokio::time::interval(debounce);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => {
                    info!("stopping filesystem watcher");
                    break;
                }
                Some(path) = rx.recv() => {
                    pending.insert(path);
                }
                _ = interval.tick() => {
                    if !pending.is_empty() {
                        let batch: Vec<PathBuf> = pending.drain().collect();
                        jobs.enqueue(JobKind::IncrementalPaths(batch));
                    }
                }
            }
        }
    });
}

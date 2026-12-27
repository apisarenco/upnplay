use crate::auth::warn_if_cleartext_passwords;
use crate::config::AppConfig;
use arc_swap::ArcSwap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

/// Spawns OS signal listeners:
/// - SIGHUP: hot-reloads reloadable YAML config into `ArcSwap<AppConfig>`.
/// - SIGINT / SIGTERM: triggers graceful shutdown via `CancellationToken`.
pub fn spawn_signal_handlers(
    config_path: PathBuf,
    config: Arc<ArcSwap<AppConfig>>,
    shutdown: CancellationToken,
) {
    #[cfg(unix)]
    {
        let reload_cfg = config.clone();
        let reload_shutdown = shutdown.clone();
        tokio::spawn(async move {
            use tokio::signal::unix::{SignalKind, signal};
            let Ok(mut sighup) = signal(SignalKind::hangup()) else {
                error!("failed to install SIGHUP handler");
                return;
            };
            loop {
                tokio::select! {
                    _ = reload_shutdown.cancelled() => break,
                    _ = sighup.recv() => {
                        info!("received SIGHUP; reloading config from {}", config_path.display());
                        match AppConfig::load(&config_path) {
                            Ok(new_cfg) => {
                                let old = reload_cfg.load();
                                if old.server.listen_ip != new_cfg.server.listen_ip
                                    || old.server.http_port != new_cfg.server.http_port
                                    || old.paths.db_path != new_cfg.paths.db_path
                                {
                                    warn!("listen_ip, http_port, or db_path changed in config; restart required for those settings to take effect");
                                }
                                warn_if_cleartext_passwords(&new_cfg);
                                reload_cfg.store(Arc::new(new_cfg));
                                info!("configuration reloaded successfully");
                            }
                            Err(err) => {
                                error!("failed to reload config on SIGHUP: {err:#}");
                            }
                        }
                    }
                }
            }
        });

        let term_shutdown = shutdown.clone();
        tokio::spawn(async move {
            use tokio::signal::unix::{SignalKind, signal};
            let mut sigterm = signal(SignalKind::terminate()).ok();
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    info!("received SIGINT; initiating graceful shutdown");
                }
                _ = async {
                    if let Some(ref mut s) = sigterm {
                        s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    info!("received SIGTERM; initiating graceful shutdown");
                }
            }
            term_shutdown.cancel();
        });
    }

    #[cfg(not(unix))]
    {
        let term_shutdown = shutdown.clone();
        tokio::spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            info!("received Ctrl+C; initiating graceful shutdown");
            term_shutdown.cancel();
        });
    }
}

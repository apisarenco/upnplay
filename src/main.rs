use anyhow::{Result, bail};
use arc_swap::ArcSwap;
use clap::{Parser, Subcommand};
use upnplay::api::external::LoginRateLimiter;
use upnplay::api::{AppState, build_api_router, build_api_router_with_external};
use upnplay::auth::{hash_password, warn_if_cleartext_passwords};
use upnplay::config::AppConfig;
use upnplay::db::Database;
use upnplay::jobs::{JobExecutor, JobKind};
use upnplay::scanner::watcher::spawn_media_watcher;
use upnplay::signals::spawn_signal_handlers;
use upnplay::upnp::control_point::ControlPoint;
use upnplay::upnp::ssdp::spawn_ssdp_service;
use std::io::{self, IsTerminal, Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "upnplay",
    version,
    about = "Rust-based, music-focused UPnP/DLNA server and web streaming application"
)]
struct Cli {
    /// Path to YAML configuration file
    #[arg(short, long, global = true, default_value = "config.yaml")]
    config: PathBuf,

    /// Generate an Argon2id password hash (interactive hidden prompt, or read from stdin when piped)
    #[arg(long)]
    hash_password: bool,

    /// Validate the configuration file and exit
    #[arg(long)]
    check_config: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Generate a PHC Argon2id password hash for config.yaml
    HashPassword {
        /// Read password from stdin instead of prompting interactively
        #[arg(long)]
        stdin: bool,
    },
    /// Validate the YAML configuration file and print a summary
    CheckConfig,
}

fn run_hash_password(force_stdin: bool) -> Result<()> {
    let stdin = io::stdin();
    let password = if force_stdin || !stdin.is_terminal() {
        let mut buf = String::new();
        stdin.lock().read_to_string(&mut buf)?;
        let stripped = buf
            .strip_suffix("\r\n")
            .or_else(|| buf.strip_suffix('\n'))
            .unwrap_or(&buf);
        stripped.to_string()
    } else {
        let first = rpassword::prompt_password("Password: ")?;
        if first.is_empty() {
            bail!("password cannot be empty");
        }
        let confirm = rpassword::prompt_password("Confirm password: ")?;
        if first != confirm {
            bail!("passwords do not match");
        }
        first
    };

    if password.is_empty() {
        bail!("password cannot be empty");
    }

    let hash = hash_password(&password)?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{hash}")?;
    Ok(())
}

fn run_check_config(config_path: &PathBuf) -> Result<()> {
    let cfg = AppConfig::load(config_path)?;
    let users = cfg.effective_users();
    println!("Config OK: {}", config_path.display());
    println!(
        "  Listen: {}:{} ({})",
        cfg.server.listen_ip, cfg.server.http_port, cfg.server.friendly_name
    );
    if let Some(ext_port) = cfg.server.external_http_port {
        println!(
            "  External listen: {}:{} (all requests treated as external)",
            cfg.server.listen_ip, ext_port
        );
    }
    if !cfg.external_access.headers.is_empty() {
        println!(
            "  External header rules: {}",
            cfg.external_access.headers.len()
        );
        for rule in &cfg.external_access.headers {
            match &rule.value {
                Some(v) => println!("    - {}: {}", rule.name, v),
                None => println!("    - {} (any non-empty value)", rule.name),
            }
        }
    }
    println!("  Media folders: {}", cfg.paths.media_folders.len());
    for mf in &cfg.paths.media_folders {
        println!("    - {}: {}", mf.id, mf.path.display());
    }
    println!("  Users: {} (+ anonymous)", users.len());
    for u in &users {
        let pw_kind = if u.password.starts_with("$argon2") {
            "argon2"
        } else if u.password.is_empty() {
            "empty"
        } else {
            "cleartext"
        };
        println!(
            "    - {} (role={}, password={}, include={}, exclude={})",
            u.username,
            u.role.as_str(),
            pw_kind,
            u.include_paths.len(),
            u.exclude_paths.len()
        );
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    if cli.hash_password {
        return run_hash_password(false);
    }
    if cli.check_config {
        return run_check_config(&cli.config);
    }
    if let Some(cmd) = cli.command {
        return match cmd {
            Command::HashPassword { stdin } => run_hash_password(stdin),
            Command::CheckConfig => run_check_config(&cli.config),
        };
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = if cli.config.exists() {
        AppConfig::load(&cli.config)?
    } else {
        info!(
            "config file {} not found; using defaults",
            cli.config.display()
        );
        let mut c = AppConfig::default();
        c.apply_env_overrides();
        c
    };

    warn_if_cleartext_passwords(&cfg);
    if cfg.has_external_access_configured() && cfg.effective_users().is_empty() {
        warn!(
            "external access is configured, but no users are defined in config.yaml; external clients will be unable to sign in"
        );
    }

    let db = Database::connect(&cfg.paths.db_path).await?;
    let udn = db.get_or_create_udn(cfg.server.udn.as_deref()).await?;
    let bind_addr: SocketAddr = format!("{}:{}", cfg.server.listen_ip, cfg.server.http_port).parse()?;
    let external_bind_addr: Option<SocketAddr> = match cfg.server.external_http_port {
        Some(port) if port != cfg.server.http_port => {
            Some(format!("{}:{}", cfg.server.listen_ip, port).parse()?)
        }
        Some(port) => {
            warn!(
                port = port,
                "server.external_http_port equals server.http_port; ignoring duplicate external listener"
            );
            None
        }
        None => None,
    };
    let has_media = !cfg.paths.media_folders.is_empty();

    let shared_cfg = Arc::new(ArcSwap::from_pointee(cfg));
    let shutdown = CancellationToken::new();
    spawn_signal_handlers(cli.config, shared_cfg.clone(), shutdown.clone());

    let jobs = JobExecutor::start(db.clone(), shared_cfg.clone(), shutdown.clone());
    spawn_media_watcher(shared_cfg.clone(), jobs.clone(), shutdown.clone());

    let control_point = ControlPoint::new();
    spawn_ssdp_service(
        shared_cfg.clone(),
        udn.clone(),
        control_point.clone(),
        shutdown.clone(),
    );

    if has_media {
        jobs.enqueue(JobKind::FullScan);
    }

    let state = AppState {
        db: db.clone(),
        config: shared_cfg,
        jobs,
        control_point,
        udn: udn.clone(),
        login_limiter: Arc::new(LoginRateLimiter::new()),
        stream_tracker: Arc::new(upnplay::api::stream::StreamTracker::new()),
    };

    let app = build_api_router(state.clone());
    let listener = TcpListener::bind(bind_addr).await?;
    info!(addr = %bind_addr, udn = %udn, "UPnPlay listening");

    if let Some(ext_addr) = external_bind_addr {
        let ext_app = build_api_router_with_external(state, true);
        let ext_listener = TcpListener::bind(ext_addr).await?;
        info!(addr = %ext_addr, "UPnPlay external-only listener active");

        let main_shutdown = shutdown.clone();
        let ext_shutdown = shutdown.clone();
        let main_fut = async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    main_shutdown.cancelled().await;
                })
                .await
        };
        let ext_fut = async move {
            axum::serve(ext_listener, ext_app)
                .with_graceful_shutdown(async move {
                    ext_shutdown.cancelled().await;
                })
                .await
        };
        tokio::try_join!(main_fut, ext_fut)?;
    } else {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                shutdown.cancelled().await;
            })
            .await?;
    }

    db.checkpoint_wal().await?;
    info!("UPnPlay shutdown complete");
    Ok(())
}

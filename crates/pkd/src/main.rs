//! `pkd`: the PortKiller daemon
//!
//! Owns the truth about this machine's ports. Shells, the `pk` CLI and
//! extensions are clients; see `portkiller-proto` for the protocol.

// Release builds run without a console window when Task Scheduler starts
// them at logon; `pk daemon start` still captures output through redirected
// handles
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod compare;
mod config;
mod daemon;
mod handlers;
mod kill;
mod machines;
mod routes;
mod rules;
mod scanloop;
mod server;

use anyhow::Result;
use clap::Parser;
use portkiller_proto::endpoint::{Endpoint, config_dir, state_dir};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "pkd", version, about = "PortKiller daemon")]
struct Args {
    /// Socket path (named pipe name on Windows)
    #[arg(long, env = "PORTKILLER_SOCKET")]
    socket: Option<String>,

    /// SQLite database for history and the activity log
    #[arg(long, env = "PORTKILLER_DB")]
    db: Option<PathBuf>,

    /// Settings file
    #[arg(long, env = "PORTKILLER_CONFIG")]
    config: Option<PathBuf>,

    /// Append logs to this file instead of stderr (login items without a
    /// console use it)
    #[arg(long)]
    log_file: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let logs = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("PK_LOG").unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false);
    match &args.log_file {
        Some(path) => {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            logs.with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .init();
        }
        None => logs.init(),
    }

    let endpoint = match args.socket {
        Some(s) if cfg!(windows) => Endpoint::Pipe(s),
        Some(s) => Endpoint::Path(s.into()),
        None => Endpoint::default_for_user(),
    };
    let db = args.db.unwrap_or_else(|| state_dir().join("history.db"));
    let config_path = args
        .config
        .unwrap_or_else(|| config_dir().join("config.toml"));

    let config = config::load(&config_path)?;
    let store = portkiller_store::Store::open(&db)?;
    let daemon = daemon::Daemon::new(
        daemon::Paths {
            endpoint: endpoint.display(),
            database: db,
            config: config_path,
        },
        config,
        store,
    )?;

    let listener = server::bind(&endpoint).await?;
    tracing::info!(endpoint = %endpoint.display(), version = portkiller_core::VERSION, "pkd listening");

    // Baseline before accepting calls, so the first `pk ls` is never empty
    if let Err(e) = scanloop::scan_once(&daemon).await {
        tracing::warn!(error = %e, "initial scan failed");
    }

    let scan = tokio::spawn(scanloop::run(daemon.clone()));
    let rules = tokio::spawn(rules::run(daemon.clone()));
    let serve = tokio::spawn(server::serve(daemon.clone(), listener));

    tokio::select! {
        _ = shutdown_signal() => tracing::info!("shutting down"),
        _ = daemon.shutdown.notified() => tracing::info!("shutdown requested"),
    }
    daemon.shutdown.notify_waiters();
    daemon.routes.stop_all("pkd stopped").await;
    let _ = tokio::join!(scan, rules, serve);
    if let Endpoint::Path(path) = &endpoint {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

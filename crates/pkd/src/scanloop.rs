//! The adaptive scan loop
//!
//! Scans fast right after something changed and backs off while nothing does
//! (5 s → 30 s by default). Ports under `compare.watch` force a 1 s cadence.
//! Each scan diffs against the last one, records events and samples, runs
//! automations, and pushes the new inventory to subscribers.

use crate::daemon::Daemon;
use crate::rules;
use portkiller_core::traffic::{self, Bytes};
use portkiller_core::{Event, EventKind, Inventory, Snapshot, docker, events, inventory, now_ms};
use portkiller_proto::{Sample, methods::notify};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

const WATCH_INTERVAL_MS: u64 = 1_000;
const PRUNE_EVERY_MS: u64 = 60 * 60 * 1_000;
/// How long a kill suppresses the matching `closed` events
const KILLING_TTL_MS: u64 = 60_000;

pub async fn run(daemon: Arc<Daemon>) {
    let mut last_prune = 0;
    loop {
        match scan_once(&daemon).await {
            Ok(changes) => adapt_interval(&daemon, changes),
            Err(e) => tracing::warn!(error = %e, "scan failed"),
        }

        if now_ms() - last_prune > PRUNE_EVERY_MS {
            last_prune = now_ms();
            prune(&daemon).await;
        }

        let wait = Duration::from_millis(daemon.interval_ms());
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = daemon.wake.notified() => {}
            _ = daemon.shutdown.notified() => return,
        }
    }
}

/// Scan, diff, record. Returns how many listeners changed.
pub async fn scan_once(daemon: &Arc<Daemon>) -> anyhow::Result<usize> {
    let use_docker = daemon.config.read().await.scan.docker;
    let worker = daemon.clone();
    let (snapshot, inventory, bytes, clashes) = tokio::task::spawn_blocking(move || {
        let containers = if use_docker {
            docker::containers()
        } else {
            Vec::new()
        };
        let mut state = worker.scan.lock().unwrap();
        #[allow(unused_mut)]
        let mut snapshot = state.scanner.scan()?;
        // Other users' and root's sockets come without an owner; the
        // privileged helper, when installed, knows them
        #[cfg(unix)]
        if snapshot.listeners.iter().any(|l| l.pid.is_none()) {
            if let Some(full) = crate::helper::ask(&crate::helper::socket_path()) {
                snapshot.fill_owners(&full);
            }
        }
        let inventory = inventory::build(&snapshot, &containers, &mut state.projects);
        let ports: Vec<u16> = snapshot.listeners.iter().map(|l| l.port).collect();
        // Windows counts bytes only for administrators: ask the helper
        #[cfg(windows)]
        let conns = traffic::read().or_else(crate::helper::ask_traffic);
        #[cfg(not(windows))]
        let conns = traffic::read();
        let bytes = conns
            .map(|conns| state.traffic.update(&conns, &ports))
            .unwrap_or_default();
        // Who just failed to listen on a taken port (the Linux helper)
        #[cfg(target_os = "linux")]
        let clashes = crate::helper::ask_clashes(&crate::helper::socket_path())
            .map(|c| state.clashes.events(&c, &snapshot, worker.started_at))
            .unwrap_or_default();
        #[cfg(not(target_os = "linux"))]
        let clashes: Vec<Event> = Vec::new();
        anyhow::Ok((snapshot, inventory, bytes, clashes))
    })
    .await??;

    let previous = std::mem::replace(&mut *daemon.snapshot.write().await, snapshot.clone());
    let previous_inventory =
        std::mem::replace(&mut *daemon.inventory.write().await, inventory.clone());

    // The very first scan is the baseline, not "everything just opened"
    let changes = if previous.taken_at == 0 {
        Vec::new()
    } else {
        attribute(
            events::diff(&previous, &snapshot),
            &previous_inventory,
            &inventory,
        )
    };
    let changes = daemon.debounce.lock().unwrap().filter(changes, &snapshot);
    let changes = drop_own_kills(daemon, changes);
    let mut changes = drop_helper_ports(daemon, changes);
    changes.extend(attribute(clashes, &inventory, &inventory));
    let recorded: Vec<Event> = changes.into_iter().map(|e| daemon.record(e)).collect();

    store_samples(daemon, &snapshot, &inventory, &bytes);
    daemon.publish(notify::INVENTORY, &inventory);
    rules::on_events(daemon, &recorded).await;
    Ok(recorded.len())
}

/// A port we closed by killing its owner already has a `killed` event
fn drop_own_kills(daemon: &Daemon, events: Vec<Event>) -> Vec<Event> {
    let mut killing = daemon.killing.lock().unwrap();
    let now = now_ms();
    killing.retain(|_, since| now - *since < KILLING_TTL_MS);
    events
        .into_iter()
        .filter(|e| {
            let ours =
                e.kind == EventKind::Closed && e.pid.is_some_and(|p| killing.contains_key(&p));
            !ours
        })
        .collect()
}

/// Ports our route processes open for themselves (cloudflared's metrics)
fn drop_helper_ports(daemon: &Daemon, events: Vec<Event>) -> Vec<Event> {
    let mut helpers = daemon.helpers.lock().unwrap();
    let now = now_ms();
    helpers.retain(|_, (_, exited)| *exited == u64::MAX || now - *exited < KILLING_TTL_MS);
    events
        .into_iter()
        .filter(|e| {
            let plumbing = matches!(e.kind, EventKind::Opened | EventKind::Closed)
                && e.pid
                    .and_then(|p| helpers.get(&p))
                    .is_some_and(|(serves, _)| e.port != Some(*serves));
            !plumbing
        })
        .collect()
}

/// Fill in project ids: closed ports from the inventory they were last seen in
fn attribute(mut events: Vec<Event>, before: &Inventory, now: &Inventory) -> Vec<Event> {
    for e in &mut events {
        let inventory = if e.kind == EventKind::Closed {
            before
        } else {
            now
        };
        if let Some(port) = e.port {
            e.project_id = inventory
                .service_on_port(port)
                .and_then(|s| s.project_id.clone());
        }
    }
    events
}

/// One sample per listening port, using the service's totals so a port served
/// by a process tree reports the whole tree
fn store_samples(
    daemon: &Daemon,
    snapshot: &Snapshot,
    inventory: &Inventory,
    bytes: &HashMap<u16, Bytes>,
) {
    let mut ports: Vec<u16> = snapshot.listeners.iter().map(|l| l.port).collect();
    ports.sort_unstable();
    ports.dedup();

    let samples: Vec<Sample> = ports
        .into_iter()
        .filter_map(|port| {
            let Bytes {
                bytes_in,
                bytes_out,
            } = bytes.get(&port).copied().unwrap_or_default();
            if let Some(s) = inventory.service_on_port(port) {
                if s.pid.is_some() {
                    return Some(Sample {
                        at: snapshot.taken_at,
                        port,
                        pid: s.pid,
                        cpu_percent: s.cpu_percent,
                        rss_bytes: s.rss_bytes,
                        connections: snapshot
                            .on_port(port)
                            .map(|l| l.connections)
                            .max()
                            .unwrap_or(0),
                        bytes_in,
                        bytes_out,
                    });
                }
            }
            let listener = snapshot.on_port(port).next()?;
            let process = listener.pid.and_then(|p| snapshot.process(p));
            Some(Sample {
                at: snapshot.taken_at,
                port,
                pid: listener.pid,
                cpu_percent: process.map(|p| p.cpu_percent).unwrap_or(0.0),
                rss_bytes: process.map(|p| p.rss_bytes).unwrap_or(0),
                connections: listener.connections,
                bytes_in,
                bytes_out,
            })
        })
        .collect();

    if let Err(e) = daemon.store.lock().unwrap().insert_samples(&samples) {
        tracing::warn!(error = %e, "failed to store samples");
    }
}

fn adapt_interval(daemon: &Daemon, changes: usize) {
    let now = now_ms();
    let watching = {
        let mut watched = daemon.watched.lock().unwrap();
        watched.retain(|_, until| *until > now);
        !watched.is_empty()
    };
    let (min, max) = {
        // try_read: never block the loop on a config write
        match daemon.config.try_read() {
            Ok(c) => (
                c.scan.min_interval_ms,
                c.scan.max_interval_ms.max(c.scan.min_interval_ms),
            ),
            Err(_) => (5_000, 30_000),
        }
    };
    let next = if watching {
        WATCH_INTERVAL_MS
    } else if changes > 0 {
        min
    } else {
        ((daemon.interval_ms() as f64 * 1.5) as u64).clamp(min, max)
    };
    daemon.interval_ms.store(next, Ordering::Relaxed);
}

async fn prune(daemon: &Daemon) {
    let days = daemon.config.read().await.history.retention_days.max(1) as u64;
    let before = now_ms().saturating_sub(days * 24 * 60 * 60 * 1_000);
    match daemon.store.lock().unwrap().prune(before) {
        Ok(n) if n > 0 => tracing::info!(rows = n, "pruned history"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "prune failed"),
    }
}

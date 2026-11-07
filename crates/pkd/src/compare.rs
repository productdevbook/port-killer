//! Passive comparison of running services
//!
//! PortKiller never generates load. Your own tools (k6, wrk, a browser, a
//! test suite) hit the ports; we sample each one every second and report.

use crate::daemon::Daemon;
use portkiller_core::{Runtime, now_ms};
use portkiller_proto::{CompareQuery, CompareReport, CompareRow, CompareWatch, RpcError, Stat};
use std::sync::Arc;
use std::time::Duration;

pub const MAX_PORTS: usize = 8;
pub const MAX_DURATION_MS: u64 = 60 * 60 * 1_000;

pub async fn watch(daemon: &Arc<Daemon>, w: CompareWatch) -> Result<CompareReport, RpcError> {
    validate(&w.ports)?;
    if w.duration_ms == 0 || w.duration_ms > MAX_DURATION_MS {
        return Err(RpcError::invalid_params(
            "duration must be between 1 ms and 1 h",
        ));
    }
    let since = now_ms();
    let until = since + w.duration_ms;
    {
        let mut watched = daemon.watched.lock().unwrap();
        for &p in &w.ports {
            let e = watched.entry(p).or_default();
            *e = (*e).max(until);
        }
    }
    daemon
        .interval_ms
        .store(1_000, std::sync::atomic::Ordering::Relaxed);
    daemon.wake.notify_one();

    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(w.duration_ms)) => {}
        _ = daemon.shutdown.notified() => {}
    }
    report(
        daemon,
        CompareQuery {
            ports: w.ports,
            since,
            until: Some(now_ms()),
        },
    )
    .await
}

pub async fn report(daemon: &Daemon, q: CompareQuery) -> Result<CompareReport, RpcError> {
    validate(&q.ports)?;
    let until = q.until.unwrap_or_else(now_ms);
    let inventory = daemon.inventory.read().await.clone();

    let mut rows = Vec::with_capacity(q.ports.len());
    for port in q.ports {
        let samples = daemon
            .store
            .lock()
            .unwrap()
            .samples(port, q.since, until)
            .map_err(RpcError::internal)?;
        let service = inventory.service_on_port(port);
        let col = |f: fn(&portkiller_proto::Sample) -> f64| -> Vec<f64> {
            samples.iter().map(f).collect()
        };
        rows.push(CompareRow {
            port,
            service: service.map(|s| s.name.clone()),
            project: service
                .and_then(|s| s.project_id.as_deref())
                .and_then(|id| inventory.project(id))
                .map(|p| p.name.clone()),
            runtime: service.map(|s| s.runtime).unwrap_or(Runtime::Unknown),
            samples: samples.len() as u32,
            cpu_percent: Stat::of(&col(|s| f64::from(s.cpu_percent))),
            rss_bytes: Stat::of(&col(|s| s.rss_bytes as f64)),
            connections: Stat::of(&col(|s| f64::from(s.connections))),
            restarts: restarts(samples.iter().map(|s| s.pid)),
            bytes_in: samples.iter().map(|s| s.bytes_in).sum(),
            bytes_out: samples.iter().map(|s| s.bytes_out).sum(),
        });
    }
    Ok(CompareReport {
        since: q.since,
        until,
        rows,
    })
}

fn validate(ports: &[u16]) -> Result<(), RpcError> {
    if ports.len() < 2 {
        return Err(RpcError::invalid_params("compare needs at least two ports"));
    }
    if ports.len() > MAX_PORTS {
        return Err(RpcError::invalid_params(format!(
            "compare at most {MAX_PORTS} ports"
        )));
    }
    Ok(())
}

/// How often the owning PID changed, ignoring gaps where nothing listened
fn restarts(pids: impl Iterator<Item = Option<u32>>) -> u32 {
    let mut last = None;
    let mut count = 0;
    for pid in pids.flatten() {
        if last.is_some_and(|l| l != pid) {
            count += 1;
        }
        last = Some(pid);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_pid_changes_as_restarts() {
        let pids = [Some(1), Some(1), None, Some(2), Some(2), Some(3)];
        assert_eq!(restarts(pids.into_iter()), 2);
        assert_eq!(restarts([None, None].into_iter()), 0);
    }

    #[test]
    fn rejects_single_port() {
        assert!(validate(&[3000]).is_err());
        assert!(validate(&[3000, 3001]).is_ok());
    }
}

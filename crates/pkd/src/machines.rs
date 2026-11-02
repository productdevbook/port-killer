//! Remote machines: their inventory over SSH, on demand
//!
//! Each look runs `pk services --json` on the remote (see
//! `portkiller_proto::remote`), all machines in parallel with a timeout, so
//! one unreachable box never holds up the rest.

use crate::daemon::Daemon;
use portkiller_core::{Inventory, now_ms};
use portkiller_proto::{Machine, MachineStatus, remote};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use tokio::process::Command;

const TIMEOUT: Duration = Duration::from_secs(15);

pub async fn list(daemon: &Daemon) -> Vec<MachineStatus> {
    let machines = daemon.config.read().await.machines.clone();
    let mut tasks = tokio::task::JoinSet::new();
    for (i, m) in machines.into_iter().enumerate() {
        tasks.spawn(async move { (i, look(m).await) });
    }
    let mut out: Vec<(usize, MachineStatus)> = tasks.join_all().await;
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, s)| s).collect()
}

async fn look(machine: Machine) -> MachineStatus {
    let result = tokio::time::timeout(TIMEOUT, inventory(&machine.ssh)).await;
    let (inventory, error) = match result {
        Ok(Ok(inv)) => (Some(inv), None),
        Ok(Err(e)) => (None, Some(e.to_string())),
        Err(_) => (None, Some("timed out".into())),
    };
    MachineStatus {
        name: machine.name,
        ssh: machine.ssh,
        checked_at: now_ms(),
        inventory,
        error,
    }
}

async fn inventory(target: &str) -> anyhow::Result<Inventory> {
    let shell = shell(target).await?;
    let out = Command::new("ssh")
        .args(remote::ssh_args(
            target,
            shell,
            &["services".into(), "--json".into()],
            false,
        ))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty());
        anyhow::bail!(
            "{}",
            last.map(str::trim)
                .unwrap_or("ssh failed")
                .trim_start_matches("pk: ")
        );
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

/// Which shell the remote runs commands in, probed once per target
async fn shell(target: &str) -> anyhow::Result<remote::Shell> {
    static KNOWN: Mutex<BTreeMap<String, remote::Shell>> = Mutex::new(BTreeMap::new());
    if let Some(s) = KNOWN.lock().unwrap().get(target) {
        return Ok(*s);
    }
    let out = Command::new("ssh")
        .args(remote::probe_args(target))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty());
        anyhow::bail!("{}", last.map(str::trim).unwrap_or("ssh failed"));
    }
    let shell = remote::Shell::from_probe(&String::from_utf8_lossy(&out.stdout));
    KNOWN.lock().unwrap().insert(target.to_string(), shell);
    Ok(shell)
}

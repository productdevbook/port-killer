//! Remote machines over SSH
//!
//! When the remote runs its own `pkd`, a long-lived `ssh <host> pk bridge`
//! relays our JSON-RPC to it: we subscribe to its inventory and keep the
//! latest copy, so `machines.list` answers at once and shells get a
//! `machine` notification on every change. Without a remote daemon each
//! look runs `pk services --json` there instead (see
//! `portkiller_proto::remote`), all machines in parallel with a timeout, so
//! one unreachable box never holds up the rest.

use crate::daemon::Daemon;
use portkiller_core::{Inventory, now_ms};
use portkiller_proto::client::Client;
use portkiller_proto::methods::{self as m, notify};
use portkiller_proto::{Machine, MachineStatus, Subscribe, Topic, remote};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::process::Command;

const TIMEOUT: Duration = Duration::from_secs(15);
/// How often the set of links is matched against `config.machines`
const RECONCILE: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// Latest inventory per linked machine, keyed by its ssh target, and the
/// last polled status of the others
#[derive(Default)]
pub struct Links {
    live: Mutex<BTreeMap<String, (Inventory, u64)>>,
    polled: Mutex<BTreeMap<String, MachineStatus>>,
}

impl Links {
    fn get(&self, ssh: &str) -> Option<(Inventory, u64)> {
        self.live.lock().unwrap().get(ssh).cloned()
    }

    fn set(&self, ssh: &str, inventory: Inventory) {
        self.live
            .lock()
            .unwrap()
            .insert(ssh.to_string(), (inventory, now_ms()));
    }

    fn forget(&self, ssh: &str) {
        self.live.lock().unwrap().remove(ssh);
    }

    fn polled(&self, ssh: &str) -> Option<MachineStatus> {
        self.polled.lock().unwrap().get(ssh).cloned()
    }

    fn set_polled(&self, status: MachineStatus) {
        self.polled
            .lock()
            .unwrap()
            .insert(status.ssh.clone(), status);
    }

    fn forget_all(&self, ssh: &str) {
        self.forget(ssh);
        self.polled.lock().unwrap().remove(ssh);
    }
}

/// Keep one link per configured machine, following config changes
pub async fn run(daemon: Arc<Daemon>) {
    let mut tasks: HashMap<(String, String), tokio::task::JoinHandle<()>> = HashMap::new();
    loop {
        let wanted = daemon.config.read().await.machines.clone();
        tasks.retain(|(name, ssh), task| {
            let keep = wanted.iter().any(|m| &m.name == name && &m.ssh == ssh);
            if !keep {
                task.abort();
                daemon.machines.forget_all(ssh);
            }
            keep
        });
        for machine in wanted {
            tasks
                .entry((machine.name.clone(), machine.ssh.clone()))
                .or_insert_with(|| tokio::spawn(link(Arc::downgrade(&daemon), machine)));
        }
        tokio::select! {
            _ = tokio::time::sleep(RECONCILE) => {}
            _ = daemon.shutdown.notified() => break,
        }
    }
    for task in tasks.into_values() {
        task.abort();
    }
}

/// Hold a bridge to one machine, reconnecting with backoff
async fn link(weak: Weak<Daemon>, machine: Machine) {
    let mut backoff = Duration::from_secs(5);
    loop {
        let started = tokio::time::Instant::now();
        let result = session(&weak, &machine).await;
        let Some(daemon) = weak.upgrade() else { return };
        if daemon.machines.get(&machine.ssh).is_some() {
            tracing::info!(machine = %machine.name, "machine link lost");
            daemon.machines.forget(&machine.ssh);
            daemon.publish(notify::MACHINE, &status_of(&daemon, &machine));
        }
        if let Err(e) = result {
            tracing::debug!(machine = %machine.name, error = %e, "no live link");
        }
        drop(daemon);
        // No remote daemon (or no network): look the plain way, so the list
        // has something recent without making callers wait on ssh
        let status = look(machine.clone()).await;
        let Some(daemon) = weak.upgrade() else { return };
        daemon.machines.set_polled(status.clone());
        daemon.publish(notify::MACHINE, &status);
        drop(daemon);
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(5);
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

async fn session(weak: &Weak<Daemon>, machine: &Machine) -> anyhow::Result<()> {
    let shell = shell(&machine.ssh).await?;
    let mut child = Command::new("ssh")
        .args(remote::ssh_args(
            &machine.ssh,
            shell,
            &["bridge".into()],
            false,
        ))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let (Some(out), Some(input)) = (child.stdout.take(), child.stdin.take()) else {
        anyhow::bail!("no pipes to ssh");
    };
    let mut c = Client::over(out, input);
    // A remote without pkd closes the bridge right away
    let inventory: Inventory =
        tokio::time::timeout(TIMEOUT, c.call(m::SERVICES_LIST, Value::Null)).await??;
    let _: bool = c
        .call(
            m::SUBSCRIBE,
            Subscribe {
                topics: vec![Topic::Inventory],
            },
        )
        .await?;
    if let Some(d) = weak.upgrade() {
        tracing::info!(machine = %machine.name, "machine linked to its pkd");
        d.machines.set(&machine.ssh, inventory);
        d.publish(notify::MACHINE, &status_of(&d, machine));
    }
    loop {
        let n = c.next_notification().await?;
        if n.method != notify::INVENTORY {
            continue;
        }
        let inventory: Inventory = serde_json::from_value(n.params)?;
        let Some(d) = weak.upgrade() else {
            return Ok(());
        };
        d.machines.set(&machine.ssh, inventory);
        d.publish(notify::MACHINE, &status_of(&d, machine));
    }
}

fn status_of(daemon: &Daemon, machine: &Machine) -> MachineStatus {
    let live = daemon.machines.get(&machine.ssh);
    MachineStatus {
        name: machine.name.clone(),
        ssh: machine.ssh.clone(),
        checked_at: live.as_ref().map_or_else(now_ms, |(_, at)| *at),
        live: live.is_some(),
        error: None,
        inventory: live.map(|(inv, _)| inv),
    }
}

pub async fn list(daemon: &Daemon) -> Vec<MachineStatus> {
    let machines = daemon.config.read().await.machines.clone();
    let mut tasks = tokio::task::JoinSet::new();
    for (i, machine) in machines.into_iter().enumerate() {
        let cached = if daemon.machines.get(&machine.ssh).is_some() {
            Some(status_of(daemon, &machine))
        } else {
            daemon.machines.polled(&machine.ssh)
        };
        match cached {
            Some(status) => tasks.spawn(async move { (i, status) }),
            None => tasks.spawn(async move { (i, look(machine).await) }),
        };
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
        live: false,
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

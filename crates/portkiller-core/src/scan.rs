//! Port scanning
//!
//! Sockets come from the OS directly, never from parsing `lsof` or `netstat`:
//! libproc on macOS, sock_diag netlink + /proc on Linux, and the IP Helper
//! API on Windows (all through `netstat2`). Process details come from `sysinfo`.

use crate::models::{Listener, ProcessInfo, ProcessType, Protocol, Runtime};
use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, Users};
use thiserror::Error;

/// Errors that can occur during port scanning
#[derive(Debug, Error)]
pub enum ScanError {
    #[error("socket table unavailable: {0}")]
    Sockets(String),

    #[error("process table unavailable: {0}")]
    Processes(String),
}

/// Everything listening on this machine at one point in time
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Unix time in milliseconds
    pub taken_at: u64,
    pub listeners: Vec<Listener>,

    /// Owners of the listeners, keyed by PID
    pub processes: BTreeMap<u32, ProcessInfo>,
}

impl Snapshot {
    pub fn process(&self, pid: u32) -> Option<&ProcessInfo> {
        self.processes.get(&pid)
    }

    /// Listeners on a port, all address families and protocols
    pub fn on_port(&self, port: u16) -> impl Iterator<Item = &Listener> {
        self.listeners.iter().filter(move |l| l.port == port)
    }

    /// Fill in owners we couldn't see (another user's or root's sockets)
    /// from a snapshot taken with more rights. Returns how many listeners
    /// got an owner.
    pub fn fill_owners(&mut self, from: &Snapshot) -> usize {
        let mut filled = 0;
        let mut listeners = Vec::with_capacity(self.listeners.len());
        for l in std::mem::take(&mut self.listeners) {
            if l.pid.is_some() {
                listeners.push(l);
                continue;
            }
            let owners: Vec<&Listener> = from
                .listeners
                .iter()
                .filter(|o| {
                    o.pid.is_some()
                        && o.port == l.port
                        && o.protocol == l.protocol
                        && o.address == l.address
                })
                .collect();
            if owners.is_empty() {
                listeners.push(l);
                continue;
            }
            filled += 1;
            for o in owners {
                let pid = o.pid.unwrap();
                if let Some(p) = from.processes.get(&pid) {
                    self.processes.entry(pid).or_insert_with(|| p.clone());
                }
                listeners.push(Listener {
                    pid: Some(pid),
                    ..l.clone()
                });
            }
        }
        listeners.sort_by_key(|l| (l.port, l.protocol as u8, l.pid, l.address));
        listeners.dedup();
        self.listeners = listeners;
        filled
    }

    /// PIDs holding a port
    pub fn pids_on_port(&self, port: u16) -> Vec<u32> {
        let mut pids: Vec<u32> = self.on_port(port).filter_map(|l| l.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }
}

/// What to include in a scan
#[derive(Debug, Clone, Copy)]
pub struct ScanOptions {
    pub tcp: bool,
    pub udp: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            tcp: true,
            udp: false,
        }
    }
}

/// Stateful scanner. Keep one around: CPU usage is measured between scans.
pub struct Scanner {
    system: System,
    /// `None` when the user database is unreadable (sandboxed builds)
    users: Option<Users>,
    /// Who we run as, to tell other accounts' processes apart
    me: Option<String>,
    options: ScanOptions,
}

impl Scanner {
    pub fn new(options: ScanOptions) -> Result<Self, ScanError> {
        let mut system = System::new_with_specifics(sysinfo::RefreshKind::nothing())
            .map_err(|e| ScanError::Processes(e.to_string()))?;
        let users = Users::new_with_refreshed_list().ok();
        let me = sysinfo::get_current_pid().ok().and_then(|pid| {
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                true,
                ProcessRefreshKind::nothing().with_user(UpdateKind::Always),
            );
            let uid = system.process(pid)?.user_id()?;
            Some(users.as_ref()?.get_user_by_id(uid)?.name().to_string())
        });
        Ok(Self {
            system,
            users,
            me,
            options,
        })
    }

    /// Take a snapshot of every listening socket and its owner
    pub fn scan(&mut self) -> Result<Snapshot, ScanError> {
        let (listeners, pids) = self.sockets()?;
        let processes = self.processes(&pids);
        Ok(Snapshot {
            taken_at: now_ms(),
            listeners,
            processes,
        })
    }

    fn sockets(&self) -> Result<(Vec<Listener>, HashSet<u32>), ScanError> {
        let mut protocols = ProtocolFlags::empty();
        if self.options.tcp {
            protocols |= ProtocolFlags::TCP;
        }
        if self.options.udp {
            protocols |= ProtocolFlags::UDP;
        }
        let sockets = netstat2::get_sockets_info(
            AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6,
            protocols,
        )
        .map_err(|e| ScanError::Sockets(e.to_string()))?;

        // Count established connections per local port, so we can show load
        // without generating any.
        let mut connections: HashMap<u16, u32> = HashMap::new();
        for s in &sockets {
            if let ProtocolSocketInfo::Tcp(t) = &s.protocol_socket_info {
                if t.state == TcpState::Established {
                    *connections.entry(t.local_port).or_default() += 1;
                }
            }
        }

        let mut seen = HashSet::new();
        let mut listeners = Vec::new();
        let mut pids = HashSet::new();
        for s in sockets {
            let (protocol, address, port) = match &s.protocol_socket_info {
                ProtocolSocketInfo::Tcp(t) if t.state == TcpState::Listen => {
                    (Protocol::Tcp, t.local_addr, t.local_port)
                }
                ProtocolSocketInfo::Udp(u) => (Protocol::Udp, u.local_addr, u.local_port),
                _ => continue,
            };
            let owners: Vec<Option<u32>> = if s.associated_pids.is_empty() {
                vec![None]
            } else {
                s.associated_pids.iter().copied().map(Some).collect()
            };
            for pid in owners {
                if !seen.insert((protocol, address, port, pid)) {
                    continue;
                }
                pids.extend(pid);
                listeners.push(Listener {
                    port,
                    protocol,
                    address,
                    pid,
                    connections: connections.get(&port).copied().unwrap_or(0),
                });
            }
        }
        listeners.sort_by_key(|l| (l.port, l.protocol as u8, l.pid, l.address));
        Ok((listeners, pids))
    }

    fn processes(&mut self, pids: &HashSet<u32>) -> BTreeMap<u32, ProcessInfo> {
        // sysinfo drops a dead process only when it is asked about it, so
        // check on the ones that no longer listen; otherwise every process
        // that ever held a port stays in memory for the daemon's lifetime
        let gone: Vec<Pid> = self
            .system
            .processes()
            .keys()
            .filter(|p| !pids.contains(&p.as_u32()))
            .copied()
            .collect();
        if !gone.is_empty() {
            self.system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&gone),
                true,
                ProcessRefreshKind::nothing(),
            );
        }
        let wanted: Vec<Pid> = pids.iter().map(|&p| Pid::from_u32(p)).collect();
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&wanted),
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet)
                .with_user(UpdateKind::OnlyIfNotSet),
        );

        let mut out = BTreeMap::new();
        for pid in wanted {
            let Some(p) = self.system.process(pid) else {
                continue;
            };
            let name = p.name().to_string_lossy().into_owned();
            let command = {
                let parts: Vec<String> = p
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect();
                if parts.is_empty() {
                    name.clone()
                } else {
                    parts.join(" ")
                }
            };
            let user = p
                .user_id()
                .and_then(|uid| self.users.as_ref()?.get_user_by_id(uid))
                .map(|u| u.name().to_string());
            out.insert(
                pid.as_u32(),
                ProcessInfo {
                    pid: pid.as_u32(),
                    ppid: p.parent().map(|pp| pp.as_u32()),
                    process_type: ProcessType::classify(
                        &name,
                        &command,
                        p.exe(),
                        user.as_deref(),
                        self.me.as_deref(),
                    ),
                    runtime: Runtime::detect(&name, &command),
                    name,
                    command,
                    exe: p.exe().map(Into::into),
                    cwd: p.cwd().map(Into::into),
                    user,
                    started_at: p.start_time(),
                    rss_bytes: p.memory(),
                    cpu_percent: p.cpu_usage(),
                },
            );
        }
        out
    }

    /// All descendants of a process, parents before children, for tree kills
    pub fn descendants(&mut self, pid: u32) -> Vec<u32> {
        // A throwaway table: loading every process into the scanner's own
        // would have each later scan re-check all of them
        let Ok(mut system) = System::new_with_specifics(sysinfo::RefreshKind::nothing()) else {
            return Vec::new();
        };
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let mut children: HashMap<Pid, Vec<Pid>> = HashMap::new();
        for p in system.processes().values() {
            if let Some(parent) = p.parent() {
                children.entry(parent).or_default().push(p.pid());
            }
        }
        let mut out = Vec::new();
        let mut queue = vec![Pid::from_u32(pid)];
        while let Some(next) = queue.pop() {
            for &child in children.get(&next).into_iter().flatten() {
                if !out.contains(&child.as_u32()) {
                    out.push(child.as_u32());
                    queue.push(child);
                }
            }
        }
        out
    }
}

/// Unix time in milliseconds
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn forgets_processes_that_stopped_listening() {
        let mut scanner = Scanner::new(ScanOptions::default()).unwrap();
        // Three short-lived processes, each scanned while it existed, then gone
        for _ in 0..3 {
            let mut child = if cfg!(windows) {
                std::process::Command::new("ping")
                    .args(["-n", "30", "127.0.0.1"])
                    .stdout(std::process::Stdio::null())
                    .spawn()
            } else {
                std::process::Command::new("sleep").arg("30").spawn()
            }
            .unwrap();
            let pid = child.id();
            scanner.processes(&HashSet::from([pid]));
            child.kill().unwrap();
            child.wait().unwrap();
        }
        scanner.processes(&HashSet::from([std::process::id()]));
        assert_eq!(scanner.system.processes().len(), 1);
    }

    #[test]
    fn finds_our_own_listener() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();

        let mut scanner = Scanner::new(ScanOptions::default()).unwrap();
        let snap = scanner.scan().unwrap();

        let me = std::process::id();
        let found = snap.on_port(port).find(|l| l.pid == Some(me));
        assert!(found.is_some(), "port {port} owned by {me} not in snapshot");
        let proc = snap.process(me).expect("own process info");
        assert!(proc.rss_bytes > 0);
        assert!(proc.cwd.is_some());
    }
}

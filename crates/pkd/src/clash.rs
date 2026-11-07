//! Clash detection: a process that tried to listen on a port someone else
//! holds. A dev server that hits EADDRINUSE usually exits in well under a
//! second, before any socket scan could see it, so the privileged helper
//! watches the kernel instead. On Linux that is tracefs, no BPF compiler: an
//! event probe on `sys_enter_bind` copies the family and port out of the
//! caller's sockaddr while the call is still running (reading it later is
//! too late, the buffer is gone), and `sys_exit_bind` filtered to EADDRINUSE
//! says which of those binds failed.
//!
//! macOS needs Endpoint Security (an Apple entitlement) and Windows ETW for
//! the same, so there are no clashes there yet.

use portkiller_core::{Actor, Event, EventKind, Protocol, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The same process and port again within this long is one clash (a
/// watcher restarting a server that keeps failing)
const QUIET_MS: u64 = 60_000;

/// One failed attempt to listen
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clash {
    /// Unix ms
    pub at: u64,
    pub port: u16,
    pub pid: u32,
    pub process: String,
    pub command: String,
    pub cwd: Option<String>,
}

/// What pkd has already turned into events
#[derive(Debug, Default)]
pub struct Seen {
    until: u64,
    last: HashMap<(String, u16), u64>,
}

impl Seen {
    /// Activity events for clashes newer than the last call, after
    /// `since` (pkd's start), on ports that another process holds over TCP
    /// right now; failed UDP binds and a process tripping over its own
    /// socket are not clashes.
    pub fn events(&mut self, clashes: &[Clash], snapshot: &Snapshot, since: u64) -> Vec<Event> {
        let mut out = Vec::new();
        let after = self.until.max(since);
        for c in clashes.iter().filter(|c| c.at > after) {
            self.until = self.until.max(c.at);
            let holder = snapshot
                .on_port(c.port)
                .find(|l| l.protocol == Protocol::Tcp && l.pid != Some(c.pid));
            let Some(holder) = holder else { continue };
            let key = (c.process.clone(), c.port);
            if self
                .last
                .get(&key)
                .is_some_and(|at| c.at.saturating_sub(*at) < QUIET_MS)
            {
                continue;
            }
            self.last.insert(key, c.at);
            let held_by = holder
                .pid
                .and_then(|p| snapshot.process(p))
                .map(|p| format!("{} (pid {})", p.name, p.pid))
                .unwrap_or_else(|| "another process".into());
            let mut e = Event::new(
                EventKind::Clash,
                format!(
                    ":{} {} couldn't listen, already held by {held_by}",
                    c.port, c.process
                ),
                Actor::System,
            )
            .port(c.port)
            .pid(Some(c.pid))
            .process(Some(c.process.clone()));
            e.at = c.at;
            out.push(e);
        }
        self.last
            .retain(|_, at| self.until.saturating_sub(*at) < QUIET_MS);
        out
    }
}

/// A `trace_pipe` line from our two events:
/// `node-1234 [002] ...1. 1.5: bind: (syscalls.sys_enter_bind) family=2 port=47115`
/// and `node-1234 [002] ..... 1.5: sys_bind -> 0xffffffffffffff9e`
#[derive(Debug, PartialEq, Eq)]
pub enum TraceLine {
    /// A thread asked for an IPv4 or IPv6 port
    Enter { tid: u32, comm: String, port: u16 },
    /// That thread's bind failed with EADDRINUSE
    Failed { tid: u32 },
}

pub fn parse_trace(line: &str) -> Option<TraceLine> {
    let (task, rest) = line.trim_start().split_once(" [")?;
    let (comm, tid) = task.trim_end().rsplit_once('-')?;
    let tid = tid.parse().ok()?;
    if let Some((_, args)) = rest.split_once(" bind: (syscalls.sys_enter_bind)") {
        let field = |name: &str| {
            args.split_whitespace()
                .find_map(|f| f.strip_prefix(name))
                .and_then(|v| v.parse::<u16>().ok())
        };
        // AF_INET = 2, AF_INET6 = 10; the port is read as stored, network order
        if !matches!(field("family=")?, 2 | 10) {
            return None;
        }
        let port = u16::from_be(field("port=")?);
        return (port != 0).then(|| TraceLine::Enter {
            tid,
            comm: comm.to_string(),
            port,
        });
    }
    // The filter lets through only EADDRINUSE (-98) exits
    rest.contains(": sys_bind -> ")
        .then_some(TraceLine::Failed { tid })
}

#[cfg(target_os = "linux")]
pub use linux::Watcher;

#[cfg(target_os = "linux")]
mod linux {
    use super::{Clash, TraceLine, parse_trace};
    use portkiller_core::now_ms;
    use std::collections::{HashMap, VecDeque};
    use std::io::{BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    /// How many clashes are kept for pkd to pick up
    const KEEP: usize = 64;
    /// Our tracefs instance and event probe, so the global trace is left alone
    const INSTANCE: &str = "portkiller";
    const PROBE: &str =
        "e:portkiller/bind syscalls/sys_enter_bind family=+u0($umyaddr):u16 port=+u2($umyaddr):u16";

    fn tracefs() -> Option<PathBuf> {
        ["/sys/kernel/tracing", "/sys/kernel/debug/tracing"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.join("instances").is_dir())
    }

    fn append(file: &Path, line: &str) -> std::io::Result<()> {
        std::fs::OpenOptions::new()
            .append(true)
            .open(file)?
            .write_all(format!("{line}\n").as_bytes())
    }

    /// Take down the instance and the probe; what `pk helper uninstall` and
    /// a restarting helper do with leftovers
    pub fn teardown(tracefs: &Path) {
        let _ = std::fs::remove_dir(tracefs.join("instances").join(INSTANCE));
        let _ = append(&tracefs.join("dynamic_events"), "-:portkiller/bind");
    }

    #[derive(Clone, Default)]
    pub struct Watcher {
        seen: Arc<Mutex<VecDeque<Clash>>>,
    }

    impl Watcher {
        /// Start watching on a thread; None without tracefs, event probes
        /// (Linux 5.15+) or root
        pub fn start() -> Option<Self> {
            let root = tracefs()?;
            teardown(&root);
            let dir = root.join("instances").join(INSTANCE);
            let setup = || -> std::io::Result<()> {
                append(&root.join("dynamic_events"), PROBE)?;
                std::fs::create_dir(&dir)?;
                let events = dir.join("events");
                std::fs::write(events.join("syscalls/sys_exit_bind/filter"), "ret == -98")?;
                std::fs::write(events.join("portkiller/bind/enable"), "1")?;
                std::fs::write(events.join("syscalls/sys_exit_bind/enable"), "1")
            };
            if let Err(e) = setup() {
                tracing::warn!(error = %e, "cannot watch binds");
                teardown(&root);
                return None;
            }
            let watcher = Self::default();
            let seen = watcher.seen.clone();
            std::thread::Builder::new()
                .name("clash watcher".into())
                .spawn(move || watch(&dir, &seen))
                .ok()?;
            tracing::info!("watching for ports already in use");
            Some(watcher)
        }

        pub fn recent(&self) -> Vec<Clash> {
            self.seen.lock().unwrap().iter().cloned().collect()
        }
    }

    fn watch(dir: &Path, seen: &Mutex<VecDeque<Clash>>) {
        let Ok(pipe) = std::fs::File::open(dir.join("trace_pipe")) else {
            return;
        };
        // The port each thread last asked for, for when its bind fails
        let mut entered: HashMap<u32, (String, u16)> = HashMap::new();
        for line in BufReader::new(pipe).lines() {
            let Ok(line) = line else { break };
            match parse_trace(&line) {
                Some(TraceLine::Enter { tid, comm, port }) => {
                    if entered.len() > 4096 {
                        entered.clear();
                    }
                    entered.insert(tid, (comm, port));
                }
                Some(TraceLine::Failed { tid }) => {
                    let Some((comm, port)) = entered.remove(&tid) else {
                        continue;
                    };
                    let clash = describe(tid, comm, port);
                    let mut seen = seen.lock().unwrap();
                    if seen.len() == KEEP {
                        seen.pop_front();
                    }
                    seen.push_back(clash);
                }
                None => {}
            }
        }
    }

    /// Who failed to bind, from /proc while it is still there
    fn describe(tid: u32, comm: String, port: u16) -> Clash {
        let proc = PathBuf::from(format!("/proc/{tid}"));
        let status = std::fs::read_to_string(proc.join("status")).unwrap_or_default();
        let field = |name: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(name))
                .map(|v| v.trim().to_string())
        };
        let command = std::fs::read(proc.join("cmdline"))
            .map(|c| {
                String::from_utf8_lossy(&c)
                    .split('\0')
                    .filter(|a| !a.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        Clash {
            at: now_ms(),
            port,
            pid: field("Tgid:").and_then(|v| v.parse().ok()).unwrap_or(tid),
            // The trace shows `<...>` when it missed the name
            process: field("Name:")
                .or((comm != "<...>").then_some(comm))
                .unwrap_or_else(|| "a process".into()),
            command,
            cwd: std::fs::read_link(proc.join("cwd"))
                .ok()
                .map(|p| p.display().to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portkiller_core::{Listener, ProcessInfo};
    use std::net::{IpAddr, Ipv4Addr};

    fn clash(at: u64, port: u16, pid: u32) -> Clash {
        Clash {
            at,
            port,
            pid,
            process: "node".into(),
            command: "node server.js".into(),
            cwd: None,
        }
    }

    #[test]
    fn clashes_become_events_once() {
        let mut snapshot = Snapshot::default();
        snapshot.listeners.push(Listener {
            port: 3000,
            protocol: Protocol::Tcp,
            address: IpAddr::V4(Ipv4Addr::LOCALHOST),
            pid: Some(7),
            connections: 0,
        });
        let holder = ProcessInfo {
            pid: 7,
            ppid: None,
            name: "python3".into(),
            command: "python3 -m http.server 3000".into(),
            exe: None,
            cwd: None,
            user: None,
            started_at: 0,
            rss_bytes: 0,
            cpu_percent: 0.0,
            process_type: Default::default(),
            runtime: Default::default(),
        };
        snapshot.processes.insert(7, holder);

        let mut seen = Seen::default();
        let first = [clash(10_000, 3000, 42), clash(10_500, 4000, 43)];
        let events = seen.events(&first, &snapshot, 0);
        // :4000 has no TCP holder (a UDP bind, or it's gone): not a clash
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, EventKind::Clash);
        assert_eq!(
            events[0].text,
            ":3000 node couldn't listen, already held by python3 (pid 7)"
        );
        assert_eq!(events[0].at, 10_000);

        // Asked again: nothing new. A restart loop within a minute: quiet.
        assert!(seen.events(&first, &snapshot, 0).is_empty());
        let again = [clash(20_000, 3000, 44)];
        assert!(seen.events(&again, &snapshot, 0).is_empty());
        let later = [clash(90_000, 3000, 45)];
        assert_eq!(seen.events(&later, &snapshot, 0).len(), 1);

        // The holder tripping over its own socket is not a clash
        let mut fresh = Seen::default();
        assert!(
            fresh
                .events(&[clash(5_000, 3000, 7)], &snapshot, 0)
                .is_empty()
        );
        // Nor is anything from before pkd started
        assert!(
            fresh
                .events(&[clash(5_000, 3000, 9)], &snapshot, 6_000)
                .is_empty()
        );
    }

    #[test]
    fn reads_bind_tracepoints() {
        // 0x5822 as read from memory is port 8792 in network order
        assert_eq!(
            parse_trace(
                "         python3-31813   [005] ...1. 19666.367080: bind: (syscalls.sys_enter_bind) family=2 port=22562"
            ),
            Some(TraceLine::Enter {
                tid: 31813,
                comm: "python3".into(),
                port: 8792
            })
        );
        assert_eq!(
            parse_trace(
                "  node-worker-1-31000 [001] ..... 19349.974163: sys_bind -> 0xffffffffffffff9e"
            ),
            Some(TraceLine::Failed { tid: 31000 })
        );
        // A unix socket, or port 0 (let the OS pick), is not a clash
        assert_eq!(
            parse_trace(
                "  x-1 [001] ...1. 1.0: bind: (syscalls.sys_enter_bind) family=1 port=12345"
            ),
            None
        );
        assert_eq!(
            parse_trace("  x-1 [001] ...1. 1.0: bind: (syscalls.sys_enter_bind) family=10 port=0"),
            None
        );
        assert_eq!(parse_trace("# tracer: nop"), None);
    }
}

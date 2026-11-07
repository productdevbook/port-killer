//! The privileged helper: `pkd --helper`, run as root by the system service
//! manager. It answers one question on a local socket: who owns the
//! listening sockets an unprivileged `pkd` sees without a PID (other users'
//! and root's). It never stops anything, takes no arguments from the
//! caller, and tells no more than `ss -ltnp` / `lsof -i` as root would.
//!
//! The user's `pkd` asks it only when a scan has listeners without an
//! owner, and goes on without it when it isn't installed.

use portkiller_core::{ScanOptions, Scanner, Snapshot};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long one answer is reused, so a burst of askers costs one scan
const FRESH_FOR: Duration = Duration::from_secs(1);

/// `$PORTKILLER_HELPER`, else the system-wide socket the service creates
pub fn socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os("PORTKILLER_HELPER").filter(|p| !p.is_empty()) {
        return p.into();
    }
    if cfg!(target_os = "macos") {
        "/var/run/portkiller-helper.sock".into()
    } else {
        "/run/portkiller/helper.sock".into()
    }
}

/// Serve until killed. Each connection gets one line of JSON (a
/// [`Snapshot`]) and is closed; whatever the client sends is ignored.
pub fn serve(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A stale socket from a previous run; `bind` fails while it exists
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    // Every local user's pkd may ask; the answer is read-only
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))?;
    tracing::info!(socket = %path.display(), "helper listening");

    let mut scanner = Scanner::new(ScanOptions::default())?;
    let mut cached: Option<(Instant, Vec<u8>)> = None;
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let fresh = cached.as_ref().filter(|(at, _)| at.elapsed() < FRESH_FOR);
        let answer = match fresh {
            Some((_, answer)) => answer.clone(),
            None => {
                let mut answer = match scanner.scan() {
                    Ok(snapshot) => serde_json::to_vec(&snapshot)?,
                    Err(e) => {
                        tracing::warn!(error = %e, "helper scan failed");
                        continue;
                    }
                };
                answer.push(b'\n');
                cached = Some((Instant::now(), answer.clone()));
                answer
            }
        };
        let _ = stream.write_all(&answer);
    }
    Ok(())
}

/// Ask the helper, if one is installed. None when it isn't, or doesn't
/// answer within a second.
pub fn ask(path: &Path) -> Option<Snapshot> {
    let stream = UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_a_snapshot_and_fills_owners() {
        let dir = std::env::temp_dir().join(format!("pk-helper-{}", std::process::id()));
        let path = dir.join("h.sock");
        let served = path.clone();
        std::thread::spawn(move || serve(&served));
        let mut answer = None;
        for _ in 0..50 {
            answer = ask(&path);
            if answer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let full = answer.expect("helper answered");

        // An unprivileged view of the same sockets, owners hidden
        let mut blind = full.clone();
        blind.processes.clear();
        for l in &mut blind.listeners {
            l.pid = None;
        }
        blind.listeners.dedup();
        let known: std::collections::HashSet<_> = full
            .listeners
            .iter()
            .filter(|l| l.pid.is_some())
            .map(|l| (l.port, l.address, l.protocol as u8))
            .collect();
        let filled = blind.fill_owners(&full);
        assert_eq!(filled, known.len());
        for l in blind.listeners.iter().filter(|l| l.pid.is_some()) {
            assert!(blind.processes.contains_key(&l.pid.unwrap()));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

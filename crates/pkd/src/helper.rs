//! The privileged helper: `pkd --helper`, run as root (SYSTEM on Windows)
//! by the system service manager. It answers one question on a local
//! socket, never stops anything, and takes no arguments from the caller.
//!
//! - macOS, Linux: who owns the listening sockets an unprivileged `pkd`
//!   sees without a PID (other users' and root's), no more than
//!   `ss -ltnp` / `lsof -i` as root would tell
//! - Linux: which processes just failed to listen because the port was
//!   taken ([`crate::clash`])
//! - Windows: every TCP connection's byte counts, which only an
//!   administrator can switch on and read
//!
//! The user's `pkd` asks it when it needs that answer, and goes on without
//! it when it isn't installed.

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix {
    use crate::clash::Clash;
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

    /// Serve until killed. A client sends one word, `snapshot` (also what
    /// silence means) or `clashes`, and gets one line of JSON back: a
    /// [`Snapshot`] or the recent [`Clash`]es.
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

        #[cfg(target_os = "linux")]
        let clashes = crate::clash::Watcher::start();
        let mut scanner = Scanner::new(ScanOptions::default())?;
        let mut cached: Option<(Instant, Vec<u8>)> = None;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
            let mut request = String::new();
            let _ = BufReader::new(&stream).read_line(&mut request);
            if request.trim() == "clashes" {
                #[cfg(target_os = "linux")]
                let recent = clashes.as_ref().map(|w| w.recent()).unwrap_or_default();
                #[cfg(not(target_os = "linux"))]
                let recent: Vec<Clash> = Vec::new();
                let mut answer = serde_json::to_vec(&recent)?;
                answer.push(b'\n');
                let _ = stream.write_all(&answer);
                continue;
            }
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
        request(path, "snapshot")
    }

    /// Recent failed listens, oldest first; None without a helper
    #[cfg(target_os = "linux")]
    pub fn ask_clashes(path: &Path) -> Option<Vec<Clash>> {
        request(path, "clashes")
    }

    fn request<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Option<T> {
        let mut stream = UnixStream::connect(path).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        stream.write_all(format!("{what}\n").as_bytes()).ok()?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }
}

#[cfg(windows)]
mod windows {
    use portkiller_core::traffic::{self, Conn};
    use std::io::{BufRead, BufReader};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_OUTBOUND, WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    pub const PIPE: &str = r"\\.\pipe\portkiller-helper";

    /// How long one answer is reused, so a burst of askers costs one read
    const FRESH_FOR: Duration = Duration::from_secs(1);

    /// Serve until killed: each client gets one line of JSON (every TCP
    /// connection's byte counts) and is disconnected. The pipe keeps the
    /// default DACL, which lets every local user read and only SYSTEM and
    /// administrators write, and it is created first-instance-only so no
    /// one can sit on the name next to it.
    pub fn serve() -> anyhow::Result<()> {
        let name: Vec<u16> = PIPE.encode_utf16().chain([0]).collect();
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                256 * 1024,
                0,
                0,
                std::ptr::null(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            anyhow::bail!("cannot create {PIPE}: {}", std::io::Error::last_os_error());
        }
        tracing::info!(pipe = PIPE, "helper listening");

        let mut cached: Option<(Instant, Vec<u8>)> = None;
        loop {
            let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
                || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            if connected {
                let fresh = cached.as_ref().filter(|(at, _)| at.elapsed() < FRESH_FOR);
                let answer = match fresh {
                    Some((_, answer)) => answer.clone(),
                    None => {
                        let conns = traffic::read().unwrap_or_default();
                        let mut answer = serde_json::to_vec(&conns)?;
                        answer.push(b'\n');
                        cached = Some((Instant::now(), answer.clone()));
                        answer
                    }
                };
                let mut written = 0;
                unsafe {
                    WriteFile(
                        pipe,
                        answer.as_ptr(),
                        answer.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    FlushFileBuffers(pipe);
                }
            }
            unsafe { DisconnectNamedPipe(pipe) };
        }
    }

    /// Ask the helper, if one is installed. None when it isn't, is busy, or
    /// doesn't answer within a second.
    pub fn ask_traffic() -> Option<Vec<Conn>> {
        let pipe = std::fs::OpenOptions::new().read(true).open(PIPE).ok()?;
        // A thread, so a stuck pipe can't hold up the scan
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(pipe).read_line(&mut line).is_ok() {
                let _ = tx.send(serde_json::from_str::<Vec<Conn>>(&line).ok());
            }
        });
        rx.recv_timeout(Duration::from_secs(1)).ok().flatten()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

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

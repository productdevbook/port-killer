//! Stopping processes
//!
//! `Graceful` asks first (SIGTERM / WM_CLOSE) and escalates after a grace
//! period; `Force` does not ask. `tree` also stops the children, which is what
//! "stop this service" means for `pnpm dev` and friends.

use serde::{Deserialize, Serialize};
use std::thread::sleep;
use std::time::{Duration, Instant};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum KillError {
    #[error("process {0} not found")]
    NotFound(u32),

    #[error("permission denied for process {0}; it belongs to another user or root")]
    PermissionDenied(u32),

    #[error("process {0} is still running after the grace period")]
    StillRunning(u32),

    #[error("refusing to stop process {0}: {1}")]
    Protected(u32, &'static str),

    #[error("failed to stop process {0}: {1}")]
    Failed(u32, String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KillMode {
    /// Ask nicely, escalate to force after the grace period
    #[default]
    Graceful,
    /// Kill immediately
    Force,
}

#[derive(Debug, Clone, Copy)]
pub struct KillOptions {
    pub mode: KillMode,
    pub grace: Duration,
}

impl Default for KillOptions {
    fn default() -> Self {
        Self {
            mode: KillMode::Graceful,
            grace: Duration::from_millis(1500),
        }
    }
}

/// Stop one process. Returns once it is gone.
pub fn kill(pid: u32, options: KillOptions) -> Result<(), KillError> {
    guard(pid)?;
    if !is_running(pid) {
        return Err(KillError::NotFound(pid));
    }
    if options.mode == KillMode::Graceful {
        sys::terminate(pid)?;
        if wait_for_exit(pid, options.grace) {
            return Ok(());
        }
    }
    sys::force(pid)?;
    if wait_for_exit(pid, Duration::from_millis(1000)) {
        Ok(())
    } else {
        Err(KillError::StillRunning(pid))
    }
}

/// Stop a process and its descendants, children first so they cannot respawn
pub fn kill_tree(pid: u32, descendants: &[u32], options: KillOptions) -> Result<(), KillError> {
    guard(pid)?;
    for &child in descendants.iter().rev() {
        match kill(child, options) {
            Ok(()) | Err(KillError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    match kill(pid, options) {
        Err(KillError::NotFound(_)) if !descendants.is_empty() => Ok(()),
        other => other,
    }
}

pub fn is_running(pid: u32) -> bool {
    sys::is_running(pid)
}

fn guard(pid: u32) -> Result<(), KillError> {
    if pid == 0 || pid == 1 {
        return Err(KillError::Protected(pid, "system process"));
    }
    if pid == std::process::id() {
        return Err(KillError::Protected(pid, "that is PortKiller itself"));
    }
    Ok(())
}

fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !is_running(pid) {
            return true;
        }
        sleep(Duration::from_millis(50));
    }
    !is_running(pid)
}

#[cfg(unix)]
mod sys {
    use super::KillError;

    fn signal(pid: u32, sig: libc::c_int) -> Result<(), KillError> {
        // SAFETY: kill(2) has no memory-safety preconditions
        let rc = unsafe { libc::kill(pid as libc::pid_t, sig) };
        if rc == 0 {
            return Ok(());
        }
        match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ESRCH) => Err(KillError::NotFound(pid)),
            Some(libc::EPERM) => Err(KillError::PermissionDenied(pid)),
            _ => Err(KillError::Failed(
                pid,
                std::io::Error::last_os_error().to_string(),
            )),
        }
    }

    pub fn terminate(pid: u32) -> Result<(), KillError> {
        signal(pid, libc::SIGTERM)
    }

    pub fn force(pid: u32) -> Result<(), KillError> {
        signal(pid, libc::SIGKILL)
    }

    pub fn is_running(pid: u32) -> bool {
        // Signal 0 checks existence; EPERM still means it exists.
        // Zombies count as gone: they hold no ports.
        match signal(pid, 0) {
            Ok(()) => !is_zombie(pid),
            Err(KillError::PermissionDenied(_)) => true,
            Err(_) => false,
        }
    }

    #[cfg(target_os = "linux")]
    fn is_zombie(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|s| {
                s.rsplit_once(')')
                    .map(|(_, rest)| rest.trim_start().starts_with('Z'))
            })
            .unwrap_or(false)
    }

    #[cfg(not(target_os = "linux"))]
    fn is_zombie(pid: u32) -> bool {
        std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim_start()
                    .starts_with('Z')
            })
            .unwrap_or(false)
    }
}

#[cfg(windows)]
mod sys {
    use super::KillError;
    use std::process::Command;

    fn taskkill(pid: u32, force: bool) -> Result<(), KillError> {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string()]);
        if force {
            cmd.arg("/F");
        }
        let out = cmd
            .output()
            .map_err(|e| KillError::Failed(pid, e.to_string()))?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
        if stderr.contains("not found") {
            Err(KillError::NotFound(pid))
        } else if stderr.contains("access is denied") {
            Err(KillError::PermissionDenied(pid))
        } else if !force {
            // Console apps have no window to close; escalation handles them
            Ok(())
        } else {
            Err(KillError::Failed(pid, stderr.trim().to_string()))
        }
    }

    pub fn terminate(pid: u32) -> Result<(), KillError> {
        taskkill(pid, false)
    }

    pub fn force(pid: u32) -> Result<(), KillError> {
        taskkill(pid, true)
    }

    pub fn is_running(pid: u32) -> bool {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
            .unwrap_or(false)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn graceful_kill_stops_a_child() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        // Reap in the background so the zombie does not linger
        let reaper = std::thread::spawn(move || child.wait());
        kill(pid, KillOptions::default()).unwrap();
        reaper.join().unwrap().unwrap();
        assert!(!is_running(pid));
    }

    #[test]
    fn refuses_to_kill_itself_and_init() {
        assert!(matches!(
            kill(std::process::id(), KillOptions::default()),
            Err(KillError::Protected(..))
        ));
        assert!(matches!(
            kill(1, KillOptions::default()),
            Err(KillError::Protected(..))
        ));
    }

    #[test]
    fn missing_process_is_not_found() {
        assert_eq!(
            kill(999_999, KillOptions::default()),
            Err(KillError::NotFound(999_999))
        );
    }
}

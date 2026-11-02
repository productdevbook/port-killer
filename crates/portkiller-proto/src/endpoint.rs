//! Where the daemon listens
//!
//! - macOS: `~/Library/Application Support/PortKiller/pkd.sock`
//! - Linux: `$XDG_STATE_HOME/portkiller/pkd.sock`, else `~/.local/state/portkiller/pkd.sock`
//! - Windows: the named pipe `\\.\pipe\portkiller-<user>`
//!
//! `PORTKILLER_SOCKET` overrides all of these, which is how tests and
//! side-by-side dev builds avoid the real daemon.

use std::path::PathBuf;

const MAX_SOCKET_PATH: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// Unix domain socket file
    Path(PathBuf),
    /// Windows named pipe name, without the `\\.\pipe\` prefix
    Pipe(String),
}

impl Endpoint {
    pub fn default_for_user() -> Self {
        if let Some(over) = std::env::var_os("PORTKILLER_SOCKET") {
            return if cfg!(windows) {
                Endpoint::Pipe(over.to_string_lossy().into_owned())
            } else {
                Endpoint::Path(over.into())
            };
        }
        if cfg!(windows) {
            let user = std::env::var("USERNAME").unwrap_or_else(|_| "default".into());
            return Endpoint::Pipe(format!("portkiller-{user}"));
        }
        let path = state_dir().join("pkd.sock");
        // sun_path holds 104 bytes on macOS, 108 on Linux; long home
        // directories overflow it, so fall back to a short per-user path
        if path.as_os_str().len() > MAX_SOCKET_PATH {
            let user = std::env::var("USER").unwrap_or_else(|_| "default".into());
            return Endpoint::Path(PathBuf::from(format!("/tmp/portkiller-{user}/pkd.sock")));
        }
        Endpoint::Path(path)
    }

    pub fn display(&self) -> String {
        match self {
            Endpoint::Path(p) => p.display().to_string(),
            Endpoint::Pipe(n) => format!(r"\\.\pipe\{n}"),
        }
    }

    #[cfg(feature = "client")]
    pub fn name(&self) -> std::io::Result<interprocess::local_socket::Name<'_>> {
        use interprocess::local_socket::{GenericFilePath, GenericNamespaced, ToFsName, ToNsName};
        match self {
            Endpoint::Path(p) => p.as_path().to_fs_name::<GenericFilePath>(),
            Endpoint::Pipe(n) => n.as_str().to_ns_name::<GenericNamespaced>(),
        }
    }
}

/// Per-user directory for the socket, the database and logs
pub fn state_dir() -> PathBuf {
    let home = || {
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    };
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support/PortKiller")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(home)
            .join("PortKiller")
    } else if let Some(state) = std::env::var_os("XDG_STATE_HOME") {
        PathBuf::from(state).join("portkiller")
    } else {
        home().join(".local/state/portkiller")
    }
}

/// Per-user config directory: `config.toml` lives here
pub fn config_dir() -> PathBuf {
    if cfg!(windows) {
        return std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(state_dir)
            .join("PortKiller");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("portkiller")
}

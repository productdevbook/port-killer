//! Core data models for PortKiller
//!
//! These models are platform-agnostic. They are what the daemon stores,
//! what goes over the wire, and what every shell renders.

use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::path::PathBuf;

/// Transport protocol of a listening socket
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Tcp,
    Udp,
}

/// A listening socket and the process that owns it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listener {
    /// The port number
    pub port: u16,

    /// TCP or UDP
    pub protocol: Protocol,

    /// Bound address (e.g. 127.0.0.1, 0.0.0.0, ::1)
    pub address: IpAddr,

    /// Owning process ID, `None` when the OS would not tell us (another user's socket)
    pub pid: Option<u32>,

    /// Established connections to this port at scan time
    pub connections: u32,
}

impl Listener {
    /// Whether the socket only accepts connections from this machine
    pub fn is_loopback(&self) -> bool {
        self.address.is_loopback()
    }
}

/// What we know about a process at scan time
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: Option<u32>,

    /// Short process name (e.g. "node", "python")
    pub name: String,

    /// Full command line, arguments joined by spaces
    pub command: String,

    pub exe: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
    pub user: Option<String>,

    /// Unix time in seconds when the process started
    pub started_at: u64,

    /// Resident memory in bytes
    pub rss_bytes: u64,

    /// CPU usage since the previous scan, 100 = one full core
    pub cpu_percent: f32,

    pub process_type: ProcessType,
    pub runtime: Runtime,
}

/// The language runtime or tool that serves a port, used for grouping and compare
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Node,
    Bun,
    Python,
    Ruby,
    Php,
    Java,
    Go,
    Rust,
    Dotnet,
    Docker,
    #[default]
    Unknown,
}

impl Runtime {
    /// Detect the runtime from the process name and command line
    pub fn detect(process_name: &str, command: &str) -> Self {
        let name = process_name.to_lowercase();
        let first = command
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let is = |p: &str| name == p || name.starts_with(&format!("{p}.")) || first == p;

        if is("bun") {
            Runtime::Bun
        } else if is("node") || name.starts_with("node") {
            Runtime::Node
        } else if name.starts_with("python")
            || first.starts_with("python")
            || is("uvicorn")
            || is("gunicorn")
        {
            Runtime::Python
        } else if is("ruby") || is("puma") || is("rails") {
            Runtime::Ruby
        } else if name.starts_with("php") {
            Runtime::Php
        } else if is("java") || name.contains("gradle") {
            Runtime::Java
        } else if is("dotnet") {
            Runtime::Dotnet
        } else if name.contains("docker") || name.starts_with("com.docker") || name == "vpnkit" {
            Runtime::Docker
        } else if command.contains("/go-build") || command.contains("/go/bin/") {
            Runtime::Go
        } else if command.contains("/target/debug/") || command.contains("/target/release/") {
            Runtime::Rust
        } else {
            Runtime::Unknown
        }
    }
}

/// A folder that owns one or more services: a git repo, a package, a compose project
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Project {
    /// Stable id: the root path, or `docker:<compose project>`
    pub id: String,
    pub name: String,
    pub root: Option<PathBuf>,
    pub branch: Option<String>,
    pub kind: ProjectKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectKind {
    Git,
    Node,
    Cargo,
    Go,
    Python,
    Compose,
    Folder,
}

/// One running thing a developer cares about: a process, or a container, and its ports
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Service {
    /// Stable id across scans: `pid:<pid>` or `container:<id>`
    pub id: String,

    /// Human name, e.g. "web — pnpm dev" or "yuva-db-1"
    pub name: String,

    pub source: ServiceSource,
    pub project_id: Option<String>,
    pub runtime: Runtime,
    pub process_type: ProcessType,

    /// Root process of the service (the one we stop)
    pub pid: Option<u32>,
    pub ports: Vec<u16>,

    pub started_at: u64,
    pub rss_bytes: u64,
    pub cpu_percent: f32,
    pub connections: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ServiceSource {
    Process,
    Docker { container_id: String, image: String },
}

/// Categorization of process types for filtering and display
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum ProcessType {
    /// Web servers: nginx, apache, caddy, etc.
    WebServer = 0,
    /// Databases: postgres, mysql, redis, mongo, etc.
    Database = 1,
    /// Development tools: node, python, cargo, vite, etc.
    Development = 2,
    /// System processes: launchd, kernel, etc.
    System = 3,
    /// Everything else
    #[default]
    Other = 4,
}

impl ProcessType {
    /// Detect process type from process name and command
    pub fn detect(process_name: &str, command: &str) -> Self {
        let name_lower = process_name.to_lowercase();
        let cmd_lower = command.to_lowercase();

        // Check both name and command for patterns
        let check = |pattern: &str| name_lower.contains(pattern) || cmd_lower.contains(pattern);

        // Web servers
        if check("nginx")
            || check("apache")
            || check("httpd")
            || check("caddy")
            || check("traefik")
            || check("lighttpd")
            || check("haproxy")
        {
            return ProcessType::WebServer;
        }

        // Databases
        if check("postgres")
            || check("mysql")
            || check("mariadb")
            || check("redis")
            || check("mongo")
            || check("sqlite")
            || check("cockroach")
            || check("clickhouse")
            || check("cassandra")
            || check("elasticsearch")
            || check("memcached")
        {
            return ProcessType::Database;
        }

        // Development tools
        if check("node")
            || check("npm")
            || check("yarn")
            || check("pnpm")
            || check("bun")
            || check("deno")
            || check("python")
            || check("ruby")
            || check("php")
            || check("java")
            || check("kotlin")
            || check("scala")
            || check("go")
            || check("cargo")
            || check("rustc")
            || check("swift")
            || check("dotnet")
            || check("vite")
            || check("webpack")
            || check("esbuild")
            || check("next")
            || check("nuxt")
            || check("remix")
            || check("turbo")
            || check("expo")
            || check("flutter")
        {
            return ProcessType::Development;
        }

        // OS services by name. The command line is not checked here: a dev
        // server under ~/code/design-system is not a system process.
        let base = name_lower.trim_end_matches(".exe");
        const SYSTEM_NAMES: &[&str] = &[
            // macOS
            "launchd",
            "rapportd",
            "sharingd",
            "controlcenter",
            "kernel_task",
            "mdnsresponder",
            "windowserver",
            "coreaudiod",
            "airplayxpchelper",
            "remoted",
            "identityservicesd",
            // Windows
            "system",
            "svchost",
            "lsass",
            "csrss",
            "services",
            "wininit",
            "smss",
            "spoolsv",
            // Linux
            "systemd",
            "systemd-resolved",
            "sshd",
            "cupsd",
            "avahi-daemon",
            "chronyd",
        ];
        if SYSTEM_NAMES.contains(&base)
            || base.starts_with("mds")
            || name_lower.contains("spotlight")
        {
            return ProcessType::System;
        }

        ProcessType::Other
    }

    /// [`ProcessType::detect`], plus what the name cannot tell: a binary
    /// shipped with the OS, or a process another account runs (root,
    /// SYSTEM, `_mdnsresponder`), is a system process unless its name says
    /// it is a web server, database or dev tool.
    pub fn classify(
        process_name: &str,
        command: &str,
        exe: Option<&std::path::Path>,
        user: Option<&str>,
        me: Option<&str>,
    ) -> Self {
        if exe.is_some_and(is_os_binary) {
            return ProcessType::System;
        }
        let by_name = Self::detect(process_name, command);
        let someone_else = match (user, me) {
            (Some(u), Some(me)) => !u.eq_ignore_ascii_case(me),
            _ => false,
        };
        if by_name == ProcessType::Other && someone_else {
            return ProcessType::System;
        }
        by_name
    }

    /// Get display name for the process type
    pub fn display_name(&self) -> &'static str {
        match self {
            ProcessType::WebServer => "Web Server",
            ProcessType::Database => "Database",
            ProcessType::Development => "Development",
            ProcessType::System => "System",
            ProcessType::Other => "Other",
        }
    }

    /// Get icon name for the process type
    pub fn icon_name(&self) -> &'static str {
        match self {
            ProcessType::WebServer => "globe",
            ProcessType::Database => "cylinder",
            ProcessType::Development => "hammer",
            ProcessType::System => "gearshape",
            ProcessType::Other => "questionmark.circle",
        }
    }
}

/// Installed with the operating system, not by a package manager or the user
fn is_os_binary(exe: &std::path::Path) -> bool {
    let path = exe.to_string_lossy();
    if cfg!(windows) || path.contains('\\') {
        let lower = path.to_lowercase().replace('/', "\\");
        return lower.starts_with("c:\\windows\\");
    }
    const DIRS: &[&str] = &[
        "/System/",
        "/usr/libexec/",
        "/usr/sbin/",
        "/sbin/",
        "/Library/Apple/",
        "/usr/lib/systemd/",
        "/lib/systemd/",
    ];
    DIRS.iter().any(|d| path.starts_with(d))
}

impl From<u8> for ProcessType {
    fn from(value: u8) -> Self {
        match value {
            0 => ProcessType::WebServer,
            1 => ProcessType::Database,
            2 => ProcessType::Development,
            3 => ProcessType::System,
            _ => ProcessType::Other,
        }
    }
}

impl From<ProcessType> for u8 {
    fn from(value: ProcessType) -> Self {
        value as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_type_detection() {
        assert_eq!(
            ProcessType::detect("nginx", "nginx -g daemon off"),
            ProcessType::WebServer
        );
        assert_eq!(
            ProcessType::detect("postgres", "/usr/bin/postgres"),
            ProcessType::Database
        );
        assert_eq!(
            ProcessType::detect("node", "node server.js"),
            ProcessType::Development
        );
        assert_eq!(
            ProcessType::detect("launchd", "/sbin/launchd"),
            ProcessType::System
        );
        assert_eq!(
            ProcessType::detect("unknown", "some random process"),
            ProcessType::Other
        );
        // Names only: a project folder called design-system is not the OS
        assert_eq!(
            ProcessType::detect("server", "/Users/me/design-system/server --port 4000"),
            ProcessType::Other
        );
        assert_eq!(
            ProcessType::detect("svchost.exe", "C:\\Windows\\system32\\svchost.exe -k"),
            ProcessType::System
        );
    }

    #[test]
    fn classify_uses_path_and_owner() {
        use std::path::Path;
        let c = |name, exe: &str, user| {
            ProcessType::classify(name, name, Some(Path::new(exe)), Some(user), Some("me"))
        };
        assert_eq!(
            c("mDNSResponder", "/usr/sbin/mDNSResponder", "me"),
            ProcessType::System
        );
        assert_eq!(
            c(
                "ControlCenter",
                "/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter",
                "me"
            ),
            ProcessType::System
        );
        assert_eq!(
            c(
                "spoolsv.exe",
                "C:\\Windows\\System32\\spoolsv.exe",
                "SYSTEM"
            ),
            ProcessType::System
        );
        // Another account, nothing else known
        assert_eq!(
            c("cupsd-helper", "/opt/thing/helper", "root"),
            ProcessType::System
        );
        // Another account, but clearly a database or a dev server
        assert_eq!(
            c(
                "postgres",
                "/usr/lib/postgresql/17/bin/postgres",
                "postgres"
            ),
            ProcessType::Database
        );
        assert_eq!(
            c("node", "/usr/bin/node", "www-data"),
            ProcessType::Development
        );
        // Mine, not from the OS
        assert_eq!(
            c("Figma Agent", "/Applications/Figma Agent.app/x", "me"),
            ProcessType::Other
        );
    }

    #[test]
    fn test_process_type_conversion() {
        assert_eq!(u8::from(ProcessType::WebServer), 0);
        assert_eq!(u8::from(ProcessType::Database), 1);
        assert_eq!(ProcessType::from(0u8), ProcessType::WebServer);
        assert_eq!(ProcessType::from(255u8), ProcessType::Other);
    }

    #[test]
    fn test_runtime_detection() {
        assert_eq!(Runtime::detect("node", "node server.js"), Runtime::Node);
        assert_eq!(Runtime::detect("bun", "bun run dev"), Runtime::Bun);
        assert_eq!(
            Runtime::detect("main", "/tmp/go-build123/b001/exe/main"),
            Runtime::Go
        );
        assert_eq!(
            Runtime::detect("python3.12", "python3.12 -m http.server"),
            Runtime::Python
        );
        assert_eq!(
            Runtime::detect("com.docker.backend", "com.docker.backend"),
            Runtime::Docker
        );
        assert_eq!(Runtime::detect("nginx", "nginx"), Runtime::Unknown);
    }
}

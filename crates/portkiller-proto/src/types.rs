//! Request and response payloads

use portkiller_core::{EventKind, KillMode, Listener, ProcessInfo, Runtime};
use serde::{Deserialize, Serialize};

// ---- daemon ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub protocol: u32,
    pub pid: u32,
    /// Unix ms
    pub started_at: u64,
    pub last_scan_at: u64,
    /// Current adaptive interval
    pub scan_interval_ms: u64,
    pub ports: usize,
    pub services: usize,
    pub projects: usize,
    pub clients: usize,
    pub endpoint: String,
    pub database: String,
    pub config: String,
}

// ---- ports & services -----------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPorts {
    /// Include system processes and sockets we cannot attribute
    #[serde(default)]
    pub all: bool,
}

/// One line of the "All ports" table
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortRow {
    #[serde(flatten)]
    pub listener: Listener,
    pub process: Option<ProcessInfo>,
    pub service_id: Option<String>,
    pub service: Option<String>,
    pub project: Option<String>,
    /// Hosts-file names for the bound address (kubefwd and the like)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
}

/// What to stop
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum Target {
    Port(u16),
    Pid(u32),
    /// A service id from `services.list`
    Service(String),
    /// A project id or name: stops every service in it
    Project(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillParams {
    pub target: Target,
    #[serde(default)]
    pub mode: KillMode,
    /// Also stop child processes (the default: `pnpm dev` is a tree)
    #[serde(default = "yes")]
    pub tree: bool,
    /// Shown in the activity log, e.g. "cli" or "menu bar"
    #[serde(default)]
    pub client: Option<String>,
    /// The port is being freed for this command (`pk free 3000 -- pnpm dev`):
    /// log a clash when something was in the way
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash_for: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillOutcome {
    pub stopped: Vec<u32>,
    pub containers: Vec<String>,
    pub failed: Vec<KillFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillFailure {
    pub pid: Option<u32>,
    pub error: String,
}

// ---- activity & history ---------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventsQuery {
    /// Only events newer than this id
    #[serde(default)]
    pub after_id: Option<i64>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub kinds: Vec<EventKind>,
}

/// Resource use of whatever held a port at one moment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// Unix ms
    pub at: u64,
    pub port: u16,
    pub pid: Option<u32>,
    pub cpu_percent: f32,
    pub rss_bytes: u64,
    pub connections: u32,
    /// Bytes received on the port since the previous sample (summed per
    /// bucket in history); 0 where the OS gives no per-connection counters
    #[serde(default)]
    pub bytes_in: u64,
    #[serde(default)]
    pub bytes_out: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryQuery {
    pub port: u16,
    /// Unix ms; defaults to one hour ago
    #[serde(default)]
    pub since: Option<u64>,
    /// Average samples into buckets this wide; raw samples when absent
    #[serde(default)]
    pub bucket_ms: Option<u64>,
}

// ---- compare --------------------------------------------------------------

/// Sample these ports every second for a while, then report.
/// PortKiller only observes: the load comes from your own tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareWatch {
    pub ports: Vec<u16>,
    pub duration_ms: u64,
}

/// Report on what was already recorded
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareQuery {
    pub ports: Vec<u16>,
    /// Unix ms
    pub since: u64,
    #[serde(default)]
    pub until: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareReport {
    pub since: u64,
    pub until: u64,
    pub rows: Vec<CompareRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareRow {
    pub port: u16,
    pub service: Option<String>,
    pub project: Option<String>,
    pub runtime: Runtime,
    pub samples: u32,
    pub cpu_percent: Stat,
    pub rss_bytes: Stat,
    pub connections: Stat,
    /// Times the owning PID changed during the window (restarts, crashes)
    pub restarts: u32,
    /// Bytes received and sent during the window; 0 where not measured
    #[serde(default)]
    pub bytes_in: u64,
    #[serde(default)]
    pub bytes_out: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Stat {
    pub min: f64,
    pub avg: f64,
    pub p95: f64,
    pub max: f64,
}

impl Stat {
    pub fn of(values: &[f64]) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        let rank = ((sorted.len() as f64) * 0.95).ceil() as usize;
        Self {
            min: sorted[0],
            avg: sorted.iter().sum::<f64>() / sorted.len() as f64,
            p95: sorted[rank.clamp(1, sorted.len()) - 1],
            max: sorted[sorted.len() - 1],
        }
    }
}

// ---- subscriptions --------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    Events,
    Inventory,
    Routes,
    Alerts,
    Machines,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribe {
    pub topics: Vec<Topic>,
}

/// Something a shell should surface as an OS notification
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub port: Option<u16>,
}

// ---- automations ----------------------------------------------------------

/// When … If … Then. Replaces v3's auto-kill, watched ports, type
/// notifications and webhooks with one model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub when: Trigger,
    #[serde(default, rename = "if")]
    pub conditions: Vec<Condition>,
    pub then: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Trigger {
    /// A port starts listening
    Opened,
    /// A port stops listening
    Closed,
    /// Something tried to listen on a port that was taken (Linux, with the
    /// privileged helper)
    Clash,
    /// Checked against every running service on a timer
    Every { minutes: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    Port {
        from: u16,
        to: u16,
    },
    Process {
        contains: String,
    },
    Project {
        name: String,
    },
    Runtime {
        runtime: Runtime,
    },
    UptimeOver {
        minutes: u32,
    },
    /// No established connections for this long
    IdleFor {
        minutes: u32,
    },
    MemoryOver {
        megabytes: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    Kill {
        #[serde(default)]
        mode: KillMode,
    },
    Notify {
        #[serde(default)]
        message: Option<String>,
    },
    /// POST the event as JSON
    Webhook {
        url: String,
    },
    /// Run a shell command with `PK_PORT`, `PK_PID`, `PK_EVENT` set
    Exec {
        command: String,
    },
    StopRoutes,
}

// ---- routes ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "via", rename_all = "snake_case")]
pub enum RouteKind {
    /// Random `*.trycloudflare.com` URL, no account
    CloudflareQuick,
    /// A named tunnel on your own domain
    CloudflareNamed { tunnel: String, hostname: String },
    /// Reachable from your tailnet
    TailscaleServe,
    /// Public through Tailscale Funnel
    TailscaleFunnel,
    /// ngrok, with its authtoken already configured; `domain` is a static
    /// domain on the account, otherwise ngrok picks one
    Ngrok {
        #[serde(default)]
        domain: Option<String>,
    },
    /// A provider defined under `[[providers]]` in config.toml. `pkd` fills
    /// in `command` and `live` from there when the route starts, so a
    /// restored route runs what it ran before.
    Custom {
        provider: String,
        #[serde(default)]
        command: Vec<String>,
        #[serde(default)]
        live: String,
    },
    /// Inbound: a Kubernetes service brought to localhost
    Kubectl {
        #[serde(default)]
        context: Option<String>,
        #[serde(default = "default_namespace")]
        namespace: String,
        /// e.g. `svc/payments`
        resource: String,
        remote_port: u16,
    },
}

fn default_namespace() -> String {
    "default".into()
}

impl RouteKind {
    pub fn direction(&self) -> Direction {
        match self {
            RouteKind::Kubectl { .. } => Direction::Inbound,
            _ => Direction::Outbound,
        }
    }

    /// The executable this route needs on PATH
    pub fn tool(&self) -> &str {
        match self {
            RouteKind::CloudflareQuick | RouteKind::CloudflareNamed { .. } => "cloudflared",
            RouteKind::TailscaleServe | RouteKind::TailscaleFunnel => "tailscale",
            RouteKind::Ngrok { .. } => "ngrok",
            RouteKind::Kubectl { .. } => "kubectl",
            // A bare name is looked up on PATH; a path is used as is
            RouteKind::Custom { command, .. } => command.first().map_or("", String::as_str),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Outbound,
    Inbound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteSpec {
    #[serde(flatten)]
    pub kind: RouteKind,
    /// The local side: the service to expose, or where the forward lands
    pub local_port: u16,
    /// Stop automatically after this long
    #[serde(default)]
    pub expires_in_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteId {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RouteState {
    Starting,
    Live,
    Reconnecting { attempt: u32 },
    Stopped { reason: String },
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub id: String,
    pub spec: RouteSpec,
    pub direction: Direction,
    #[serde(flatten)]
    pub state: RouteState,
    /// Where it can be reached: a public URL, a tailnet name, or localhost:port
    pub address: Option<String>,
    pub started_at: u64,
    pub expires_at: Option<u64>,
    /// PID of the provider process we supervise
    pub pid: Option<u32>,
}

// ---- config ---------------------------------------------------------------

/// `config.toml`: the single settings file for the daemon, CLI and every shell
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Config {
    /// Ports pinned to the top in every shell
    pub favorites: Vec<u16>,
    pub scan: ScanConfig,
    pub history: HistoryConfig,
    pub kill: KillConfig,
    pub rules: Vec<Rule>,
    pub machines: Vec<Machine>,
    /// Extra tunnel providers: `pk expose 3000 --provider NAME`
    pub providers: Vec<Provider>,
}

/// A tunnel tool PortKiller doesn't know, described well enough to run it:
///
/// ```toml
/// [[providers]]
/// name = "bore"
/// command = ["bore", "local", "{port}", "--to", "bore.pub"]
/// live = "bore.pub:"
/// ```
///
/// `{port}` in the command becomes the local port and `{free}` a free one
/// on this machine (for tools that listen themselves). The first output line
/// containing `live` marks the route live; its address is the first word
/// on that line with `://` in it, else the word containing `live`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub name: String,
    pub command: Vec<String>,
    #[serde(default = "default_live")]
    pub live: String,
}

fn default_live() -> String {
    "https://".into()
}

impl Provider {
    /// Providers that work without a `[[providers]]` entry; one in
    /// config.toml with the same name wins
    pub fn builtin() -> Vec<Provider> {
        vec![Provider {
            // Inspectr proxies the port on {free}, records every request in
            // its app, and with --expose prints https://<channel>.in-spectr.dev
            name: "inspectr".into(),
            command: [
                "inspectr",
                "--listen=127.0.0.1:{free}",
                "--backend=http://localhost:{port}",
                "--expose",
            ]
            .map(String::from)
            .to_vec(),
            live: ".in-spectr.dev".into(),
        }]
    }

    /// The route kind for this provider, with `{port}` and `{free}` filled in
    pub fn kind(&self, port: u16) -> RouteKind {
        let free = self
            .command
            .iter()
            .any(|a| a.contains("{free}"))
            .then(free_port)
            .flatten()
            .unwrap_or(0);
        RouteKind::Custom {
            provider: self.name.clone(),
            command: self
                .command
                .iter()
                .map(|a| {
                    a.replace("{port}", &port.to_string())
                        .replace("{free}", &free.to_string())
                })
                .collect(),
            live: self.live.clone(),
        }
    }
}

/// A local TCP port nothing listens on right now
fn free_port() -> Option<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?;
    Some(listener.local_addr().ok()?.port())
}

/// Another computer whose ports PortKiller shows, reached over SSH
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    /// `user@host` or a `~/.ssh/config` alias; key auth, no prompts
    pub ssh: String,
}

/// One remote machine as of the last look
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineStatus {
    pub name: String,
    pub ssh: String,
    /// Unix ms
    pub checked_at: u64,
    pub inventory: Option<portkiller_core::Inventory>,
    pub error: Option<String>,
    /// Kept up to date through the remote's own `pkd` (`pk bridge`)
    /// rather than looked up on each call
    #[serde(default)]
    pub live: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanConfig {
    /// Fastest interval, used right after something changed
    pub min_interval_ms: u64,
    /// Slowest interval, reached while nothing changes
    pub max_interval_ms: u64,
    pub udp: bool,
    pub docker: bool,
    /// Hide launchd, rapportd, svchost and friends from the default lists
    pub hide_system: bool,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            min_interval_ms: 5_000,
            max_interval_ms: 30_000,
            udp: false,
            docker: true,
            hide_system: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryConfig {
    pub retention_days: u32,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self { retention_days: 7 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KillConfig {
    pub grace_ms: u64,
    /// Process names that are never killed, not even by automations
    pub protected: Vec<String>,
}

impl Default for KillConfig {
    fn default() -> Self {
        Self {
            grace_ms: 1_500,
            protected: vec![
                "pkd".into(),
                "sshd".into(),
                "launchd".into(),
                "systemd".into(),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_percentiles() {
        let s = Stat::of(&(1..=100).map(f64::from).collect::<Vec<_>>());
        assert_eq!(s.min, 1.0);
        assert_eq!(s.max, 100.0);
        assert_eq!(s.p95, 95.0);
        assert_eq!(s.avg, 50.5);
        assert_eq!(Stat::of(&[]), Stat::default());
    }

    #[test]
    fn rule_reads_like_the_design() {
        let json = r#"{
            "id": "idle-storybook", "name": "Stop idle storybook",
            "when": {"on": "every", "minutes": 10},
            "if": [{"type": "process", "contains": "storybook"}, {"type": "idle_for", "minutes": 30}],
            "then": [{"do": "kill"}, {"do": "notify"}]
        }"#;
        let rule: Rule = serde_json::from_str(json).unwrap();
        assert!(rule.enabled);
        assert_eq!(rule.conditions.len(), 2);
        assert_eq!(
            rule.then[0],
            Action::Kill {
                mode: KillMode::Graceful
            }
        );
    }

    #[test]
    fn route_spec_is_flat() {
        let spec: RouteSpec =
            serde_json::from_str(r#"{"via":"cloudflare_quick","local_port":3000}"#).unwrap();
        assert_eq!(spec.kind, RouteKind::CloudflareQuick);
        assert_eq!(spec.kind.direction(), Direction::Outbound);
    }

    #[test]
    fn kill_target_shape() {
        let p: KillParams =
            serde_json::from_str(r#"{"target":{"type":"port","value":3000}}"#).unwrap();
        assert_eq!(p.target, Target::Port(3000));
        assert!(p.tree);
        assert_eq!(p.mode, KillMode::Graceful);
    }
}

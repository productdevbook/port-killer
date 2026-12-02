//! Routes: supervised tunnels out (Cloudflare, Tailscale) and forwards in (kubectl)
//!
//! Each provider is an external CLI we already expect developers to have. The
//! daemon owns the child process, watches its output for the moment it is
//! live, restarts inbound forwards when they drop, and stops anything with an
//! expiry when the time is up.
//!
//! Running routes are saved in the store and started again when `pkd` comes
//! back, so a named tunnel or a forward outlives a reboot or a crash. Only an
//! explicit stop, a failure or the expiry forgets one.

use crate::daemon::Daemon;
use portkiller_core::{Actor, Event, EventKind, now_ms};
use portkiller_proto::{
    Provider, Route, RouteKind, RouteSpec, RouteState, RpcError, methods::notify,
};
use portkiller_store::SavedRoute;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, Weak};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

const MAX_OUTBOUND_RESTARTS: u32 = 3;
/// A tunnel that is not live by then is failed with what it last said;
/// ngrok, for one, retries a bad network or token forever
const LIVE_TIMEOUT: Duration = Duration::from_secs(90);

struct Entry {
    route: Route,
    stop: Option<oneshot::Sender<String>>,
}

pub struct RouteManager {
    daemon: Weak<Daemon>,
    routes: Mutex<HashMap<String, Entry>>,
    next_id: AtomicU64,
    /// Routes stopped by a daemon shutdown stay saved for the next start
    shutting_down: AtomicBool,
}

impl RouteManager {
    pub fn new(daemon: Weak<Daemon>) -> Self {
        Self {
            daemon,
            routes: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            shutting_down: AtomicBool::new(false),
        }
    }

    pub fn list(&self) -> Vec<Route> {
        let mut routes: Vec<Route> = self
            .routes
            .lock()
            .unwrap()
            .values()
            .map(|e| e.route.clone())
            .collect();
        routes.sort_by_key(|r| r.started_at);
        routes
    }

    pub async fn start(&self, mut spec: RouteSpec) -> Result<Route, RpcError> {
        if let RouteKind::Custom {
            provider, command, ..
        } = &spec.kind
        {
            if command.is_empty() {
                spec.kind = self.provider(provider, spec.local_port).await?;
            }
        }
        // Serve and funnel both take the tailnet's HTTPS port 443: a second
        // route would replace the first, and stopping either turns 443 off
        if let Some(other) = self.list().into_iter().find(|r| {
            r.spec.kind.tool() == "tailscale"
                && spec.kind.tool() == "tailscale"
                && is_active(&r.state)
        }) {
            return Err(RpcError::invalid_params(format!(
                "Tailscale already serves :{} ({}); stop it first",
                other.spec.local_port, other.id
            )));
        }
        let tool = spec.kind.tool();
        if which(tool).is_none() {
            return Err(RpcError::new(
                RpcError::PROVIDER_UNAVAILABLE,
                format!("`{tool}` is not installed or not on PATH"),
            ));
        }
        let id = format!("route-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let now = now_ms();
        let expires_at = spec.expires_in_ms.map(|ms| now + ms);
        let route = self.launch(id, spec, now, expires_at);
        self.save(&route);
        Ok(route)
    }

    /// A `[[providers]]` entry from config.toml, else a built-in one, ready
    /// to run on `port`
    async fn provider(&self, name: &str, port: u16) -> Result<RouteKind, RpcError> {
        let Some(daemon) = self.daemon.upgrade() else {
            return Err(RpcError::internal("shutting down"));
        };
        let config = daemon.config.read().await;
        let builtin = Provider::builtin();
        let provider = config
            .providers
            .iter()
            .chain(&builtin)
            .find(|p| p.name == name)
            .filter(|p| !p.command.is_empty())
            .ok_or_else(|| {
                RpcError::new(
                    RpcError::PROVIDER_UNAVAILABLE,
                    format!("no provider `{name}` under [[providers]] in config.toml"),
                )
            })?;
        Ok(provider.kind(port))
    }

    /// Bring back the routes that were running when `pkd` last went away.
    /// Call once at startup, after the first scan.
    pub async fn restore(&self) {
        let Some(daemon) = self.daemon.upgrade() else {
            return;
        };
        let saved = match daemon.store.lock().unwrap().saved_routes() {
            Ok(saved) => saved,
            Err(e) => {
                tracing::warn!(error = %e, "cannot read saved routes");
                return;
            }
        };
        let now = now_ms();
        for r in saved {
            let n =
                r.id.strip_prefix("route-")
                    .and_then(|n| n.parse::<u64>().ok());
            if let Some(n) = n {
                self.next_id.fetch_max(n + 1, Ordering::Relaxed);
            }
            if let Some(pid) = r.pid {
                reap_orphan(&daemon, pid, &r.spec).await;
            }
            if r.expires_at.is_some_and(|t| t <= now) {
                forget(&daemon, &r.id);
                continue;
            }
            let port = r.spec.local_port;
            let via = via(&r.spec.kind);
            tracing::info!(id = %r.id, port, via, "restoring route");
            let mut e = Event::new(
                EventKind::Route,
                format!(":{port} {via} restored after restart"),
                Actor::System,
            );
            e.port = Some(port);
            daemon.record(e);

            let tool = r.spec.kind.tool().to_string();
            if which(&tool).is_none() {
                self.launch_failed(r, format!("`{tool}` is not installed or not on PATH"));
                continue;
            }
            self.launch(r.id, r.spec, r.started_at, r.expires_at);
        }
    }

    /// Register a route and start its supervisor
    fn launch(
        &self,
        id: String,
        spec: RouteSpec,
        started_at: u64,
        expires_at: Option<u64>,
    ) -> Route {
        let route = Route {
            id: id.clone(),
            direction: spec.kind.direction(),
            state: RouteState::Starting,
            address: None,
            started_at,
            expires_at,
            pid: None,
            spec: spec.clone(),
        };

        let (stop_tx, stop_rx) = oneshot::channel();
        self.routes.lock().unwrap().insert(
            id.clone(),
            Entry {
                route: route.clone(),
                stop: Some(stop_tx),
            },
        );

        let weak = self.daemon.clone();
        match &spec.kind {
            RouteKind::TailscaleServe | RouteKind::TailscaleFunnel => {
                let funnel = matches!(spec.kind, RouteKind::TailscaleFunnel);
                tokio::spawn(run_tailscale(
                    weak,
                    id.clone(),
                    spec.local_port,
                    funnel,
                    stop_rx,
                ));
            }
            _ => {
                tokio::spawn(supervise(weak, id.clone(), spec.clone(), stop_rx));
            }
        }

        if let Some(at) = expires_at {
            let weak = self.daemon.clone();
            let id = id.clone();
            let left = at.saturating_sub(now_ms());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(left)).await;
                if let Some(d) = weak.upgrade() {
                    let _ = d.routes.stop(&id, "expired").await;
                }
            });
        }
        route
    }

    fn launch_failed(&self, saved: SavedRoute, error: String) {
        let id = saved.id.clone();
        self.routes.lock().unwrap().insert(
            id.clone(),
            Entry {
                route: Route {
                    id: saved.id,
                    direction: saved.spec.kind.direction(),
                    state: RouteState::Starting,
                    address: None,
                    started_at: saved.started_at,
                    expires_at: saved.expires_at,
                    pid: None,
                    spec: saved.spec,
                },
                stop: None,
            },
        );
        self.update(&id, |r| r.state = RouteState::Failed { error });
    }

    fn save(&self, route: &Route) {
        let Some(daemon) = self.daemon.upgrade() else {
            return;
        };
        let saved = SavedRoute {
            id: route.id.clone(),
            spec: route.spec.clone(),
            started_at: route.started_at,
            expires_at: route.expires_at,
            pid: route.pid,
        };
        if let Err(e) = daemon.store.lock().unwrap().save_route(&saved) {
            tracing::warn!(error = %e, "failed to save route");
        }
    }

    pub async fn stop(&self, id: &str, reason: &str) -> Result<Route, RpcError> {
        let sender = {
            let mut routes = self.routes.lock().unwrap();
            let entry = routes
                .get_mut(id)
                .ok_or_else(|| RpcError::not_found(format!("no route `{id}`")))?;
            entry.stop.take()
        };
        if let Some(tx) = sender {
            let _ = tx.send(reason.to_string());
        }
        // Give the supervisor a moment to tear down and report
        for _ in 0..40 {
            if let Some(route) = self.get(id) {
                if matches!(
                    route.state,
                    RouteState::Stopped { .. } | RouteState::Failed { .. }
                ) {
                    return Ok(route);
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.get(id)
            .ok_or_else(|| RpcError::not_found(format!("no route `{id}`")))
    }

    pub async fn stop_for_port(&self, port: u16, reason: &str) -> usize {
        let ids: Vec<String> = self
            .list()
            .into_iter()
            .filter(|r| r.spec.local_port == port && is_active(&r.state))
            .map(|r| r.id)
            .collect();
        for id in &ids {
            let _ = self.stop(id, reason).await;
        }
        ids.len()
    }

    /// Stop every route for a daemon shutdown; they stay saved and come back
    /// with the next start
    pub async fn shutdown(&self) {
        self.shutting_down.store(true, Ordering::Relaxed);
        self.stop_all("pkd stopped").await;
    }

    pub async fn stop_all(&self, reason: &str) {
        let ids: Vec<String> = self
            .list()
            .into_iter()
            .filter(|r| is_active(&r.state))
            .map(|r| r.id)
            .collect();
        for id in ids {
            let _ = self.stop(&id, reason).await;
        }
    }

    fn get(&self, id: &str) -> Option<Route> {
        self.routes.lock().unwrap().get(id).map(|e| e.route.clone())
    }

    /// Apply a change, then tell subscribers and the activity log
    fn update(&self, id: &str, f: impl FnOnce(&mut Route)) {
        let (route, changed_state, changed_pid) = {
            let mut routes = self.routes.lock().unwrap();
            let Some(entry) = routes.get_mut(id) else {
                return;
            };
            let before = std::mem::discriminant(&entry.route.state);
            let pid = entry.route.pid;
            f(&mut entry.route);
            let after = std::mem::discriminant(&entry.route.state);
            (entry.route.clone(), before != after, pid != entry.route.pid)
        };
        let Some(daemon) = self.daemon.upgrade() else {
            return;
        };
        if !is_active(&route.state) {
            if !self.shutting_down.load(Ordering::Relaxed) {
                forget(&daemon, id);
            }
        } else if changed_pid {
            // Remembered so a crash's orphan can be stopped on the next start
            if let Err(e) = daemon.store.lock().unwrap().set_route_pid(id, route.pid) {
                tracing::warn!(error = %e, "failed to save route pid");
            }
        }
        daemon.publish(notify::ROUTE, &route);
        if changed_state {
            let mut e = Event::new(EventKind::Route, describe(&route), Actor::System);
            e.port = Some(route.spec.local_port);
            daemon.record(e);
        }
    }
}

fn forget(daemon: &Daemon, id: &str) {
    if let Err(e) = daemon.store.lock().unwrap().delete_route(id) {
        tracing::warn!(error = %e, "failed to forget route");
    }
}

/// A provider left behind by a daemon that crashed still holds the port the
/// restored route needs (kubectl) or keeps serving a stale tunnel. Stop it,
/// but only if that PID still runs the provider's executable.
async fn reap_orphan(daemon: &Daemon, pid: u32, spec: &RouteSpec) {
    let tool = spec.kind.tool();
    let tool = tool.rsplit(['/', '\\']).next().unwrap_or(tool);
    let ours = daemon
        .snapshot
        .read()
        .await
        .process(pid)
        .is_some_and(|p| p.name.trim_end_matches(".exe").eq_ignore_ascii_case(tool));
    if !ours {
        return;
    }
    tracing::info!(pid, tool, "stopping orphaned route process");
    // Its ports closing is plumbing, not activity
    daemon
        .helpers
        .lock()
        .unwrap()
        .insert(pid, (spec.local_port, now_ms()));
    let _ = tokio::task::spawn_blocking(move || {
        portkiller_core::kill::kill(pid, portkiller_core::KillOptions::default())
    })
    .await;
}

fn is_active(state: &RouteState) -> bool {
    !matches!(
        state,
        RouteState::Stopped { .. } | RouteState::Failed { .. }
    )
}

fn via(kind: &RouteKind) -> String {
    match kind {
        RouteKind::CloudflareQuick => "cloudflare quick".into(),
        RouteKind::CloudflareNamed { .. } => "cloudflare named".into(),
        RouteKind::TailscaleServe => "tailscale serve".into(),
        RouteKind::TailscaleFunnel => "tailscale funnel".into(),
        RouteKind::Kubectl { .. } => "kubectl".into(),
        RouteKind::Ngrok { .. } => "ngrok".into(),
        RouteKind::Custom { provider, .. } => provider.clone(),
    }
}

fn describe(route: &Route) -> String {
    let port = route.spec.local_port;
    let via = via(&route.spec.kind);
    match &route.state {
        RouteState::Starting => format!(":{port} starting {via}"),
        RouteState::Live => format!(
            ":{port} live via {via} at {}",
            route.address.as_deref().unwrap_or("?")
        ),
        RouteState::Reconnecting { attempt } => {
            format!(":{port} {via} reconnecting, try {attempt}")
        }
        RouteState::Stopped { reason } => format!(":{port} {via} stopped ({reason})"),
        RouteState::Failed { error } => format!(":{port} {via} failed: {error}"),
    }
}

fn command_for(spec: &RouteSpec) -> Command {
    let port = spec.local_port;
    match &spec.kind {
        RouteKind::CloudflareQuick => {
            let mut c = Command::new("cloudflared");
            c.args(["tunnel", "--no-autoupdate", "--url"])
                .arg(format!("http://localhost:{port}"));
            c
        }
        RouteKind::CloudflareNamed { tunnel, .. } => {
            let mut c = Command::new("cloudflared");
            c.args(["tunnel", "--no-autoupdate", "run", "--url"])
                .arg(format!("http://localhost:{port}"))
                .arg(tunnel);
            c
        }
        RouteKind::Ngrok { domain } => {
            let mut c = Command::new("ngrok");
            c.args([
                "http",
                &port.to_string(),
                "--log",
                "stdout",
                "--log-format",
                "json",
            ]);
            if let Some(d) = domain {
                let url = if d.contains("://") {
                    d.clone()
                } else {
                    format!("https://{d}")
                };
                c.args(["--url", &url]);
            }
            c
        }
        RouteKind::Kubectl {
            context,
            namespace,
            resource,
            remote_port,
        } => {
            let mut c = Command::new("kubectl");
            if let Some(ctx) = context {
                c.args(["--context", ctx]);
            }
            c.args(["-n", namespace, "port-forward", resource])
                .arg(format!("{port}:{remote_port}"));
            c
        }
        RouteKind::Custom { command, .. } => {
            let mut c = Command::new(&command[0]);
            c.args(&command[1..]);
            c
        }
        RouteKind::TailscaleServe | RouteKind::TailscaleFunnel => unreachable!("not supervised"),
    }
}

/// Recognise the "it is live" line in a provider's output
fn live_address(spec: &RouteSpec, line: &str) -> Option<String> {
    match &spec.kind {
        RouteKind::CloudflareQuick => line
            .split_whitespace()
            .find(|w| w.starts_with("https://") && w.contains(".trycloudflare.com"))
            .map(|w| w.trim_end_matches(['|', ' ']).to_string()),
        RouteKind::CloudflareNamed { hostname, .. } => line
            .contains("Registered tunnel connection")
            .then(|| format!("https://{hostname}")),
        RouteKind::Kubectl { .. } => line
            .contains("Forwarding from")
            .then(|| format!("localhost:{}", spec.local_port)),
        RouteKind::Custom { live, .. } => {
            if live.is_empty() || !line.contains(live.as_str()) {
                return None;
            }
            let clean = |w: &str| {
                w.trim_matches(|c: char| "|,;\"'()<>".contains(c))
                    .to_string()
            };
            let words: Vec<&str> = line.split_whitespace().collect();
            words
                .iter()
                .find(|w| w.contains("://"))
                .or_else(|| words.iter().find(|w| w.contains(live.as_str())))
                .map(|w| clean(w))
        }
        RouteKind::Ngrok { .. } => {
            let v: serde_json::Value = serde_json::from_str(line).ok()?;
            (v.get("msg")?.as_str()? == "started tunnel")
                .then(|| v.get("url")?.as_str().map(String::from))
                .flatten()
        }
        _ => None,
    }
}

/// The reason in a JSON log line (ngrok puts it in `err`), first line only
fn reason_of(line: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let err = v.get("err")?.as_str()?;
    let first = err.lines().map(str::trim).find(|l| !l.is_empty())?;
    (first != "<nil>").then(|| first.to_string())
}

async fn supervise(
    weak: Weak<Daemon>,
    id: String,
    spec: RouteSpec,
    mut stop_rx: oneshot::Receiver<String>,
) {
    let inbound = matches!(spec.kind, RouteKind::Kubectl { .. });
    if let RouteKind::CloudflareNamed { tunnel, hostname } = &spec.kind {
        let said = route_dns(tunnel, hostname).await;
        if let Some(d) = weak.upgrade() {
            let mut e = Event::new(
                EventKind::Route,
                format!(":{} cloudflare named: {hostname}: {said}", spec.local_port),
                Actor::System,
            );
            e.port = Some(spec.local_port);
            d.record(e);
        }
    }
    let mut attempt = 0u32;
    loop {
        let Some(daemon) = weak.upgrade() else { return };
        let mut cmd = command_for(&spec);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                daemon.routes.update(&id, |r| {
                    r.state = RouteState::Failed {
                        error: e.to_string(),
                    }
                });
                return;
            }
        };
        let pid = child.id();
        if let Some(pid) = pid {
            daemon
                .helpers
                .lock()
                .unwrap()
                .insert(pid, (spec.local_port, u64::MAX));
        }
        daemon.routes.update(&id, |r| r.pid = pid);

        let mut out = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut err = BufReader::new(child.stderr.take().unwrap()).lines();
        let mut last_line = String::new();
        let mut reason: Option<String> = None;
        let mut went_live = false;
        drop(daemon);

        let (mut out_open, mut err_open) = (true, true);
        let deadline = tokio::time::sleep(LIVE_TIMEOUT);
        tokio::pin!(deadline);
        let mut timed_out = false;
        let mut reported: Option<String> = None;
        let stopped: Option<String> = loop {
            let line = tokio::select! {
                reason = &mut stop_rx => break Some(reason.unwrap_or_else(|_| "stopped".into())),
                l = out.next_line(), if out_open => l.ok().flatten().or_else(|| { out_open = false; None }),
                l = err.next_line(), if err_open => l.ok().flatten().or_else(|| { err_open = false; None }),
                _ = child.wait() => break None,
                _ = &mut deadline, if !inbound && !went_live => {
                    timed_out = true;
                    break None;
                }
            };
            let Some(line) = line else { continue };
            // Say why it is not live yet, once per distinct reason
            if let Some(why) = reason_of(&line).filter(|_| !went_live) {
                if reported.as_ref() != Some(&why) {
                    if let Some(d) = weak.upgrade() {
                        let mut e = Event::new(
                            EventKind::Route,
                            format!(":{} {}: {why}", spec.local_port, via(&spec.kind)),
                            Actor::System,
                        );
                        e.port = Some(spec.local_port);
                        d.record(e);
                    }
                    reported = Some(why);
                }
            }
            if let Some(addr) = live_address(&spec, &line) {
                went_live = true;
                attempt = 0;
                if let Some(d) = weak.upgrade() {
                    if matches!(spec.kind, RouteKind::CloudflareQuick) {
                        // The URL is printed before its DNS record exists;
                        // stay `starting` until it answers
                        d.routes.update(&id, |r| r.address = Some(addr.clone()));
                        tokio::spawn(mark_live_when_reachable(weak.clone(), id.clone(), addr));
                    } else {
                        d.routes.update(&id, |r| {
                            r.state = RouteState::Live;
                            r.address = Some(addr);
                        });
                    }
                }
            }
            // ngrok's last words are often a plain "exiting"; the reason
            // came on an earlier line
            if reason_of(&line).is_some() {
                reason = Some(line.clone());
            }
            if !line.trim().is_empty() {
                last_line = line;
            }
        };

        let Some(daemon) = weak.upgrade() else { return };
        if let Some(pid) = pid {
            let mut helpers = daemon.helpers.lock().unwrap();
            if let Some(h) = helpers.get_mut(&pid) {
                h.1 = now_ms();
            }
        }
        if timed_out {
            let _ = child.kill().await;
            let error = match reason.as_deref().and_then(reason_of) {
                Some(why) => format!("not live after {}s: {why}", LIVE_TIMEOUT.as_secs()),
                None => format!("not live after {}s", LIVE_TIMEOUT.as_secs()),
            };
            daemon.routes.update(&id, |r| {
                r.state = RouteState::Failed { error };
                r.pid = None;
            });
            return;
        }
        if let Some(reason) = stopped {
            let _ = child.kill().await;
            daemon.routes.update(&id, |r| {
                r.state = RouteState::Stopped { reason };
                r.pid = None;
            });
            return;
        }

        // The provider exited on its own
        attempt += 1;
        let give_up = !inbound && (attempt > MAX_OUTBOUND_RESTARTS || !went_live);
        if give_up {
            let error = match reason.as_deref().and_then(reason_of) {
                Some(why) => why,
                None if last_line.is_empty() => "exited".to_string(),
                None => last_line.trim().to_string(),
            };
            daemon.routes.update(&id, |r| {
                r.state = RouteState::Failed { error };
                r.pid = None;
            });
            return;
        }
        daemon.routes.update(&id, |r| {
            r.state = RouteState::Reconnecting { attempt };
            r.pid = None;
        });
        drop(daemon);
        let backoff = Duration::from_secs(u64::from(2u32.saturating_pow(attempt.min(5))).min(30));
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            reason = &mut stop_rx => {
                if let Some(d) = weak.upgrade() {
                    d.routes.update(&id, |r| {
                        r.state = RouteState::Stopped { reason: reason.unwrap_or_else(|_| "stopped".into()) }
                    });
                }
                return;
            }
        }
    }
}

const REACHABLE_TIMEOUT: Duration = Duration::from_secs(90);

/// Poll a fresh public URL until it answers, resolving through DNS-over-HTTPS
/// so an early NXDOMAIN is not cached by the system resolver the user's
/// browser relies on. Gives up quietly and marks the route live anyway.
async fn mark_live_when_reachable(weak: Weak<Daemon>, id: String, url: String) {
    let deadline = tokio::time::Instant::now() + REACHABLE_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        if answers(&url).await {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    if let Some(d) = weak.upgrade() {
        d.routes.update(&id, |r| {
            if matches!(
                r.state,
                RouteState::Starting | RouteState::Reconnecting { .. }
            ) {
                r.state = RouteState::Live;
            }
        });
    }
}

/// Any HTTP response counts, even an error page from the local app
async fn answers(url: &str) -> bool {
    let out = Command::new("curl")
        .args(["-s", "-m", "5", "-w", "%{http_code}", "-o"])
        .arg(if cfg!(windows) { "NUL" } else { "/dev/null" })
        .args(["--doh-url", "https://cloudflare-dns.com/dns-query", url])
        .stdin(Stdio::null())
        .output()
        .await;
    out.is_ok_and(|o| o.stdout.first().is_some_and(|c| *c != b'0'))
}

/// `tailscale serve/funnel --bg` configures tailscaled and returns; there is
/// no child to supervise, so stopping turns the config off again
async fn run_tailscale(
    weak: Weak<Daemon>,
    id: String,
    port: u16,
    funnel: bool,
    stop_rx: oneshot::Receiver<String>,
) {
    let verb = if funnel { "funnel" } else { "serve" };
    let result = tailscale()
        .args([verb, "--bg", &port.to_string()])
        .output()
        .await;
    let Some(daemon) = weak.upgrade() else { return };
    match result {
        Ok(o) if o.status.success() => {
            let address = tailnet_name().await.map(|n| format!("https://{n}"));
            daemon.routes.update(&id, |r| {
                r.state = RouteState::Live;
                r.address = address;
            });
        }
        Ok(o) => {
            let error = String::from_utf8_lossy(&o.stderr).trim().to_string();
            daemon
                .routes
                .update(&id, |r| r.state = RouteState::Failed { error });
            return;
        }
        Err(e) => {
            daemon.routes.update(&id, |r| {
                r.state = RouteState::Failed {
                    error: e.to_string(),
                }
            });
            return;
        }
    }
    drop(daemon);

    let reason = stop_rx.await.unwrap_or_else(|_| "stopped".into());
    let _ = tailscale()
        .args([verb, "--https=443", "off"])
        .output()
        .await;
    if let Some(d) = weak.upgrade() {
        d.routes
            .update(&id, |r| r.state = RouteState::Stopped { reason });
    }
}

async fn tailnet_name() -> Option<String> {
    let out = tailscale().args(["status", "--json"]).output().await.ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let name = v.get("Self")?.get("DNSName")?.as_str()?;
    Some(name.trim_end_matches('.').to_string())
}

/// Find an executable on PATH, or where its app installs it
pub fn which(tool: &str) -> Option<std::path::PathBuf> {
    if tool.contains(['/', '\\']) {
        let path = std::path::PathBuf::from(tool);
        return path.is_file().then_some(path);
    }
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ""]
    } else {
        &[""]
    };
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths).find_map(|dir| {
                exts.iter()
                    .map(|ext| dir.join(format!("{tool}{ext}")))
                    .find(|p| p.is_file())
            })
        })
        .or_else(|| bundled(tool))
}

/// The Tailscale app on macOS (App Store or standalone) keeps its CLI in
/// the bundle and puts nothing on PATH
fn bundled(tool: &str) -> Option<std::path::PathBuf> {
    let path = match tool {
        "tailscale" if cfg!(target_os = "macos") => {
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale"
        }
        _ => return None,
    };
    let path = std::path::PathBuf::from(path);
    path.is_file().then_some(path)
}

/// `tailscale`, wherever it is
/// Point `hostname` at the tunnel (`cloudflared tunnel route dns`), so a
/// named route needs no DNS setup by hand. cloudflared never replaces an
/// existing record without `--overwrite-dns`, which this doesn't pass: a
/// hostname that already has one (pointing here or not) keeps it, and the
/// tunnel runs either way. Returns what cloudflared said, for the log.
async fn route_dns(tunnel: &str, hostname: &str) -> String {
    let run = Command::new("cloudflared")
        .args(["tunnel", "route", "dns", tunnel, hostname])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(30), run).await {
        Err(_) => "DNS route timed out".into(),
        Ok(Err(e)) => format!("DNS route not set: {e}"),
        Ok(Ok(out)) => {
            let text = String::from_utf8_lossy(&out.stderr).to_string()
                + &String::from_utf8_lossy(&out.stdout);
            let last = text.lines().map(str::trim).rfind(|l| !l.is_empty());
            let last = without_log_prefix(last.unwrap_or_default());
            if out.status.success() {
                format!("DNS {last}")
            } else {
                format!("DNS left as is ({last})")
            }
        }
    }
}

/// `2026-12-02T15:51:41Z INF Added CNAME …` → `Added CNAME …`
fn without_log_prefix(line: &str) -> &str {
    let mut parts = line.splitn(3, ' ');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(time), Some(level), Some(rest))
            if time.ends_with('Z')
                && level.len() == 3
                && level.chars().all(|c| c.is_ascii_uppercase()) =>
        {
            rest
        }
        _ => line,
    }
}

fn tailscale() -> Command {
    Command::new(which("tailscale").unwrap_or_else(|| "tailscale".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_cloudflared_log_prefix() {
        assert_eq!(
            without_log_prefix(
                "2026-12-02T15:51:41Z INF Added CNAME a.example.com which will route to this tunnel"
            ),
            "Added CNAME a.example.com which will route to this tunnel"
        );
        assert_eq!(
            without_log_prefix("failed to add route"),
            "failed to add route"
        );
    }

    fn spec(kind: RouteKind) -> RouteSpec {
        RouteSpec {
            kind,
            local_port: 3000,
            expires_in_ms: None,
        }
    }

    #[test]
    fn config_provider_runs_and_reads_its_address() {
        let config: portkiller_proto::Config = toml::from_str(
            r#"
            [[providers]]
            name = "bore"
            command = ["bore", "local", "{port}", "--to", "bore.pub"]
            live = "bore.pub:"

            [[providers]]
            name = "web"
            command = ["/opt/web/bin/tun", "--port={port}"]
            "#,
        )
        .unwrap();
        let bore = spec(config.providers[0].kind(3000));
        assert_eq!(bore.kind.tool(), "bore");
        let RouteKind::Custom { command, .. } = &bore.kind else {
            unreachable!()
        };
        assert_eq!(command, &["bore", "local", "3000", "--to", "bore.pub"]);
        assert_eq!(live_address(&bore, "connecting"), None);
        assert_eq!(
            live_address(&bore, "INFO listening at bore.pub:41234"),
            Some("bore.pub:41234".into())
        );

        // `live` defaults to https://, and a URL wins over the matched word
        let web = spec(config.providers[1].kind(8080));
        assert_eq!(web.kind.tool(), "/opt/web/bin/tun");
        assert_eq!(
            live_address(&web, "ready: (https://abc.example.dev)"),
            Some("https://abc.example.dev".into())
        );
        assert_eq!(via(&web.kind), "web");
    }

    #[test]
    fn inspectr_is_built_in() {
        let inspectr = Provider::builtin()
            .into_iter()
            .find(|p| p.name == "inspectr")
            .unwrap();
        let route = spec(inspectr.kind(3000));
        let RouteKind::Custom { command, .. } = &route.kind else {
            unreachable!()
        };
        assert_eq!(command[0], "inspectr");
        assert_eq!(command[2], "--backend=http://localhost:3000");
        // {free} became a real port, not the placeholder or 0
        let listen: u16 = command[1]
            .strip_prefix("--listen=127.0.0.1:")
            .unwrap()
            .parse()
            .unwrap();
        assert!(listen > 0);
        assert_eq!(
            live_address(
                &route,
                "Inspectr Ingress: https://brave-otter.in-spectr.dev"
            ),
            Some("https://brave-otter.in-spectr.dev".into())
        );
    }

    #[test]
    fn spots_quick_tunnel_url() {
        let line = "2026-11-02T10:00:00Z INF |  https://random-words-here.trycloudflare.com  |";
        assert_eq!(
            live_address(&spec(RouteKind::CloudflareQuick), line).as_deref(),
            Some("https://random-words-here.trycloudflare.com")
        );
        assert_eq!(
            live_address(&spec(RouteKind::CloudflareQuick), "INF Starting"),
            None
        );
    }

    #[test]
    fn spots_kubectl_forward() {
        let k = spec(RouteKind::Kubectl {
            context: None,
            namespace: "default".into(),
            resource: "svc/payments".into(),
            remote_port: 443,
        });
        assert_eq!(
            live_address(&k, "Forwarding from 127.0.0.1:3000 -> 443").as_deref(),
            Some("localhost:3000")
        );
    }

    #[test]
    fn spots_ngrok_url_and_reason() {
        let n = spec(RouteKind::Ngrok { domain: None });
        let live = r#"{"addr":"http://localhost:3000","lvl":"info","msg":"started tunnel","name":"command_line","obj":"tunnels","t":"2026-11-07T10:00:00Z","url":"https://ab12.ngrok-free.app"}"#;
        assert_eq!(
            live_address(&n, live).as_deref(),
            Some("https://ab12.ngrok-free.app")
        );
        assert_eq!(live_address(&n, r#"{"msg":"open config file"}"#), None);
        assert_eq!(live_address(&n, "not json"), None);

        let auth = r#"{"err":"authentication failed: Usage of ngrok requires a verified account and authtoken.\r\n\r\nSign up for an account: https://dashboard.ngrok.com/signup\r\n\r\nERR_NGROK_4018\r\n","lvl":"eror","msg":"session closing","obj":"tunnels.session"}"#;
        assert_eq!(
            reason_of(auth).as_deref(),
            Some(
                "authentication failed: Usage of ngrok requires a verified account and authtoken."
            )
        );
        assert_eq!(reason_of(r#"{"err":"<nil>","msg":"x"}"#), None);
        assert_eq!(reason_of("plain words"), None);
    }

    #[test]
    fn ngrok_command_line() {
        let n = spec(RouteKind::Ngrok {
            domain: Some("pk.example.dev".into()),
        });
        let cmd = command_for(&n);
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "http",
                "3000",
                "--log",
                "stdout",
                "--log-format",
                "json",
                "--url",
                "https://pk.example.dev"
            ]
        );
    }

    #[test]
    fn kubectl_command_line() {
        let k = spec(RouteKind::Kubectl {
            context: Some("prod-eu".into()),
            namespace: "pay".into(),
            resource: "svc/payments".into(),
            remote_port: 443,
        });
        let cmd = command_for(&k);
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "--context",
                "prod-eu",
                "-n",
                "pay",
                "port-forward",
                "svc/payments",
                "3000:443"
            ]
        );
    }
}

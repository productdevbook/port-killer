//! `pk`: PortKiller on the command line
//!
//! Talks to `pkd` when it is running. Without it, `pk`, `pk ls`, `pk kill`
//! and `pk free` still work by scanning in-process.

mod fmt;
mod helper;
mod local;
mod migrate;
mod service;
mod ui;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use fmt::{Table, bold, bytes, clock, coral, muted, parse_duration, uptime};
use portkiller_core::{Event, EventKind, Inventory, KillMode, Runtime, Service, now_ms};
use portkiller_proto::client::{Client, ClientError};
use portkiller_proto::{
    CompareQuery, CompareReport, CompareWatch, EventsQuery, HistoryQuery, KillOutcome, KillParams,
    ListPorts, PortRow, Route, RouteId, RouteKind, RouteSpec, RouteState, Rule, Sample, Status,
    Subscribe, Topic, methods as m,
};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "pk",
    version,
    about = "See and stop what is running on your ports"
)]
struct Cli {
    /// Print JSON instead of tables
    #[arg(long, global = true)]
    json: bool,

    /// Run on another machine over SSH (`user@host` or an ssh alias)
    #[arg(long, global = true, env = "PK_HOST")]
    host: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Services grouped by project (the default)
    Services,
    /// Every listening port, flat
    Ls {
        /// Include system processes and sockets of other users
        #[arg(short, long)]
        all: bool,
    },
    /// Stop whatever holds these ports, PIDs or services
    ///
    /// Targets: `3000` or `:3000` (port), `pid:1234`, `svc:<id>`
    Kill {
        #[arg(required = true)]
        targets: Vec<String>,
        /// Do not ask the process to exit first
        #[arg(short, long)]
        force: bool,
        /// Leave child processes running
        #[arg(long)]
        no_tree: bool,
    },
    /// Free a port, then run a command on it: `pk free 3000 -- pnpm dev`
    Free {
        port: u16,
        #[arg(last = true)]
        command: Vec<String>,
    },
    /// Stop every service in a project
    Stop { project: String },
    /// The activity log
    Events {
        /// Keep printing new events
        #[arg(short, long)]
        follow: bool,
        #[arg(long)]
        port: Option<u16>,
        #[arg(short = 'n', long, default_value_t = 30)]
        limit: u32,
    },
    /// Resource history of a port
    History {
        port: u16,
        /// How far back: 30m, 6h, 2d
        #[arg(long, default_value = "1h")]
        since: String,
    },
    /// Watch two or more running ports side by side. Bring your own load.
    Compare {
        #[arg(required = true, num_args = 2..)]
        ports: Vec<u16>,
        /// How long to sample
        #[arg(long = "for", default_value = "1m")]
        duration: String,
        /// Print a Markdown table, ready to paste
        #[arg(long)]
        markdown: bool,
        /// Also draw a share card (SVG) to this file
        #[arg(long, value_name = "FILE")]
        card: Option<PathBuf>,
        /// Square light card (1080×1080) instead of the wide dark one
        #[arg(long, requires = "card")]
        square: bool,
    },
    /// Draw a share card from a saved `pk compare --json` report
    Card {
        report: PathBuf,
        /// Where to write the SVG (default: next to the report)
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Square light card (1080×1080) instead of the wide dark one
        #[arg(long)]
        square: bool,
    },
    /// Make a local port reachable from elsewhere
    Expose {
        port: u16,
        #[arg(long, value_enum, default_value_t = Via::Quick)]
        via: Via,
        /// A provider from `[[providers]]` in config.toml, or the built-in
        /// `inspectr`, instead of --via
        #[arg(long, conflicts_with = "via")]
        provider: Option<String>,
        /// Named tunnel (with --via named)
        #[arg(long)]
        tunnel: Option<String>,
        /// Public hostname (with --via named), or a static domain on your
        /// ngrok account (with --via ngrok)
        #[arg(long)]
        hostname: Option<String>,
        /// Stop automatically after: 30m, 2h
        #[arg(long = "for")]
        duration: Option<String>,
    },
    /// Bring a Kubernetes service to localhost: `pk forward svc/api 8080:80`
    Forward {
        resource: String,
        /// LOCAL:REMOTE
        ports: String,
        #[arg(short, long, default_value = "default")]
        namespace: String,
        #[arg(long)]
        context: Option<String>,
    },
    /// Live and recent routes
    Routes,
    /// Full-screen live view: services, ports, routes, activity
    Ui,
    /// Bring over settings from the v3 app: favorites, watched ports,
    /// auto-kill rules, refresh interval, Kubernetes forwards
    Migrate {
        /// Read this file instead of the usual places: a `.plist` from
        /// `defaults export com.portkiller.app`, or v3's settings.json / config.json
        #[arg(long)]
        from: Option<std::path::PathBuf>,
        /// Show what would change without saving anything
        #[arg(long)]
        dry_run: bool,
        /// Keep matching the app: favorites and migrated rules removed there
        /// go here too; Kubernetes forwards are left alone (the apps run this
        /// after every edit)
        #[arg(long)]
        sync: bool,
    },
    /// Stop a route
    Unexpose { id: String },
    /// Ports on the machines listed under [[machines]] in config.toml
    Machines,
    /// Automations
    Rules,
    /// Relay stdin/stdout to the local pkd, so another machine's pkd can
    /// reach this one over `ssh <host> pk bridge`
    #[command(hide = true)]
    Bridge,
    /// Print a shell completion script: `pk completions zsh > _pk`
    Completions { shell: clap_complete::Shell },
    /// Manage the daemon
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
    /// The privileged helper: names root's and other users' sockets on
    /// macOS and Linux and spots ports already taken on Linux (install with
    /// sudo); counts bytes per port on Windows (from an administrator terminal)
    Helper {
        #[command(subcommand)]
        action: HelperAction,
    },
}

#[derive(Subcommand)]
enum HelperAction {
    Status,
    /// Install as a system service (systemd, launchd, Task Scheduler) and start it
    Install,
    Uninstall,
}

#[derive(Clone, Copy, ValueEnum)]
enum Via {
    /// Cloudflare quick tunnel, random URL, no account
    Quick,
    /// Cloudflare named tunnel on your domain
    Named,
    /// Tailscale serve, tailnet only
    Tailscale,
    /// Tailscale funnel, public
    Funnel,
    /// ngrok (run `ngrok config add-authtoken` once first)
    Ngrok,
}

#[derive(Subcommand)]
enum DaemonAction {
    Status,
    Start,
    Stop,
    /// Start pkd at login (launchd, systemd --user, Task Scheduler)
    Install,
    /// Remove the login item and stop pkd
    Uninstall,
}

#[tokio::main]
async fn main() {
    restore_sigpipe();
    let cli = match remote_argv() {
        Some(args) => Cli::parse_from(std::iter::once("pk".to_string()).chain(args)),
        None => Cli::parse(),
    };
    if let Err(e) = run(cli).await {
        eprintln!("{} {e:#}", coral("pk:"));
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    if let Some(host) = &cli.host {
        return on_host(host);
    }
    let json = cli.json;
    match cli.command.unwrap_or(Command::Services) {
        Command::Services => services(json).await,
        Command::Ls { all } => ls(all, json).await,
        Command::Kill {
            targets,
            force,
            no_tree,
        } => {
            let mode = if force {
                KillMode::Force
            } else {
                KillMode::Graceful
            };
            for t in targets {
                let outcome = kill(parse_target(&t)?, mode, !no_tree, "cli").await?;
                report_kill(&t, &outcome, json)?;
            }
            Ok(())
        }
        Command::Free { port, command } => free(port, command).await,
        Command::Stop { project } => {
            let outcome = kill(
                portkiller_proto::Target::Project(project.clone()),
                KillMode::Graceful,
                true,
                "cli",
            )
            .await?;
            report_kill(&project, &outcome, json)
        }
        Command::Events {
            follow,
            port,
            limit,
        } => events(follow, port, limit, json).await,
        Command::History { port, since } => history(port, &since, json).await,
        Command::Compare {
            ports,
            duration,
            markdown,
            card,
            square,
        } => compare(ports, &duration, markdown, json, card.map(|c| (c, square))).await,
        Command::Card {
            report,
            out,
            square,
        } => {
            let r: CompareReport = serde_json::from_slice(&std::fs::read(&report)?)?;
            let out = out.unwrap_or_else(|| report.with_extension("svg"));
            write_card(&r, &out, square)
        }
        Command::Expose {
            port,
            via,
            provider,
            tunnel,
            hostname,
            duration,
        } => {
            let kind = match via {
                // pkd fills in the command from config.toml
                _ if provider.is_some() => RouteKind::Custom {
                    provider: provider.unwrap_or_default(),
                    command: Vec::new(),
                    live: String::new(),
                },
                Via::Quick => RouteKind::CloudflareQuick,
                Via::Named => RouteKind::CloudflareNamed {
                    tunnel: tunnel.context("--via named needs --tunnel")?,
                    hostname: hostname.context("--via named needs --hostname")?,
                },
                Via::Tailscale => RouteKind::TailscaleServe,
                Via::Funnel => RouteKind::TailscaleFunnel,
                Via::Ngrok => RouteKind::Ngrok { domain: hostname },
            };
            start_route(kind, port, duration, json).await
        }
        Command::Forward {
            resource,
            ports,
            namespace,
            context,
        } => {
            let (local, remote) = ports
                .split_once(':')
                .context("ports must be LOCAL:REMOTE")?;
            let kind = RouteKind::Kubectl {
                context,
                namespace,
                resource,
                remote_port: remote.parse().context("bad remote port")?,
            };
            start_route(kind, local.parse().context("bad local port")?, None, json).await
        }
        Command::Routes => {
            let routes: Vec<Route> = daemon().await?.call(m::ROUTES_LIST, Value::Null).await?;
            if json {
                return print_json(&routes);
            }
            print_routes(&routes);
            Ok(())
        }
        Command::Unexpose { id } => {
            let route: Route = daemon().await?.call(m::ROUTES_STOP, RouteId { id }).await?;
            if json {
                return print_json(&route);
            }
            print_routes(&[route]);
            Ok(())
        }
        Command::Completions { shell } => {
            use clap::CommandFactory;
            clap_complete::generate(shell, &mut Cli::command(), "pk", &mut std::io::stdout());
            Ok(())
        }
        Command::Machines => machines(json).await,
        Command::Ui => ui::run().await,
        Command::Bridge => bridge().await,
        Command::Migrate {
            from,
            dry_run,
            sync,
        } => migrate_cmd(from, dry_run, sync, json).await,
        Command::Rules => {
            let rules: Vec<Rule> = daemon().await?.call(m::RULES_LIST, Value::Null).await?;
            if json {
                return print_json(&rules);
            }
            if rules.is_empty() {
                println!("No automations. Add them in the app or under [[rules]] in config.toml.");
            }
            for r in rules {
                let state = if r.enabled { "on " } else { "off" };
                println!(
                    "{state}  {}  {}",
                    bold(&r.name),
                    muted(&format!("{:?} → {} action(s)", r.when, r.then.len()))
                );
            }
            Ok(())
        }
        Command::Daemon { action } => daemon_cmd(action, json).await,
        Command::Helper { action } => helper_cmd(action, json),
    }
}

fn helper_cmd(action: HelperAction, json: bool) -> Result<()> {
    match action {
        HelperAction::Status => {
            let (installed, running) = (helper::is_installed(), helper::answers());
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "installed": installed, "running": running, "socket": helper::SOCKET })
                );
            } else {
                println!(
                    "helper {}{}",
                    if installed {
                        "installed"
                    } else {
                        "not installed"
                    },
                    if running { ", answering on " } else { "" }
                );
                if running {
                    println!("  {}", helper::SOCKET);
                }
            }
        }
        HelperAction::Install => {
            let exe = pkd_path().context("cannot find the `pkd` binary next to pk or on PATH")?;
            helper::install(&exe)?;
            for _ in 0..50 {
                if helper::answers() {
                    println!("helper installed and running; {}", helper::GIVES);
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            bail!("helper installed but not answering on {}", helper::SOCKET);
        }
        HelperAction::Uninstall => {
            if helper::uninstall()? {
                println!("helper removed");
            } else {
                println!("helper was not installed");
            }
        }
    }
    Ok(())
}

// ---- connection -----------------------------------------------------------

/// Connect, or `None` when pkd is not running
async fn try_daemon() -> Result<Option<Client>> {
    match Client::connect_default().await {
        Ok(c) => Ok(Some(c)),
        Err(ClientError::NotRunning(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

async fn daemon() -> Result<Client> {
    try_daemon()
        .await?
        .context("this needs the daemon; start it with `pk daemon start`")
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

// ---- services & ports -----------------------------------------------------

async fn inventory() -> Result<Inventory> {
    match try_daemon().await? {
        Some(mut c) => Ok(c.call(m::SERVICES_LIST, Value::Null).await?),
        None => Ok(local::Local::new()?.scan()?.1),
    }
}

async fn services(json: bool) -> Result<()> {
    let inv = inventory().await?;
    if json {
        return print_json(&inv);
    }
    if inv.services.is_empty() {
        println!(
            "Nothing is listening. {}",
            muted("(pk ls --all shows system ports)")
        );
        return Ok(());
    }
    let mut groups: Vec<(Option<&portkiller_core::Project>, Vec<&Service>)> = Vec::new();
    for s in &inv.services {
        let project = s.project_id.as_deref().and_then(|id| inv.project(id));
        match groups
            .iter_mut()
            .find(|(p, _)| p.map(|p| &p.id) == project.map(|p| &p.id))
        {
            Some((_, list)) => list.push(s),
            None => groups.push((project, vec![s])),
        }
    }
    for (project, list) in groups {
        match project {
            Some(p) => {
                let mut meta = Vec::new();
                if let Some(root) = &p.root {
                    meta.push(tilde(&root.display().to_string()));
                }
                if let Some(b) = &p.branch {
                    meta.push(b.clone());
                }
                println!("{}  {}", bold(&p.name), muted(&meta.join(" · ")));
            }
            None => println!("{}", bold("Other")),
        }
        let mut t = Table::new(&["port", "service", "runtime", "up", "mem", "cpu", "conns"]);
        for s in list {
            t.row(vec![
                s.ports
                    .iter()
                    .map(|p| format!(":{p}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                s.name.clone(),
                runtime_label(s),
                uptime(s.started_at),
                if s.rss_bytes > 0 {
                    bytes(s.rss_bytes)
                } else {
                    "—".into()
                },
                if s.pid.is_some() {
                    format!("{:.1}%", s.cpu_percent)
                } else {
                    "—".into()
                },
                s.connections.to_string(),
            ]);
        }
        t.print();
        println!();
    }
    Ok(())
}

fn runtime_label(s: &Service) -> String {
    match &s.source {
        portkiller_core::ServiceSource::Docker { image, .. } => format!("docker {image}"),
        _ if s.runtime == Runtime::Unknown => "—".into(),
        _ => serde_json::to_value(s.runtime)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
    }
}

fn tilde(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_string(),
    }
}

async fn ls(all: bool, json: bool) -> Result<()> {
    let rows: Vec<PortRow> = match try_daemon().await? {
        Some(mut c) => c.call(m::PORTS_LIST, ListPorts { all }).await?,
        None => {
            let (snap, inv) = local::Local::new()?.scan()?;
            let hosts = portkiller_core::hosts::read();
            snap.listeners
                .iter()
                .filter_map(|l| {
                    let process = l.pid.and_then(|p| snap.process(p)).cloned();
                    let system = l.pid.is_none()
                        || process.as_ref().is_some_and(|p| {
                            p.process_type == portkiller_core::ProcessType::System
                        });
                    if system && !all {
                        return None;
                    }
                    let service = inv.service_on_port(l.port);
                    Some(PortRow {
                        listener: l.clone(),
                        service_id: service.map(|s| s.id.clone()),
                        service: service.map(|s| s.name.clone()),
                        project: service
                            .and_then(|s| s.project_id.as_deref())
                            .and_then(|id| inv.project(id))
                            .map(|p| p.name.clone()),
                        hosts: hosts.get(&l.address).cloned().unwrap_or_default(),
                        process,
                    })
                })
                .collect()
        }
    };
    if json {
        return print_json(&rows);
    }
    let mut t = Table::new(&[
        "port", "address", "pid", "process", "service", "project", "user", "mem",
    ]);
    for r in &rows {
        let p = r.process.as_ref();
        t.row(vec![
            format!(":{}", r.listener.port),
            match r.hosts.first() {
                Some(host) => format!("{} ({host})", r.listener.address),
                None => r.listener.address.to_string(),
            },
            r.listener
                .pid
                .map(|p| p.to_string())
                .unwrap_or_else(|| "?".into()),
            p.map(|p| p.name.clone()).unwrap_or_else(|| "—".into()),
            r.service.clone().unwrap_or_default(),
            r.project.clone().unwrap_or_default(),
            p.and_then(|p| p.user.clone()).unwrap_or_default(),
            p.map(|p| bytes(p.rss_bytes)).unwrap_or_default(),
        ]);
    }
    if t.is_empty() {
        println!("Nothing is listening.");
    } else {
        t.print();
    }
    Ok(())
}

// ---- kill / free ----------------------------------------------------------

fn parse_target(s: &str) -> Result<portkiller_proto::Target> {
    use portkiller_proto::Target;
    if let Some(pid) = s.strip_prefix("pid:") {
        return Ok(Target::Pid(pid.parse().context("bad pid")?));
    }
    if let Some(id) = s.strip_prefix("svc:") {
        return Ok(Target::Service(id.to_string()));
    }
    let port = s.trim_start_matches(':');
    match port.parse::<u16>() {
        Ok(p) if p > 0 => Ok(Target::Port(p)),
        _ => bail!("`{s}` is not a port, pid:<n> or svc:<id>"),
    }
}

async fn kill(
    target: portkiller_proto::Target,
    mode: KillMode,
    tree: bool,
    client: &str,
) -> Result<KillOutcome> {
    kill_for(target, mode, tree, client, None).await
}

async fn kill_for(
    target: portkiller_proto::Target,
    mode: KillMode,
    tree: bool,
    client: &str,
    clash_for: Option<String>,
) -> Result<KillOutcome> {
    match try_daemon().await? {
        Some(mut c) => {
            let params = KillParams {
                target,
                mode,
                tree,
                client: Some(client.into()),
                clash_for,
            };
            Ok(c.call(m::KILL, params).await?)
        }
        None => local::Local::new()?.kill(&target, mode, tree),
    }
}

fn report_kill(what: &str, outcome: &KillOutcome, json: bool) -> Result<()> {
    if json {
        return print_json(outcome);
    }
    for pid in &outcome.stopped {
        println!("{} {what} (pid {pid})", coral("stopped"));
    }
    for id in &outcome.containers {
        println!("{} container {}", coral("stopped"), &id[..id.len().min(12)]);
    }
    for f in &outcome.failed {
        eprintln!("{} {what}: {}", coral("failed"), f.error);
    }
    if !outcome.failed.is_empty() {
        bail!(
            "{} of {} could not be stopped",
            outcome.failed.len(),
            outcome.failed.len() + outcome.stopped.len()
        );
    }
    Ok(())
}

async fn free(port: u16, command: Vec<String>) -> Result<()> {
    let wanted = if command.is_empty() {
        "pk free".to_string()
    } else {
        command.join(" ")
    };
    match kill_for(
        portkiller_proto::Target::Port(port),
        KillMode::Graceful,
        true,
        "pk free",
        Some(wanted),
    )
    .await
    {
        Ok(outcome) => report_kill(&format!(":{port}"), &outcome, false)?,
        Err(e) if e.to_string().contains("nothing") => {}
        Err(e) => return Err(e),
    }
    // Wait for the socket to actually close; TIME_WAIT can lag the process
    for _ in 0..30 {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let Some((program, args)) = command.split_first() else {
        println!(":{port} is free");
        return Ok(());
    };
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).env("PORT", port.to_string());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        bail!("cannot run `{program}`: {err}");
    }
    #[cfg(not(unix))]
    {
        let status = cmd
            .status()
            .with_context(|| format!("cannot run `{program}`"))?;
        std::process::exit(status.code().unwrap_or(1));
    }
}

// ---- activity & history ---------------------------------------------------

fn print_event(e: &Event) {
    let kind = match e.kind {
        EventKind::Opened => "OPEN",
        EventKind::Closed => "CLOSE",
        EventKind::Killed => "KILL",
        EventKind::Clash => "CLASH",
        EventKind::Rule => "RULE",
        EventKind::Route => "ROUTE",
    };
    let by = match &e.actor {
        portkiller_core::Actor::System => "system".to_string(),
        portkiller_core::Actor::User(c) => c.clone(),
        portkiller_core::Actor::Automation(n) => format!("rule: {n}"),
    };
    println!(
        "{}  {kind:<5}  {}  {}",
        muted(&clock(e.at)),
        e.text,
        muted(&by)
    );
}

async fn events(follow: bool, port: Option<u16>, limit: u32, json: bool) -> Result<()> {
    let mut c = daemon().await?;
    let mut list: Vec<Event> = c
        .call(
            m::EVENTS_LIST,
            EventsQuery {
                port,
                limit: Some(limit),
                ..Default::default()
            },
        )
        .await?;
    list.reverse();
    for e in &list {
        if json {
            println!("{}", serde_json::to_string(e)?);
        } else {
            print_event(e);
        }
    }
    if !follow {
        return Ok(());
    }
    let _: bool = c
        .call(
            m::SUBSCRIBE,
            Subscribe {
                topics: vec![Topic::Events],
            },
        )
        .await?;
    loop {
        let n = c.next_notification().await?;
        let e: Event = serde_json::from_value(n.params)?;
        if port.is_some() && e.port != port {
            continue;
        }
        if json {
            println!("{}", serde_json::to_string(&e)?);
        } else {
            print_event(&e);
        }
    }
}

async fn history(port: u16, since: &str, json: bool) -> Result<()> {
    let window = parse_duration(since).map_err(anyhow::Error::msg)?;
    let bucket = (window / 60).max(1_000);
    let samples: Vec<Sample> = daemon()
        .await?
        .call(
            m::HISTORY_GET,
            HistoryQuery {
                port,
                since: Some(now_ms() - window),
                bucket_ms: Some(bucket),
            },
        )
        .await?;
    if json {
        return print_json(&samples);
    }
    if samples.is_empty() {
        println!("No history for :{port} in the last {since}.");
        return Ok(());
    }
    let peak_cpu = samples.iter().map(|s| s.cpu_percent).fold(0.0, f32::max);
    let peak_mem = samples.iter().map(|s| s.rss_bytes).max().unwrap_or(0);
    println!(
        "{}  last {since}, {} points",
        bold(&format!(":{port}")),
        samples.len()
    );
    println!(
        "cpu   {}  peak {peak_cpu:.1}%",
        spark(samples.iter().map(|s| f64::from(s.cpu_percent)))
    );
    println!(
        "mem   {}  peak {}",
        spark(samples.iter().map(|s| s.rss_bytes as f64)),
        bytes(peak_mem)
    );
    println!(
        "conns {}",
        spark(samples.iter().map(|s| f64::from(s.connections)))
    );
    let total_in: u64 = samples.iter().map(|s| s.bytes_in).sum();
    let total_out: u64 = samples.iter().map(|s| s.bytes_out).sum();
    if total_in + total_out > 0 {
        println!(
            "in    {}  {}",
            spark(samples.iter().map(|s| s.bytes_in as f64)),
            bytes(total_in)
        );
        println!(
            "out   {}  {}",
            spark(samples.iter().map(|s| s.bytes_out as f64)),
            bytes(total_out)
        );
    }
    Ok(())
}

fn spark(values: impl Iterator<Item = f64>) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let v: Vec<f64> = values.collect();
    let max = v.iter().copied().fold(0.0, f64::max);
    v.iter()
        .map(|x| {
            if max <= 0.0 {
                BARS[0]
            } else {
                BARS[((x / max) * 7.0).round() as usize]
            }
        })
        .collect()
}

// ---- compare --------------------------------------------------------------

async fn compare(
    ports: Vec<u16>,
    duration: &str,
    markdown: bool,
    json: bool,
    card: Option<(PathBuf, bool)>,
) -> Result<()> {
    let ms = parse_duration(duration).map_err(anyhow::Error::msg)?;
    let mut caller = daemon().await?;
    let started = now_ms();
    let watched = ports.clone();
    let watch = tokio::spawn(async move {
        caller
            .call::<_, CompareReport>(
                m::COMPARE_WATCH,
                CompareWatch {
                    ports: watched,
                    duration_ms: ms,
                },
            )
            .await
    });

    // Live table on a second connection while the first waits for the report.
    // It goes to stderr and is erased, so stdout only gets the final table.
    if !json && std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        let mut live = daemon().await?;
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut drawn = 0;
        while !watch.is_finished() {
            ticker.tick().await;
            let elapsed = (now_ms() - started).min(ms);
            let mut lines = vec![format!(
                "{} {} / {}",
                muted("sampling"),
                fmt::duration_s(elapsed / 1_000),
                fmt::duration_s(ms / 1_000)
            )];
            let so_far: Result<CompareReport, _> = live
                .call(
                    m::COMPARE_REPORT,
                    CompareQuery {
                        ports: ports.clone(),
                        since: started,
                        until: None,
                    },
                )
                .await;
            if let Some(r) = so_far
                .ok()
                .filter(|r| r.rows.iter().any(|row| row.samples > 0))
            {
                let r = &r;
                lines.extend(compare_table(r));
            }
            let mut frame = "\x1b[1A\x1b[2K".repeat(drawn);
            for l in &lines {
                frame.push_str(l);
                frame.push('\n');
            }
            eprint!("{frame}");
            drawn = lines.len();
        }
        eprint!("{}", "\x1b[1A\x1b[2K".repeat(drawn));
    }
    let report = watch.await??;
    if let Some((path, square)) = &card {
        write_card(&report, path, *square)?;
    }

    if json {
        return print_json(&report);
    }
    if markdown {
        let lines = compare_lines();
        println!(
            "| | {} |",
            report
                .rows
                .iter()
                .map(compare_head)
                .collect::<Vec<_>>()
                .join(" | ")
        );
        println!("|---|{}", "---|".repeat(report.rows.len()));
        for (label, f) in &lines {
            println!(
                "| {label} | {} |",
                report.rows.iter().map(f).collect::<Vec<_>>().join(" | ")
            );
        }
        println!(
            "\n_{} of passive sampling with PortKiller_",
            fmt::duration_s((report.until - report.since) / 1_000)
        );
        return Ok(());
    }
    for line in compare_table(&report) {
        println!("{line}");
    }
    println!(
        "{}",
        muted("Share it: pk compare … --markdown or --card card.svg")
    );
    Ok(())
}

fn write_card(report: &CompareReport, path: &std::path::Path, square: bool) -> Result<()> {
    use portkiller_proto::card;
    let layout = if square {
        card::Layout::Square
    } else {
        card::Layout::Wide
    };
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "linux" => "Linux",
        "windows" => "Windows",
        other => other,
    };
    let date = jiff::Timestamp::from_millisecond(report.until as i64)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%-d %b %Y")
                .to_string()
        })
        .unwrap_or_default();
    let footer = format!("{os} {} · {date}", std::env::consts::ARCH);
    let svg = card::render(report, layout, &footer).map_err(anyhow::Error::msg)?;
    std::fs::write(path, svg)?;
    eprintln!("{} {}", muted("card"), path.display());
    Ok(())
}

fn compare_head(r: &portkiller_proto::CompareRow) -> String {
    format!(
        ":{} {}",
        r.port,
        r.service.clone().unwrap_or_else(|| "—".into())
    )
}

type Cell = Box<dyn Fn(&portkiller_proto::CompareRow) -> String>;

fn compare_lines() -> Vec<(&'static str, Cell)> {
    vec![
        (
            "runtime",
            Box::new(|r| {
                serde_json::to_value(r.runtime)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default()
            }),
        ),
        (
            "cpu avg",
            Box::new(|r| format!("{:.1}%", r.cpu_percent.avg)),
        ),
        (
            "cpu p95",
            Box::new(|r| format!("{:.1}%", r.cpu_percent.p95)),
        ),
        ("mem avg", Box::new(|r| bytes(r.rss_bytes.avg as u64))),
        ("mem peak", Box::new(|r| bytes(r.rss_bytes.max as u64))),
        (
            "conns peak",
            Box::new(|r| format!("{:.0}", r.connections.max)),
        ),
        ("traffic in", Box::new(|r| bytes(r.bytes_in))),
        ("traffic out", Box::new(|r| bytes(r.bytes_out))),
        ("restarts", Box::new(|r| r.restarts.to_string())),
        ("samples", Box::new(|r| r.samples.to_string())),
    ]
}

/// The side-by-side table, one string per line
fn compare_table(report: &CompareReport) -> Vec<String> {
    let widths: Vec<usize> = report
        .rows
        .iter()
        .map(|r| compare_head(r).chars().count().max(10))
        .collect();
    let mut out = Vec::new();
    let mut head = format!("{:<12}", "");
    for (r, w) in report.rows.iter().zip(&widths) {
        head.push_str(&format!("  {}", bold(&format!("{:<w$}", compare_head(r)))));
    }
    out.push(head);
    for (label, f) in &compare_lines() {
        let mut line = muted(&format!("{label:<12}"));
        for (r, w) in report.rows.iter().zip(&widths) {
            line.push_str(&format!("  {:<w$}", f(r)));
        }
        out.push(line);
    }
    out
}

// ---- routes ---------------------------------------------------------------

async fn start_route(
    kind: RouteKind,
    port: u16,
    duration: Option<String>,
    json: bool,
) -> Result<()> {
    let expires_in_ms = duration
        .map(|d| parse_duration(&d))
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let mut c = daemon().await?;
    let _: bool = c
        .call(
            m::SUBSCRIBE,
            Subscribe {
                topics: vec![Topic::Routes],
            },
        )
        .await?;
    let route: Route = c
        .call(
            m::ROUTES_START,
            RouteSpec {
                kind,
                local_port: port,
                expires_in_ms,
            },
        )
        .await?;
    // Wait until the provider reports live (or fails), so the URL is printed
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut latest = route;
    while matches!(latest.state, RouteState::Starting) {
        let n = tokio::time::timeout_at(deadline, c.next_notification()).await;
        let Ok(n) = n else { break };
        let r: Route = serde_json::from_value(n?.params)?;
        if r.id == latest.id {
            latest = r;
        }
    }
    if json {
        return print_json(&latest);
    }
    print_routes(&[latest]);
    Ok(())
}

fn print_routes(routes: &[Route]) {
    if routes.is_empty() {
        println!("No routes. Try `pk expose 3000`.");
        return;
    }
    let mut t = Table::new(&["id", "local", "via", "address", "state"]);
    for r in routes {
        t.row(vec![
            r.id.clone(),
            format!(":{}", r.spec.local_port),
            route_via(r),
            r.address.clone().unwrap_or_else(|| "—".into()),
            route_state(r),
        ]);
    }
    t.print();
}

fn route_via(r: &Route) -> String {
    if let RouteKind::Custom { provider, .. } = &r.spec.kind {
        return provider.clone();
    }
    serde_json::to_value(&r.spec.kind)
        .ok()
        .and_then(|v| v.get("via").and_then(|v| v.as_str().map(String::from)))
        .unwrap_or_default()
}

fn route_state(r: &Route) -> String {
    match &r.state {
        RouteState::Starting => "starting".into(),
        RouteState::Live => "live".into(),
        RouteState::Reconnecting { attempt } => format!("reconnecting ({attempt})"),
        RouteState::Stopped { reason } => format!("stopped: {reason}"),
        RouteState::Failed { error } => format!("failed: {error}"),
    }
}

/// Windows children inherit every inheritable handle, including the pipe
/// our stdout is (`pk daemon start | Out-Null`, ssh). A daemon holding it
/// keeps the reader waiting forever, so take the flag off our own handles;
/// the child gets its log file explicitly.
#[cfg(windows)]
fn keep_std_handles_private() {
    use std::ffi::c_void;
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE
    for which in [-10i32, -11, -12] {
        // SAFETY: plain Win32 calls on this process's own standard handles
        unsafe {
            let h = GetStdHandle(which as u32);
            if !h.is_null() && h as isize != -1 {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

// ---- bridge ---------------------------------------------------------------

async fn bridge() -> Result<()> {
    portkiller_proto::client::relay(
        &portkiller_proto::endpoint::Endpoint::default_for_user(),
        tokio::io::stdin(),
        tokio::io::stdout(),
    )
    .await?;
    // tokio reads stdin on a blocking thread that runtime shutdown would
    // wait on forever; the relay is done, so leave now
    std::process::exit(0)
}

// ---- v3 migration ----------------------------------------------------------

async fn migrate_cmd(
    from: Option<std::path::PathBuf>,
    dry_run: bool,
    sync: bool,
    json: bool,
) -> Result<()> {
    let sources = match from {
        Some(path) => vec![migrate::read_file(&path)?],
        None => migrate::discover()?,
    };
    if sources.is_empty() {
        if json {
            return print_json(&json!({ "sources": [] }));
        }
        println!("No v3 settings found on this machine.");
        return Ok(());
    }
    let mut c = daemon().await?;
    let mut config: portkiller_proto::Config = c.call(m::CONFIG_GET, Value::Null).await?;
    let routes: Vec<Route> = c.call(m::ROUTES_LIST, Value::Null).await?;

    let mut report = Vec::new();
    let mut changed = false;
    for v3 in &sources {
        let out = migrate::apply(v3, &mut config, sync);
        changed |= !out.is_empty();
        let mut forwards = Vec::new();
        for f in v3.forwards.iter().filter(|f| f.is_enabled && !sync) {
            let taken = routes.iter().any(|r| {
                r.spec.local_port == f.local_port
                    && !matches!(
                        r.state,
                        RouteState::Stopped { .. } | RouteState::Failed { .. }
                    )
            });
            let started = if v3.forwards_auto_start && !dry_run && !taken {
                let r: Result<Route, _> = c.call(m::ROUTES_START, f.spec()).await;
                match r {
                    Ok(r) => Some(Ok(r.id)),
                    Err(e) => Some(Err(e.to_string())),
                }
            } else {
                None
            };
            forwards.push((f, taken, started));
        }

        if json {
            report.push(json!({
                "source": v3.source,
                "favorites": out.favorites,
                "rules": out.rules,
                "settings": out.settings,
                "removed": out.removed,
                "forwards": forwards.iter().map(|(f, taken, started)| json!({
                    "name": f.name,
                    "local_port": f.local_port,
                    "running": taken,
                    "started": started.as_ref().and_then(|s| s.as_ref().ok()),
                    "error": started.as_ref().and_then(|s| s.as_ref().err()),
                })).collect::<Vec<_>>(),
                "unsupported": v3.unsupported,
            }));
            continue;
        }
        println!("{}", bold(&format!("From the {}", v3.source)));
        if out.is_empty() && forwards.is_empty() {
            println!("  nothing new");
        }
        if !out.favorites.is_empty() {
            let ports: Vec<String> = out.favorites.iter().map(|p| format!(":{p}")).collect();
            println!("  favorites   {}", ports.join(" "));
        }
        for r in &out.rules {
            println!("  rule        {r}");
        }
        for s in &out.settings {
            println!("  setting     {s}");
        }
        for r in &out.removed {
            println!("  removed     {r}");
        }
        for (f, taken, started) in &forwards {
            let line = match started {
                Some(Ok(id)) => format!("started as {id}"),
                Some(Err(e)) => format!("could not start: {e}"),
                None if *taken => "already running".into(),
                None => {
                    let ctx = match &f.kube_context {
                        Some(c) => format!(" --context {c}"),
                        None => String::new(),
                    };
                    format!(
                        "run `pk forward svc/{} {}:{} -n {}{ctx}`",
                        f.service, f.local_port, f.remote_port, f.namespace
                    )
                }
            };
            println!(
                "  forward     {} :{} {}",
                f.name,
                f.local_port,
                muted(&line)
            );
        }
        if !v3.unsupported.is_empty() {
            println!(
                "  {}",
                muted(&format!("not carried over: {}", v3.unsupported.join(", ")))
            );
        }
    }

    if changed && !dry_run {
        let _: portkiller_proto::Config = c.call(m::CONFIG_SET, &config).await?;
    }
    if json {
        return print_json(
            &json!({ "dry_run": dry_run, "saved": changed && !dry_run, "sources": report }),
        );
    }
    if dry_run {
        println!("{}", muted("Dry run: nothing was saved."));
    } else if changed {
        println!(
            "{}",
            muted("Saved to config.toml. The v3 app's own settings are untouched.")
        );
    }
    Ok(())
}

// ---- daemon ---------------------------------------------------------------

async fn daemon_cmd(action: DaemonAction, json: bool) -> Result<()> {
    match action {
        DaemonAction::Status => match try_daemon().await? {
            Some(mut c) => {
                let s: Status = c.call(m::DAEMON_STATUS, Value::Null).await?;
                if json {
                    return print_json(&s);
                }
                println!(
                    "{} v{} (pid {}), up {}",
                    bold("pkd running"),
                    s.version,
                    s.pid,
                    fmt::duration_s((now_ms() - s.started_at) / 1_000)
                );
                println!(
                    "  {} ports · {} services · {} projects · {} clients",
                    s.ports, s.services, s.projects, s.clients
                );
                println!(
                    "  scanning every {}s, last at {}",
                    s.scan_interval_ms / 1_000,
                    clock(s.last_scan_at)
                );
                println!("  {}", muted(&format!("socket {}", s.endpoint)));
                println!("  {}", muted(&format!("history {}", s.database)));
                println!("  {}", muted(&format!("config {}", s.config)));
                if service::is_installed() {
                    println!(
                        "  {}",
                        muted(&format!("starts at login ({})", service::describe()))
                    );
                }
                Ok(())
            }
            None => {
                if json {
                    return print_json(&json!({ "running": false }));
                }
                println!("pkd is not running. Start it with `pk daemon start`.");
                Ok(())
            }
        },
        DaemonAction::Start => {
            if try_daemon().await?.is_some() {
                println!("pkd is already running");
                return Ok(());
            }
            let exe = pkd_path().context("cannot find the `pkd` binary next to pk or on PATH")?;
            let log_dir = portkiller_proto::endpoint::state_dir();
            std::fs::create_dir_all(&log_dir)?;
            let log = std::fs::File::create(log_dir.join("pkd.log"))?;
            let mut cmd = std::process::Command::new(&exe);
            cmd.stdin(std::process::Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                // Own process group: Ctrl-C in this terminal must not stop it
                cmd.process_group(0);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
                keep_std_handles_private();
            }
            cmd.spawn()
                .with_context(|| format!("cannot start {}", exe.display()))?;
            for _ in 0..50 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                if try_daemon().await?.is_some() {
                    println!("pkd started");
                    return Ok(());
                }
            }
            bail!(
                "pkd did not come up; see {}",
                log_dir.join("pkd.log").display()
            )
        }
        DaemonAction::Install => {
            let exe = pkd_path().context("cannot find the `pkd` binary next to pk or on PATH")?;
            // Hand a manually started daemon over to the service manager
            if let Some(mut c) = try_daemon().await? {
                let _: bool = c.call(m::DAEMON_SHUTDOWN, Value::Null).await?;
                for _ in 0..30 {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    if try_daemon().await?.is_none() {
                        break;
                    }
                }
            }
            let log_dir = portkiller_proto::endpoint::state_dir();
            std::fs::create_dir_all(&log_dir)?;
            service::install(&exe, &log_dir.join("pkd.log"))?;
            // A logon task plus `--supervise` and the first scan can take a
            // while on Windows
            for _ in 0..150 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                if try_daemon().await?.is_some() {
                    println!("pkd installed as a {} and running", service::describe());
                    return Ok(());
                }
            }
            bail!(
                "installed as a {}, but pkd did not come up; see {}",
                service::describe(),
                log_dir.join("pkd.log").display()
            )
        }
        DaemonAction::Uninstall => {
            // A clean shutdown first, so a supervising parent exits with it
            if let Some(mut c) = try_daemon().await? {
                let _: Result<bool, _> = c.call(m::DAEMON_SHUTDOWN, Value::Null).await;
            }
            if service::uninstall()? {
                println!("removed the {}; pkd stopped", service::describe());
            } else {
                println!("pkd is not installed as a login item");
            }
            Ok(())
        }
        DaemonAction::Stop => match try_daemon().await? {
            Some(mut c) => {
                let _: bool = c.call(m::DAEMON_SHUTDOWN, Value::Null).await?;
                println!("pkd stopped");
                Ok(())
            }
            None => {
                println!("pkd is not running");
                Ok(())
            }
        },
    }
}

/// `pk --remote-argv <token>`: arguments sent by `pk --host` or `pkd`
/// from another machine, see `portkiller_proto::remote`
fn remote_argv() -> Option<Vec<String>> {
    let mut args = std::env::args().skip(1);
    if args.next()? != portkiller_proto::remote::ARGV_FLAG {
        return None;
    }
    match args
        .next()
        .and_then(|t| portkiller_proto::remote::decode_argv(&t))
    {
        Some(a) => Some(a),
        None => {
            eprintln!("pk: bad {}", portkiller_proto::remote::ARGV_FLAG);
            std::process::exit(2);
        }
    }
}

/// Re-run this exact command on `host` with the local terminal attached
fn on_host(host: &str) -> Result<()> {
    let mut args = Vec::new();
    let mut raw = std::env::args().skip(1);
    while let Some(a) = raw.next() {
        if a == "--host" {
            raw.next();
        } else if !a.starts_with("--host=") {
            args.push(a);
        }
    }
    use portkiller_proto::remote;
    let probe = std::process::Command::new("ssh")
        .args(remote::probe_args(host))
        .stdin(std::process::Stdio::null())
        .output()
        .context("cannot run ssh")?;
    if !probe.status.success() {
        eprint!("{}", String::from_utf8_lossy(&probe.stderr));
        std::process::exit(probe.status.code().unwrap_or(255));
    }
    let shell = remote::Shell::from_probe(&String::from_utf8_lossy(&probe.stdout));
    let tty = std::io::IsTerminal::is_terminal(&std::io::stdout());
    let status = std::process::Command::new("ssh")
        .args(remote::ssh_args(host, shell, &args, tty))
        .status()
        .context("cannot run ssh")?;
    std::process::exit(status.code().unwrap_or(1));
}

async fn machines(json: bool) -> Result<()> {
    let list: Vec<portkiller_proto::MachineStatus> =
        daemon().await?.call(m::MACHINES_LIST, Value::Null).await?;
    if json {
        return print_json(&list);
    }
    if list.is_empty() {
        println!(
            "No machines. Add them to config.toml:\n\n  [[machines]]\n  name = \"build box\"\n  ssh = \"me@buildbox\""
        );
        return Ok(());
    }
    let mut t = Table::new(&["MACHINE", "SSH", "SERVICES", "PORTS", "STATUS"]);
    for mch in &list {
        let (services, ports, status) = match (&mch.inventory, &mch.error) {
            (Some(inv), _) => (
                inv.services
                    .iter()
                    .filter(|s| s.process_type != portkiller_core::ProcessType::System)
                    .count()
                    .to_string(),
                inv.services
                    .iter()
                    .filter(|s| s.process_type != portkiller_core::ProcessType::System)
                    .flat_map(|s| s.ports.iter().map(|p| format!(":{p}")))
                    .take(6)
                    .collect::<Vec<_>>()
                    .join(" "),
                if mch.live {
                    "live".to_string()
                } else {
                    "ok".to_string()
                },
            ),
            (None, e) => ("—".into(), String::new(), e.clone().unwrap_or_default()),
        };
        t.row(vec![
            bold(&mch.name),
            muted(&mch.ssh),
            services,
            ports,
            status,
        ]);
    }
    t.print();
    println!(
        "{}",
        muted("Details: pk --host <ssh> (any command runs there, e.g. pk --host box kill :3000)")
    );
    Ok(())
}

/// Rust ignores SIGPIPE, so `pk ls | head` panics on the closed pipe. A CLI
/// should just exit quietly like every other filter.
fn restore_sigpipe() {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn signal(signum: i32, handler: usize) -> usize;
        }
        const SIGPIPE: i32 = 13;
        const SIG_DFL: usize = 0;
        // SAFETY: called once at startup before any threads write to stdout
        unsafe {
            signal(SIGPIPE, SIG_DFL);
        }
    }
}

fn pkd_path() -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) { "pkd.exe" } else { "pkd" };
    let sibling = std::env::current_exe().ok()?.with_file_name(name);
    if sibling.is_file() {
        return Some(sibling);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use portkiller_proto::Target;

    #[test]
    fn targets() {
        assert_eq!(parse_target("3000").unwrap(), Target::Port(3000));
        assert_eq!(parse_target(":5173").unwrap(), Target::Port(5173));
        assert_eq!(parse_target("pid:42").unwrap(), Target::Pid(42));
        assert_eq!(
            parse_target("svc:pid:42").unwrap(),
            Target::Service("pid:42".into())
        );
        assert!(parse_target("0").is_err());
        assert!(parse_target("web").is_err());
    }

    #[test]
    fn sparkline() {
        assert_eq!(spark([0.0, 50.0, 100.0].into_iter()), "▁▅█");
        assert_eq!(spark([0.0, 0.0].into_iter()), "▁▁");
    }
}

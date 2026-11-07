//! Automations: When … If … Then
//!
//! Event rules run as scans report changes; `every` rules run on a timer
//! against every service. Actions run in their own task so a slow webhook
//! never delays a scan.

use crate::daemon::Daemon;
use crate::kill;
use portkiller_core::{Actor, Event, EventKind, Runtime, Service, now_ms};
use portkiller_proto::{Action, Alert, Condition, Rule, Target, Trigger, methods::notify};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// What a rule is evaluated against
#[derive(Debug, Clone, Default)]
struct Context {
    port: Option<u16>,
    pid: Option<u32>,
    process: Option<String>,
    service: Option<String>,
    project: Option<String>,
    runtime: Option<Runtime>,
    started_at: Option<u64>,
    rss_bytes: Option<u64>,
    text: String,
}

pub async fn on_events(daemon: &Arc<Daemon>, events: &[Event]) {
    if events.is_empty() {
        return;
    }
    let rules = daemon.config.read().await.rules.clone();
    for event in events {
        let trigger = match event.kind {
            EventKind::Opened => Trigger::Opened,
            EventKind::Closed => Trigger::Closed,
            EventKind::Clash => Trigger::Clash,
            _ => continue,
        };
        let ctx = context_for_event(daemon, event).await;
        for rule in rules.iter().filter(|r| r.enabled && r.when == trigger) {
            if matches(daemon, rule, &ctx).await {
                fire(daemon.clone(), rule.clone(), ctx.clone());
            }
        }
    }
}

/// Timer for `every` rules
pub async fn run(daemon: Arc<Daemon>) {
    let mut last_run: HashMap<String, u64> = HashMap::new();
    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(60)) => {}
            _ = daemon.shutdown.notified() => return,
        }
        let rules = daemon.config.read().await.rules.clone();
        let now = now_ms();
        for rule in rules.iter().filter(|r| r.enabled) {
            let Trigger::Every { minutes } = rule.when else {
                continue;
            };
            let due = last_run
                .get(&rule.id)
                .is_none_or(|t| now - t >= u64::from(minutes.max(1)) * 60_000);
            if !due {
                continue;
            }
            last_run.insert(rule.id.clone(), now);
            let services = daemon.inventory.read().await.services.clone();
            for service in &services {
                let ctx = context_for_service(daemon.as_ref(), service).await;
                if matches(&daemon, rule, &ctx).await {
                    fire(daemon.clone(), rule.clone(), ctx);
                }
            }
        }
    }
}

async fn context_for_event(daemon: &Daemon, event: &Event) -> Context {
    let inventory = daemon.inventory.read().await;
    let service = event.port.and_then(|p| inventory.service_on_port(p));
    let mut ctx = match service {
        Some(s) if event.kind == EventKind::Opened => service_context(&inventory, s),
        _ => Context::default(),
    };
    ctx.port = event.port;
    ctx.pid = event.pid.or(ctx.pid);
    ctx.process = event.process.clone().or(ctx.process);
    if ctx.project.is_none() {
        ctx.project = event
            .project_id
            .as_deref()
            .and_then(|id| inventory.project(id))
            .map(|p| p.name.clone());
    }
    ctx.text = event.text.clone();
    ctx
}

async fn context_for_service(daemon: &Daemon, service: &Service) -> Context {
    let inventory = daemon.inventory.read().await;
    service_context(&inventory, service)
}

fn service_context(inventory: &portkiller_core::Inventory, s: &Service) -> Context {
    Context {
        port: s.ports.first().copied(),
        pid: s.pid,
        process: Some(s.name.clone()),
        service: Some(s.name.clone()),
        project: s
            .project_id
            .as_deref()
            .and_then(|id| inventory.project(id))
            .map(|p| p.name.clone()),
        runtime: Some(s.runtime),
        started_at: (s.started_at > 0).then_some(s.started_at),
        rss_bytes: Some(s.rss_bytes),
        text: format!(
            "{} on :{}",
            s.name,
            s.ports.first().copied().unwrap_or_default()
        ),
    }
}

async fn matches(daemon: &Daemon, rule: &Rule, ctx: &Context) -> bool {
    for c in &rule.conditions {
        let ok = match c {
            Condition::Port { from, to } => ctx.port.is_some_and(|p| (*from..=*to).contains(&p)),
            Condition::Process { contains } => {
                let needle = contains.to_lowercase();
                [&ctx.process, &ctx.service]
                    .into_iter()
                    .flatten()
                    .any(|n| name_matches(&n.to_lowercase(), &needle))
            }
            Condition::Project { name } => ctx.project.as_deref() == Some(name.as_str()),
            Condition::Runtime { runtime } => ctx.runtime == Some(*runtime),
            Condition::UptimeOver { minutes } => ctx.started_at.is_some_and(|start| {
                (now_ms() / 1_000).saturating_sub(start) >= u64::from(*minutes) * 60
            }),
            Condition::MemoryOver { megabytes } => {
                ctx.rss_bytes.is_some_and(|b| b >= megabytes * 1024 * 1024)
            }
            Condition::IdleFor { minutes } => match ctx.port {
                Some(port) => idle_for(daemon, port, *minutes),
                None => false,
            },
        };
        if !ok {
            return false;
        }
    }
    true
}

/// No connections in every sample of the window, and history covers all of it
fn idle_for(daemon: &Daemon, port: u16, minutes: u32) -> bool {
    let now = now_ms();
    let since = now.saturating_sub(u64::from(minutes) * 60_000);
    let store = daemon.store.lock().unwrap();
    let covered = store
        .first_seen(port)
        .ok()
        .flatten()
        .is_some_and(|t| t <= since);
    covered
        && store
            .samples(port, since, now)
            .map(|s| !s.is_empty() && s.iter().all(|s| s.connections == 0))
            .unwrap_or(false)
}

type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

fn fire(daemon: Arc<Daemon>, rule: Rule, ctx: Context) {
    let task: BoxFuture = Box::pin(async move {
        let actor = Actor::Automation(rule.name.clone());
        let mut done = Vec::new();
        for action in &rule.then {
            match run_action(&daemon, action, &ctx, &actor).await {
                Ok(what) => done.push(what),
                Err(e) => {
                    tracing::warn!(rule = %rule.name, error = %e, "automation action failed");
                    done.push(format!("failed: {e}"));
                }
            }
        }
        let mut event = Event::new(
            EventKind::Rule,
            format!("{}: {} ({})", rule.name, done.join(", "), ctx.text),
            actor,
        )
        .pid(ctx.pid)
        .process(ctx.process.clone());
        event.port = ctx.port;
        daemon.record(event);
    });
    tokio::spawn(task);
}

async fn run_action(
    daemon: &Arc<Daemon>,
    action: &Action,
    ctx: &Context,
    actor: &Actor,
) -> anyhow::Result<String> {
    match action {
        Action::Kill { mode } => {
            let target = match (ctx.pid, ctx.port) {
                (Some(pid), _) => Target::Pid(pid),
                (None, Some(port)) => Target::Port(port),
                _ => anyhow::bail!("nothing to stop"),
            };
            let stop: Pin<Box<dyn Future<Output = _> + Send + '_>> =
                Box::pin(kill::stop(daemon, &target, *mode, true, actor.clone()));
            let outcome = stop.await?;
            if let Some(f) = outcome.failed.first() {
                anyhow::bail!("{}", f.error);
            }
            Ok("stopped".into())
        }
        Action::Notify { message } => {
            daemon.publish(
                notify::ALERT,
                &Alert {
                    title: match actor {
                        Actor::Automation(name) => name.clone(),
                        _ => "PortKiller".into(),
                    },
                    body: message.clone().unwrap_or_else(|| ctx.text.clone()),
                    port: ctx.port,
                },
            );
            Ok("notified".into())
        }
        Action::Webhook { url } => {
            let body = serde_json::json!({
                "port": ctx.port, "pid": ctx.pid, "process": ctx.process,
                "project": ctx.project, "text": ctx.text, "at": now_ms(),
            });
            post_json(url, &body).await?;
            Ok("webhook sent".into())
        }
        Action::Exec { command } => {
            let status = shell(command)
                .env(
                    "PK_PORT",
                    ctx.port.map(|p| p.to_string()).unwrap_or_default(),
                )
                .env("PK_PID", ctx.pid.map(|p| p.to_string()).unwrap_or_default())
                .env("PK_EVENT", &ctx.text)
                .status()
                .await?;
            anyhow::ensure!(status.success(), "`{command}` exited with {status}");
            Ok("command ran".into())
        }
        Action::StopRoutes => {
            let port = ctx.port.ok_or_else(|| anyhow::anyhow!("no port"))?;
            let n = daemon
                .routes
                .stop_for_port(port, "stopped by automation")
                .await;
            Ok(format!("{n} route(s) stopped"))
        }
    }
}

fn shell(command: &str) -> tokio::process::Command {
    if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", command]);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", command]);
        c
    }
}

/// POST with the system curl: present on macOS, Windows 10+ and nearly every
/// Linux, and it keeps a TLS stack out of the daemon
async fn post_json(url: &str, body: &serde_json::Value) -> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    anyhow::ensure!(
        url.starts_with("https://") || url.starts_with("http://"),
        "webhook URL must be http(s)"
    );
    let mut child = tokio::process::Command::new("curl")
        .args([
            "-fsS",
            "-m",
            "10",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
        ])
        .args(["--data-binary", "@-", url])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(body.to_string().as_bytes()).await?;
    }
    let status = child.wait().await?;
    anyhow::ensure!(status.success(), "webhook returned an error ({status})");
    Ok(())
}

/// Substring match, or a whole-name glob when the pattern has a `*`
/// (`node*`, as v3 auto-kill rules were written)
fn name_matches(name: &str, pattern: &str) -> bool {
    if !pattern.contains('*') {
        return name.contains(pattern);
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if name.len() < first.len() + last.len() || !name.starts_with(first) || !name.ends_with(last) {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_patterns() {
        assert!(name_matches("storybook", "story"));
        assert!(name_matches("node", "node*"));
        assert!(name_matches("nodemon", "node*"));
        assert!(!name_matches("bun node", "node*"));
        assert!(name_matches("python3.12", "py*3*"));
        assert!(name_matches("uvicorn", "*corn"));
        assert!(!name_matches("ab", "a*b*b"));
        assert!(name_matches("anything", "*"));
    }
}

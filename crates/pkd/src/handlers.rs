//! Method dispatch

use crate::daemon::Daemon;
use crate::{compare, config, kill, machines, scanloop};
use portkiller_core::{Actor, Event, EventKind, Inventory, ProcessType, now_ms};
use portkiller_proto::{
    CompareQuery, CompareWatch, Config, EventsQuery, HistoryQuery, KillParams, ListPorts,
    PROTOCOL_VERSION, PortRow, RouteId, RouteSpec, RpcError, Rule, Status, Target, methods as m,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::Arc;

pub async fn dispatch(
    daemon: &Arc<Daemon>,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        m::DAEMON_STATUS => reply(status(daemon).await),
        m::DAEMON_SHUTDOWN => {
            daemon.shutdown.notify_waiters();
            reply(true)
        }
        m::SCAN_NOW => {
            scanloop::scan_once(daemon)
                .await
                .map_err(RpcError::internal)?;
            reply(daemon.inventory.read().await.clone())
        }
        m::SERVICES_LIST => reply(daemon.inventory.read().await.clone()),
        m::PORTS_LIST => {
            let q: ListPorts = parse_or_default(params)?;
            reply(ports(daemon, q).await)
        }
        m::KILL => {
            let p: KillParams = parse(params)?;
            let actor = Actor::User(p.client.clone().unwrap_or_else(|| "client".into()));
            let outcome = kill::stop(daemon, &p.target, p.mode, p.tree, actor.clone()).await?;
            if let (Some(wanted), Target::Port(port)) = (&p.clash_for, &p.target) {
                let freed = outcome.stopped.len() + outcome.containers.len();
                if freed > 0 {
                    let mut e = Event::new(
                        EventKind::Clash,
                        format!(":{port} was taken; freed it for `{wanted}`"),
                        actor,
                    );
                    e.port = Some(*port);
                    daemon.record(e);
                }
            }
            reply(outcome)
        }
        m::EVENTS_LIST => {
            let q: EventsQuery = parse_or_default(params)?;
            let events = daemon
                .store
                .lock()
                .unwrap()
                .events(&q)
                .map_err(RpcError::internal)?;
            reply(events)
        }
        m::HISTORY_GET => {
            let q: HistoryQuery = parse(params)?;
            let until = now_ms();
            let since = q.since.unwrap_or(until.saturating_sub(60 * 60 * 1_000));
            let store = daemon.store.lock().unwrap();
            let samples = match q.bucket_ms {
                Some(b) => store.history(q.port, since, until, b),
                None => store.samples(q.port, since, until),
            }
            .map_err(RpcError::internal)?;
            reply(samples)
        }
        m::COMPARE_WATCH => reply(compare::watch(daemon, parse::<CompareWatch>(params)?).await?),
        m::COMPARE_REPORT => reply(compare::report(daemon, parse::<CompareQuery>(params)?).await?),
        m::RULES_LIST => reply(daemon.config.read().await.rules.clone()),
        m::RULES_SET => {
            let rules: Vec<Rule> = parse(params)?;
            let mut ids = std::collections::HashSet::new();
            if let Some(dup) = rules.iter().find(|r| !ids.insert(r.id.as_str())) {
                return Err(RpcError::invalid_params(format!(
                    "duplicate rule id `{}`",
                    dup.id
                )));
            }
            let mut c = daemon.config.read().await.clone();
            c.rules = rules;
            reply(save_config(daemon, c).await?.rules)
        }
        m::ROUTES_LIST => reply(daemon.routes.list()),
        m::MACHINES_LIST => reply(machines::list(daemon).await),
        m::ROUTES_START => reply(daemon.routes.start(parse::<RouteSpec>(params)?).await?),
        m::ROUTES_STOP => {
            let RouteId { id } = parse(params)?;
            reply(daemon.routes.stop(&id, "stopped by user").await?)
        }
        m::CONFIG_GET => reply(daemon.config.read().await.clone()),
        m::CONFIG_SET => reply(save_config(daemon, parse::<Config>(params)?).await?),
        other => Err(RpcError::method_not_found(other)),
    }
}

async fn save_config(daemon: &Daemon, c: Config) -> Result<Config, RpcError> {
    config::save(&daemon.paths.config, &c).map_err(RpcError::internal)?;
    *daemon.config.write().await = c.clone();
    daemon.wake.notify_one();
    Ok(c)
}

async fn status(daemon: &Daemon) -> Status {
    let snapshot = daemon.snapshot.read().await;
    let inventory = daemon.inventory.read().await;
    let mut ports: Vec<u16> = snapshot.listeners.iter().map(|l| l.port).collect();
    ports.dedup();
    Status {
        version: portkiller_core::VERSION.into(),
        protocol: PROTOCOL_VERSION,
        pid: std::process::id(),
        started_at: daemon.started_at,
        last_scan_at: snapshot.taken_at,
        scan_interval_ms: daemon.interval_ms(),
        ports: ports.len(),
        services: inventory.services.len(),
        projects: inventory.projects.len(),
        clients: daemon.clients.load(std::sync::atomic::Ordering::Relaxed),
        endpoint: daemon.paths.endpoint.clone(),
        database: daemon.paths.database.display().to_string(),
        config: daemon.paths.config.display().to_string(),
    }
}

async fn ports(daemon: &Daemon, q: ListPorts) -> Vec<PortRow> {
    let hide_system = !q.all && daemon.config.read().await.scan.hide_system;
    let snapshot = daemon.snapshot.read().await;
    let inventory: &Inventory = &*daemon.inventory.read().await;
    let hosts = portkiller_core::hosts::read();
    snapshot
        .listeners
        .iter()
        .filter_map(|l| {
            let process = l.pid.and_then(|p| snapshot.process(p)).cloned();
            if hide_system
                && (l.pid.is_none()
                    || process
                        .as_ref()
                        .is_some_and(|p| p.process_type == ProcessType::System))
            {
                return None;
            }
            let service = inventory.service_on_port(l.port);
            Some(PortRow {
                listener: l.clone(),
                service_id: service.map(|s| s.id.clone()),
                service: service.map(|s| s.name.clone()),
                project: service
                    .and_then(|s| s.project_id.as_deref())
                    .and_then(|id| inventory.project(id))
                    .map(|p| p.name.clone()),
                hosts: hosts.get(&l.address).cloned().unwrap_or_default(),
                process,
            })
        })
        .collect()
}

fn reply<T: Serialize>(value: T) -> Result<Value, RpcError> {
    serde_json::to_value(value).map_err(RpcError::internal)
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(RpcError::invalid_params)
}

fn parse_or_default<T: DeserializeOwned + Default>(params: Value) -> Result<T, RpcError> {
    if params.is_null() {
        Ok(T::default())
    } else {
        parse(params)
    }
}

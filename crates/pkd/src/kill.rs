//! Resolving a kill target and stopping it

use crate::daemon::Daemon;
use crate::scanloop;
use portkiller_core::{
    Actor, Event, EventKind, KillMode, KillOptions, ServiceSource, docker, kill,
};
use portkiller_proto::{KillFailure, KillOutcome, RpcError, Target};
use std::sync::Arc;
use std::time::Duration;

enum Victim {
    Process {
        pid: u32,
        port: Option<u16>,
        project_id: Option<String>,
    },
    Container {
        id: String,
        name: String,
        port: Option<u16>,
        project_id: Option<String>,
    },
}

pub async fn stop(
    daemon: &Arc<Daemon>,
    target: &Target,
    mode: KillMode,
    tree: bool,
    actor: Actor,
) -> Result<KillOutcome, RpcError> {
    // Act on what is listening now, not on what was there at the last scan
    scanloop::scan_once(daemon)
        .await
        .map_err(RpcError::internal)?;
    let victims = resolve(daemon, target).await?;
    let (grace_ms, protected) = {
        let c = daemon.config.read().await;
        (c.kill.grace_ms, c.kill.protected.clone())
    };
    let options = KillOptions {
        mode,
        grace: Duration::from_millis(grace_ms),
    };

    let mut outcome = KillOutcome::default();
    for victim in victims {
        match victim {
            Victim::Process {
                pid,
                port,
                project_id,
            } => {
                let name = daemon
                    .snapshot
                    .read()
                    .await
                    .process(pid)
                    .map(|p| p.name.clone());
                if name
                    .as_ref()
                    .is_some_and(|n| protected.iter().any(|p| p == n))
                {
                    outcome.failed.push(KillFailure {
                        pid: Some(pid),
                        error: format!("{} is protected in config.toml", name.unwrap_or_default()),
                    });
                    continue;
                }
                daemon
                    .killing
                    .lock()
                    .unwrap()
                    .insert(pid, portkiller_core::now_ms());
                let worker = daemon.clone();
                let result = tokio::task::spawn_blocking(move || {
                    let descendants = if tree {
                        worker.scan.lock().unwrap().scanner.descendants(pid)
                    } else {
                        Vec::new()
                    };
                    kill::kill_tree(pid, &descendants, options)
                })
                .await
                .map_err(RpcError::internal)?;

                match result {
                    Ok(()) => {
                        outcome.stopped.push(pid);
                        let who = name.clone().unwrap_or_else(|| format!("pid {pid}"));
                        let how = if mode == KillMode::Force {
                            "force-killed"
                        } else {
                            "stopped"
                        };
                        let text = match port {
                            Some(p) => format!(":{p} {who} {how}"),
                            None => format!("{who} {how}"),
                        };
                        let mut e = Event::new(EventKind::Killed, text, actor.clone())
                            .pid(Some(pid))
                            .process(name)
                            .project(project_id);
                        e.port = port;
                        daemon.record(e);
                    }
                    Err(err) => {
                        daemon.killing.lock().unwrap().remove(&pid);
                        outcome.failed.push(KillFailure {
                            pid: Some(pid),
                            error: err.to_string(),
                        })
                    }
                }
            }
            Victim::Container {
                id,
                name,
                port,
                project_id,
            } => {
                let cid = id.clone();
                let ok = tokio::task::spawn_blocking(move || docker::stop(&cid))
                    .await
                    .map_err(RpcError::internal)?;
                match ok {
                    Ok(true) => {
                        outcome.containers.push(id);
                        let mut e = Event::new(
                            EventKind::Killed,
                            format!("container {name} stopped"),
                            actor.clone(),
                        )
                        .process(Some(name))
                        .project(project_id);
                        e.port = port;
                        daemon.record(e);
                    }
                    Ok(false) => outcome.failed.push(KillFailure {
                        pid: None,
                        error: format!("docker stop {name} failed"),
                    }),
                    Err(e) => outcome.failed.push(KillFailure {
                        pid: None,
                        error: e.to_string(),
                    }),
                }
            }
        }
    }

    daemon.wake.notify_one();
    Ok(outcome)
}

async fn resolve(daemon: &Daemon, target: &Target) -> Result<Vec<Victim>, RpcError> {
    let inventory = daemon.inventory.read().await;
    let snapshot = daemon.snapshot.read().await;

    let from_service = |s: &portkiller_core::Service, port: Option<u16>| match &s.source {
        ServiceSource::Docker { container_id, .. } => Victim::Container {
            id: container_id.clone(),
            name: s.name.clone(),
            port: port.or(s.ports.first().copied()),
            project_id: s.project_id.clone(),
        },
        ServiceSource::Process => Victim::Process {
            pid: s.pid.unwrap_or_default(),
            port: port.or(s.ports.first().copied()),
            project_id: s.project_id.clone(),
        },
    };

    let victims: Vec<Victim> = match target {
        Target::Port(port) => {
            if let Some(s) = inventory
                .service_on_port(*port)
                .filter(|s| matches!(s.source, ServiceSource::Docker { .. }))
            {
                vec![from_service(s, Some(*port))]
            } else {
                // Every holder, even ones folded into a service: the port must be free after
                let project_id = inventory
                    .service_on_port(*port)
                    .and_then(|s| s.project_id.clone());
                snapshot
                    .pids_on_port(*port)
                    .into_iter()
                    .map(|pid| Victim::Process {
                        pid,
                        port: Some(*port),
                        project_id: project_id.clone(),
                    })
                    .collect()
            }
        }
        Target::Pid(pid) => {
            let service = inventory.services.iter().find(|s| s.pid == Some(*pid));
            vec![Victim::Process {
                pid: *pid,
                port: service.and_then(|s| s.ports.first().copied()),
                project_id: service.and_then(|s| s.project_id.clone()),
            }]
        }
        Target::Service(id) => inventory
            .services
            .iter()
            .filter(|s| &s.id == id)
            .map(|s| from_service(s, None))
            .collect(),
        Target::Project(name) => {
            let project = inventory
                .project(name)
                .ok_or_else(|| RpcError::not_found(format!("no running project `{name}`")))?;
            inventory
                .services_in(&project.id)
                .map(|s| from_service(s, None))
                .collect()
        }
    };

    if victims.is_empty() {
        let what = match target {
            Target::Port(p) => format!("nothing is listening on :{p}"),
            Target::Pid(p) => format!("no process {p}"),
            Target::Service(id) => format!("no service `{id}`"),
            Target::Project(name) => format!("project `{name}` has no running services"),
        };
        return Err(RpcError::not_found(what));
    }
    Ok(victims)
}

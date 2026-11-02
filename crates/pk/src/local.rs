//! Agentless mode: when `pkd` is not running, `pk` scans and kills by itself
//!
//! History, automations, routes and compare need the daemon; listing and
//! freeing ports must work on a fresh machine with nothing installed.

use anyhow::{Result, bail};
use portkiller_core::{
    Inventory, KillMode, KillOptions, ProjectDetector, ScanOptions, Scanner, ServiceSource,
    Snapshot, docker, inventory, kill,
};
use portkiller_proto::{KillFailure, KillOutcome, Target};

pub struct Local {
    scanner: Scanner,
}

impl Local {
    pub fn new() -> Result<Self> {
        Ok(Self {
            scanner: Scanner::new(ScanOptions::default())?,
        })
    }

    pub fn scan(&mut self) -> Result<(Snapshot, Inventory)> {
        let snapshot = self.scanner.scan()?;
        let inventory = inventory::build(
            &snapshot,
            &docker::containers(),
            &mut ProjectDetector::new(),
        );
        Ok((snapshot, inventory))
    }

    pub fn kill(&mut self, target: &Target, mode: KillMode, tree: bool) -> Result<KillOutcome> {
        let (snapshot, inventory) = self.scan()?;
        let mut pids = Vec::new();
        let mut containers = Vec::new();
        let mut add_service = |s: &portkiller_core::Service| match &s.source {
            ServiceSource::Docker { container_id, .. } => containers.push(container_id.clone()),
            ServiceSource::Process => pids.extend(s.pid),
        };
        match target {
            Target::Port(port) => match inventory.service_on_port(*port) {
                Some(s) if matches!(s.source, ServiceSource::Docker { .. }) => add_service(s),
                _ => pids.extend(snapshot.pids_on_port(*port)),
            },
            Target::Pid(pid) => pids.push(*pid),
            Target::Service(id) => inventory
                .services
                .iter()
                .filter(|s| &s.id == id)
                .for_each(add_service),
            Target::Project(name) => {
                let Some(project) = inventory.project(name) else {
                    bail!("no running project `{name}`");
                };
                inventory.services_in(&project.id).for_each(add_service);
            }
        }
        if pids.is_empty() && containers.is_empty() {
            bail!("nothing to stop");
        }

        let options = KillOptions {
            mode,
            ..Default::default()
        };
        let mut outcome = KillOutcome::default();
        for pid in pids {
            let descendants = if tree {
                self.scanner.descendants(pid)
            } else {
                Vec::new()
            };
            match kill::kill_tree(pid, &descendants, options) {
                Ok(()) => outcome.stopped.push(pid),
                Err(e) => outcome.failed.push(KillFailure {
                    pid: Some(pid),
                    error: e.to_string(),
                }),
            }
        }
        for id in containers {
            match docker::stop(&id) {
                Ok(true) => outcome.containers.push(id),
                _ => outcome.failed.push(KillFailure {
                    pid: None,
                    error: format!("docker stop {id} failed"),
                }),
            }
        }
        Ok(outcome)
    }
}

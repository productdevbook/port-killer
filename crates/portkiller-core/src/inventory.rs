//! Turning a raw snapshot into services and projects
//!
//! "Services, not ports": one row per thing the developer started, grouped by
//! the project it belongs to, with its ports attached.

use crate::docker::Container;
use crate::models::{Listener, ProcessType, Project, ProjectKind, Runtime, Service, ServiceSource};
use crate::project::ProjectDetector;
use crate::scan::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    pub taken_at: u64,
    pub projects: Vec<Project>,
    pub services: Vec<Service>,
}

impl Inventory {
    pub fn project(&self, id_or_name: &str) -> Option<&Project> {
        self.projects
            .iter()
            .find(|p| p.id == id_or_name || p.name == id_or_name)
    }

    pub fn services_in(&self, project_id: &str) -> impl Iterator<Item = &Service> {
        self.services
            .iter()
            .filter(move |s| s.project_id.as_deref() == Some(project_id))
    }

    pub fn service_on_port(&self, port: u16) -> Option<&Service> {
        self.services.iter().find(|s| s.ports.contains(&port))
    }
}

/// Build the inventory. `containers` may be empty when Docker is not running.
pub fn build(
    snapshot: &Snapshot,
    containers: &[Container],
    detector: &mut ProjectDetector,
) -> Inventory {
    let mut projects: BTreeMap<String, Project> = BTreeMap::new();
    let mut services = Vec::new();
    let mut claimed_ports = BTreeSet::new();

    // Containers first: their ports are held by the Docker backend on the host
    for c in containers.iter().filter(|c| !c.ports.is_empty()) {
        let project_id = c.compose_project.as_ref().map(|name| {
            let id = format!("docker:{name}");
            projects.entry(id.clone()).or_insert_with(|| Project {
                id: id.clone(),
                name: name.clone(),
                root: c.working_dir.as_ref().map(Into::into),
                branch: None,
                kind: ProjectKind::Compose,
            });
            id
        });
        let listeners: Vec<&Listener> = c.ports.iter().flat_map(|&p| snapshot.on_port(p)).collect();
        claimed_ports.extend(c.ports.iter().copied());
        services.push(Service {
            id: format!("container:{}", short_id(&c.id)),
            name: c.name.clone(),
            source: ServiceSource::Docker {
                container_id: c.id.clone(),
                image: c.image.clone(),
            },
            project_id,
            runtime: Runtime::Docker,
            process_type: ProcessType::detect(&c.image, &c.image),
            pid: None,
            ports: c.ports.clone(),
            started_at: 0,
            rss_bytes: 0,
            cpu_percent: 0.0,
            connections: max_connections(&listeners),
        });
    }

    // Then one service per owning process. A worker whose parent also listens
    // (vite + esbuild, gunicorn workers) folds into the parent's service.
    // System supervisors (wininit → services → sshd) don't: they own unrelated
    // daemons.
    let owners: BTreeSet<u32> = snapshot
        .listeners
        .iter()
        .filter(|l| !claimed_ports.contains(&l.port))
        .filter_map(|l| l.pid)
        .collect();
    let mut by_root: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &pid in &owners {
        let mut root = pid;
        while let Some(parent) = snapshot.process(root).and_then(|p| p.ppid) {
            let supervisor = snapshot
                .process(parent)
                .is_some_and(|p| p.process_type == ProcessType::System);
            if owners.contains(&parent) && !supervisor {
                root = parent;
            } else {
                break;
            }
        }
        by_root.entry(root).or_default().push(pid);
    }

    for (root, pids) in by_root {
        let Some(proc) = snapshot.process(root) else {
            continue;
        };
        let listeners: Vec<&Listener> = snapshot
            .listeners
            .iter()
            .filter(|l| l.pid.is_some_and(|p| pids.contains(&p)))
            .collect();
        let mut ports: Vec<u16> = listeners.iter().map(|l| l.port).collect();
        ports.sort_unstable();
        ports.dedup();

        let project = proc.cwd.as_deref().and_then(|cwd| detector.detect(cwd));
        let project_id = project.map(|p| {
            let id = p.id.clone();
            projects.entry(id.clone()).or_insert(p);
            id
        });
        let members = pids.iter().filter_map(|p| snapshot.process(*p));
        services.push(Service {
            id: format!("pid:{root}"),
            name: service_name(&proc.name, &proc.command, proc.cwd.as_deref()),
            source: ServiceSource::Process,
            project_id,
            runtime: proc.runtime,
            process_type: proc.process_type,
            pid: Some(root),
            ports,
            started_at: proc.started_at,
            rss_bytes: members.clone().map(|p| p.rss_bytes).sum(),
            cpu_percent: members.map(|p| p.cpu_percent).sum(),
            connections: max_connections(&listeners),
        });
    }

    services.sort_by(|a, b| {
        (a.project_id.is_none(), &a.project_id, a.ports.first()).cmp(&(
            b.project_id.is_none(),
            &b.project_id,
            b.ports.first(),
        ))
    });
    Inventory {
        taken_at: snapshot.taken_at,
        projects: projects.into_values().collect(),
        services,
    }
}

/// IPv4 and IPv6 listeners on the same port report the same connections
fn max_connections(listeners: &[&Listener]) -> u32 {
    let mut per_port: BTreeMap<u16, u32> = BTreeMap::new();
    for l in listeners {
        let e = per_port.entry(l.port).or_default();
        *e = (*e).max(l.connections);
    }
    per_port.values().sum()
}

fn short_id(id: &str) -> &str {
    &id[..id.len().min(12)]
}

/// A name a human would recognise: `pnpm dev`, `vite`, `manage.py runserver`
pub fn service_name(process_name: &str, command: &str, cwd: Option<&Path>) -> String {
    let args: Vec<&str> = command.split_whitespace().collect();
    let base = |s: &str| s.rsplit(['/', '\\']).next().unwrap_or(s).to_string();

    // Package-manager scripts: `node .../pnpm.cjs run dev` → `pnpm dev`
    for (i, arg) in args.iter().enumerate() {
        let b = base(arg)
            .trim_end_matches(".cjs")
            .trim_end_matches(".js")
            .to_string();
        if matches!(b.as_str(), "npm" | "pnpm" | "yarn" | "bun" | "npm-cli") {
            let tool = if b == "npm-cli" { "npm".to_string() } else { b };
            let mut rest = args[i + 1..].iter().filter(|a| !a.starts_with('-'));
            let script = match rest.next() {
                Some(&"run") => rest.next().copied(),
                other => other.copied(),
            };
            if let Some(script) = script {
                return format!("{tool} {script}");
            }
        }
    }

    // `node node_modules/.bin/vite` → `vite`
    if let Some(bin) = args.iter().find(|a| a.contains("node_modules/.bin/")) {
        return base(bin);
    }

    // Interpreter + script: `python manage.py runserver` → `manage.py runserver`
    let interpreted = matches!(
        Runtime::detect(process_name, command),
        Runtime::Node | Runtime::Python | Runtime::Ruby | Runtime::Php
    );
    if interpreted {
        let script: Vec<String> = args
            .iter()
            .skip(1)
            .filter(|a| !a.starts_with('-') && a.parse::<u32>().is_err())
            .take(2)
            .map(|a| base(a))
            .collect();
        if !script.is_empty() {
            return script.join(" ");
        }
    }

    // `go run .` binaries live in a temp dir; the folder name is more useful
    if command.contains("/go-build") {
        if let Some(dir) = cwd.and_then(|c| c.file_name()) {
            return dir.to_string_lossy().into_owned();
        }
    }
    process_name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProcessInfo, Protocol};
    use std::net::{IpAddr, Ipv4Addr};

    fn proc(pid: u32, ppid: u32, name: &str, command: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            ppid: Some(ppid),
            name: name.into(),
            command: command.into(),
            exe: None,
            cwd: None,
            user: None,
            started_at: 100,
            rss_bytes: 1000,
            cpu_percent: 1.0,
            process_type: ProcessType::detect(name, command),
            runtime: Runtime::detect(name, command),
        }
    }

    fn listen(port: u16, pid: u32) -> Listener {
        Listener {
            port,
            protocol: Protocol::Tcp,
            address: IpAddr::V4(Ipv4Addr::LOCALHOST),
            pid: Some(pid),
            connections: 2,
        }
    }

    #[test]
    fn names_services_like_a_human() {
        assert_eq!(
            service_name(
                "node",
                "node /usr/lib/node_modules/pnpm/bin/pnpm.cjs run dev",
                None
            ),
            "pnpm dev"
        );
        assert_eq!(
            service_name("node", "node /app/node_modules/.bin/vite --port 5173", None),
            "vite"
        );
        assert_eq!(
            service_name("python3", "python3 manage.py runserver", None),
            "manage.py runserver"
        );
        assert_eq!(
            service_name(
                "main",
                "/tmp/go-build1/b001/exe/main",
                Some(Path::new("/code/api"))
            ),
            "api"
        );
        assert_eq!(
            service_name("nginx", "nginx: master process", None),
            "nginx"
        );
    }

    #[test]
    fn folds_listening_workers_into_parent_and_claims_container_ports() {
        let mut snap = Snapshot::default();
        snap.processes.insert(10, proc(10, 1, "node", "node vite"));
        snap.processes
            .insert(11, proc(11, 10, "esbuild", "esbuild --service"));
        snap.processes
            .insert(20, proc(20, 1, "com.docker.backend", "com.docker.backend"));
        snap.listeners = vec![listen(5173, 10), listen(24678, 11), listen(5432, 20)];

        let containers = vec![Container {
            id: "abcdef1234567890".into(),
            name: "yuva-db-1".into(),
            image: "postgres:16".into(),
            compose_project: Some("yuva".into()),
            compose_service: Some("db".into()),
            working_dir: None,
            ports: vec![5432],
        }];
        let inv = build(&snap, &containers, &mut ProjectDetector::new());

        assert_eq!(inv.services.len(), 2);
        let db = inv.service_on_port(5432).unwrap();
        assert_eq!(db.name, "yuva-db-1");
        assert_eq!(db.project_id.as_deref(), Some("docker:yuva"));
        assert_eq!(db.process_type, ProcessType::Database);

        let web = inv.service_on_port(5173).unwrap();
        assert_eq!(web.ports, vec![5173, 24678]);
        assert_eq!(web.rss_bytes, 2000);
        assert_eq!(web.connections, 4);
    }

    #[test]
    fn system_supervisors_keep_their_children_separate() {
        let mut snap = Snapshot::default();
        snap.processes
            .insert(600, proc(600, 4, "wininit.exe", "wininit.exe"));
        snap.processes
            .insert(700, proc(700, 600, "services.exe", "services.exe"));
        snap.processes
            .insert(800, proc(800, 700, "sshd.exe", "C:\\Windows\\sshd.exe"));
        snap.listeners = vec![listen(49664, 600), listen(49670, 700), listen(22, 800)];

        let inv = build(&snap, &[], &mut ProjectDetector::new());

        assert_eq!(inv.services.len(), 3);
        assert_eq!(inv.service_on_port(22).unwrap().name, "sshd.exe");
    }
}

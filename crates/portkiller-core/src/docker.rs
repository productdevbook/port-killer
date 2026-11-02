//! Docker provider: maps published ports to containers and compose projects
//!
//! A published port is owned by the Docker backend process on the host, so
//! without this every container shows up as `com.docker.backend`.

use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub compose_project: Option<String>,
    pub compose_service: Option<String>,
    pub working_dir: Option<String>,

    /// Host ports published by this container
    pub ports: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PsRow {
    #[serde(rename = "ID")]
    id: String,
    names: String,
    image: String,
    #[serde(default)]
    ports: String,
    #[serde(default)]
    labels: String,
}

/// List running containers. Returns an empty list when Docker is not installed or not running.
pub fn containers() -> Vec<Container> {
    let Ok(output) = Command::new("docker")
        .args(["ps", "--no-trunc", "--format", "{{json .}}"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_ps(&String::from_utf8_lossy(&output.stdout))
}

/// Stop a container by id
pub fn stop(container_id: &str) -> std::io::Result<bool> {
    Ok(Command::new("docker")
        .args(["stop", container_id])
        .output()?
        .status
        .success())
}

fn parse_ps(output: &str) -> Vec<Container> {
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<PsRow>(line).ok())
        .map(|row| {
            let label = |key: &str| {
                row.labels
                    .split(',')
                    .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
                    .map(str::to_string)
            };
            Container {
                compose_project: label("com.docker.compose.project"),
                compose_service: label("com.docker.compose.service"),
                working_dir: label("com.docker.compose.project.working_dir"),
                ports: parse_ports(&row.ports),
                id: row.id,
                name: row.names,
                image: row.image,
            }
        })
        .collect()
}

/// Parse `0.0.0.0:5432->5432/tcp, :::5432->5432/tcp, 0.0.0.0:8000-8001->8000-8001/tcp`
fn parse_ports(ports: &str) -> Vec<u16> {
    let mut out = Vec::new();
    for mapping in ports.split(',') {
        let Some((host, _)) = mapping.trim().split_once("->") else {
            continue;
        };
        let Some(range) = host.rsplit(':').next() else {
            continue;
        };
        let (start, end) = range.split_once('-').unwrap_or((range, range));
        if let (Ok(start), Ok(end)) = (start.parse::<u16>(), end.parse::<u16>()) {
            out.extend(start..=end);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_published_ports() {
        assert_eq!(
            parse_ports("0.0.0.0:5432->5432/tcp, :::5432->5432/tcp"),
            vec![5432]
        );
        assert_eq!(
            parse_ports("127.0.0.1:8000-8002->8000-8002/tcp, 6379/tcp"),
            vec![8000, 8001, 8002]
        );
        assert!(parse_ports("").is_empty());
    }

    #[test]
    fn parses_ps_json_with_compose_labels() {
        let line = r#"{"ID":"abc123","Names":"yuva-db-1","Image":"postgres:16","Ports":"0.0.0.0:5432->5432/tcp","Labels":"com.docker.compose.project=yuva,com.docker.compose.service=db"}"#;
        let c = &parse_ps(line)[0];
        assert_eq!(c.name, "yuva-db-1");
        assert_eq!(c.compose_project.as_deref(), Some("yuva"));
        assert_eq!(c.compose_service.as_deref(), Some("db"));
        assert_eq!(c.ports, vec![5432]);
    }
}

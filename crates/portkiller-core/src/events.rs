//! The activity log: what changed between two snapshots, and who did it

use crate::models::Protocol;
use crate::scan::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// A port started listening
    Opened,
    /// A port stopped listening
    Closed,
    /// Someone stopped a process through PortKiller
    Killed,
    /// A port was already taken when something tried to use it
    Clash,
    /// An automation ran
    Rule,
    /// A route was started, stopped or changed state
    Route,
}

/// Who caused an event
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "name", rename_all = "snake_case")]
pub enum Actor {
    /// Seen by the scanner, not caused by PortKiller
    System,
    /// A person, through a shell or the CLI
    User(String),
    /// An automation, by name
    Automation(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Assigned by the store; 0 until persisted
    #[serde(default)]
    pub id: i64,
    /// Unix time in milliseconds
    pub at: u64,
    pub kind: EventKind,
    pub port: Option<u16>,
    pub pid: Option<u32>,
    pub process: Option<String>,
    pub project_id: Option<String>,
    pub text: String,
    pub actor: Actor,
}

impl Event {
    pub fn new(kind: EventKind, text: impl Into<String>, actor: Actor) -> Self {
        Self {
            id: 0,
            at: crate::scan::now_ms(),
            kind,
            port: None,
            pid: None,
            process: None,
            project_id: None,
            text: text.into(),
            actor,
        }
    }

    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    pub fn pid(mut self, pid: Option<u32>) -> Self {
        self.pid = pid;
        self
    }

    pub fn process(mut self, name: Option<String>) -> Self {
        self.process = name;
        self
    }

    pub fn project(mut self, project_id: Option<String>) -> Self {
        self.project_id = project_id;
        self
    }
}

/// A listener identity that survives IPv4/IPv6 duplicates
type Key = (u16, Protocol, Option<u32>);

fn keys(snapshot: &Snapshot) -> BTreeMap<Key, Option<String>> {
    snapshot
        .listeners
        .iter()
        .map(|l| {
            let name = l
                .pid
                .and_then(|p| snapshot.process(p))
                .map(|p| p.name.clone());
            ((l.port, l.protocol, l.pid), name)
        })
        .collect()
}

/// Opened/closed events between two snapshots, in port order
pub fn diff(prev: &Snapshot, next: &Snapshot) -> Vec<Event> {
    let before = keys(prev);
    let after = keys(next);
    let mut events = Vec::new();

    // A listener whose owner became known (the privileged helper answered)
    // or unknown (it went away) is the same socket, not a close and an open
    let owner_known =
        |keys: &BTreeMap<Key, Option<String>>, port: u16, proto: Protocol, known: bool| {
            keys.keys()
                .any(|(p, pr, pid)| *p == port && *pr == proto && pid.is_some() == known)
        };
    let same_socket =
        |other: &BTreeMap<Key, Option<String>>, port: u16, proto: Protocol, pid: Option<u32>| {
            owner_known(other, port, proto, pid.is_none())
        };

    for ((port, proto, pid), name) in &after {
        if same_socket(&before, *port, *proto, *pid) {
            continue;
        }
        if !before.contains_key(&(*port, *proto, *pid)) {
            let who = name.as_deref().unwrap_or("unknown process");
            events.push(
                Event::new(
                    EventKind::Opened,
                    format!(":{port} {who} started"),
                    Actor::System,
                )
                .port(*port)
                .pid(*pid)
                .process(name.clone()),
            );
        }
    }
    for ((port, proto, pid), name) in &before {
        if same_socket(&after, *port, *proto, *pid) {
            continue;
        }
        if !after.contains_key(&(*port, *proto, *pid)) {
            let who = name.as_deref().unwrap_or("unknown process");
            let exited = pid.is_some_and(|p| !crate::kill::is_running(p));
            let how = if exited {
                "exited"
            } else {
                "stopped listening"
            };
            events.push(
                Event::new(
                    EventKind::Closed,
                    format!(":{port} {who} {how}"),
                    Actor::System,
                )
                .port(*port)
                .pid(*pid)
                .process(name.clone()),
            );
        }
    }
    events.sort_by_key(|e| (e.port, e.kind as u8));
    events
}

/// Lowest port of the OS ephemeral ranges (Linux 32768+, IANA/macOS/Windows
/// 49152+): tools like bun open throwaway listeners here
pub const EPHEMERAL_FROM: u16 = 32_768;

/// Holds `opened` events for ephemeral ports until the listener survives one
/// more scan, so throwaway sockets never reach the activity log
#[derive(Debug, Default)]
pub struct Debouncer {
    pending: Vec<Event>,
}

impl Debouncer {
    pub fn filter(&mut self, events: Vec<Event>, next: &Snapshot) -> Vec<Event> {
        let alive = keys(next);
        let listening = |e: &Event| {
            e.port
                .is_some_and(|port| alive.keys().any(|(p, _, pid)| *p == port && *pid == e.pid))
        };
        let mut out = Vec::new();
        let mut dropped = Vec::new();
        for e in self.pending.drain(..) {
            if listening(&e) {
                out.push(e);
            } else {
                dropped.push((e.port, e.pid));
            }
        }
        for e in events {
            let ephemeral = e.port.is_some_and(|p| p >= EPHEMERAL_FROM);
            match e.kind {
                EventKind::Opened if ephemeral => self.pending.push(e),
                EventKind::Closed if dropped.contains(&(e.port, e.pid)) => {}
                _ => out.push(e),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Listener;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    fn l(port: u16, pid: u32, v6: bool) -> Listener {
        Listener {
            port,
            protocol: Protocol::Tcp,
            address: if v6 {
                IpAddr::V6(Ipv6Addr::LOCALHOST)
            } else {
                IpAddr::V4(Ipv4Addr::LOCALHOST)
            },
            pid: Some(pid),
            connections: 0,
        }
    }

    #[test]
    fn reports_opened_and_closed_once_per_port() {
        let prev = Snapshot {
            listeners: vec![l(3000, 999_991, false), l(3000, 999_991, true)],
            ..Default::default()
        };
        let next = Snapshot {
            listeners: vec![l(5173, 999_992, false), l(5173, 999_992, true)],
            ..Default::default()
        };
        let events = diff(&prev, &next);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, EventKind::Closed);
        assert_eq!(events[0].port, Some(3000));
        assert!(events[0].text.ends_with("exited"));
        assert_eq!(events[1].kind, EventKind::Opened);
        assert_eq!(events[1].port, Some(5173));
    }

    #[test]
    fn an_owner_coming_to_light_is_not_a_change() {
        let hidden = |port| Listener {
            pid: None,
            ..l(port, 0, false)
        };
        let blind = Snapshot {
            listeners: vec![hidden(22), hidden(631)],
            ..Default::default()
        };
        let seen = Snapshot {
            listeners: vec![l(22, 1, false), l(631, 2, false), l(8080, 3, false)],
            ..Default::default()
        };
        // The helper came up: only the genuinely new :8080 is news
        let events = diff(&blind, &seen);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].port, Some(8080));
        // And when it goes away again, nothing closed but :8080
        let gone = diff(&seen, &blind);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].kind, EventKind::Closed);
        assert_eq!(gone[0].port, Some(8080));
    }

    #[test]
    fn no_change_no_events() {
        let snap = Snapshot {
            listeners: vec![l(3000, 1, false)],
            ..Default::default()
        };
        assert!(diff(&snap, &snap).is_empty());
    }

    #[test]
    fn debouncer_hides_throwaway_ephemeral_listeners() {
        let snap = |ls: Vec<Listener>| Snapshot {
            listeners: ls,
            ..Default::default()
        };
        let empty = snap(vec![]);
        let one = snap(vec![l(3000, 999_991, false), l(51_000, 999_992, false)]);
        let mut d = Debouncer::default();

        // Scan 1: both open; the dev port is reported, the high one waits
        let out = d.filter(diff(&empty, &one), &one);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].port, Some(3000));

        // Scan 2: the high port is gone; neither its open nor its close shows
        let two = snap(vec![l(3000, 999_991, false)]);
        assert!(d.filter(diff(&one, &two), &two).is_empty());

        // A high port that stays is reported one scan late
        let three = snap(vec![l(3000, 999_991, false), l(52_000, 999_993, false)]);
        assert!(d.filter(diff(&two, &three), &three).is_empty());
        let out = d.filter(diff(&three, &three), &three);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].port, Some(52_000));
    }
}

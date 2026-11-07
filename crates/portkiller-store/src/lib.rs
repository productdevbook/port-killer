//! Persistent state for `pkd`: the activity log, per-port resource samples
//! and the routes to bring back after a restart
//!
//! One SQLite file in the state directory. Samples are written every scan for
//! every listening port, so the detail page and `compare` are queries over
//! data that is already there, not something that has to be started first.

use portkiller_core::{Actor, Event, EventKind};
use portkiller_proto::{EventsQuery, RouteSpec, Sample};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use std::path::Path;

pub use rusqlite::Error;

const SCHEMA: &[&str] = &[
    // v1
    "CREATE TABLE events (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        at         INTEGER NOT NULL,
        kind       TEXT    NOT NULL,
        port       INTEGER,
        pid        INTEGER,
        process    TEXT,
        project_id TEXT,
        text       TEXT    NOT NULL,
        actor      TEXT    NOT NULL
    );
    CREATE INDEX events_at ON events(at);
    CREATE INDEX events_port ON events(port, at);
    CREATE TABLE samples (
        at    INTEGER NOT NULL,
        port  INTEGER NOT NULL,
        pid   INTEGER,
        cpu   REAL    NOT NULL,
        rss   INTEGER NOT NULL,
        conns INTEGER NOT NULL
    );
    CREATE INDEX samples_port_at ON samples(port, at);",
    // v2
    "CREATE TABLE routes (
        id         TEXT    PRIMARY KEY,
        spec       TEXT    NOT NULL,
        started_at INTEGER NOT NULL,
        expires_at INTEGER,
        pid        INTEGER
    );",
    // v3
    "ALTER TABLE samples ADD COLUMN bytes_in  INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE samples ADD COLUMN bytes_out INTEGER NOT NULL DEFAULT 0;",
];

/// A route that was running when `pkd` last went away
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRoute {
    pub id: String,
    pub spec: RouteSpec,
    pub started_at: u64,
    pub expires_at: Option<u64>,
    /// The provider process at the time, possibly orphaned
    pub pid: Option<u32>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, Error> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self, Error> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, Error> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let version: usize = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, migration) in SCHEMA.iter().enumerate().skip(version) {
            conn.execute_batch(migration)?;
            conn.pragma_update(None, "user_version", i + 1)?;
        }
        Ok(Self { conn })
    }

    // ---- events -----------------------------------------------------------

    /// Persist an event and fill in its id
    pub fn insert_event(&self, event: &mut Event) -> Result<i64, Error> {
        self.conn.execute(
            "INSERT INTO events (at, kind, port, pid, process, project_id, text, actor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                event.at as i64,
                kind_str(event.kind),
                event.port,
                event.pid,
                event.process,
                event.project_id,
                event.text,
                serde_json::to_string(&event.actor).unwrap_or_default(),
            ],
        )?;
        event.id = self.conn.last_insert_rowid();
        Ok(event.id)
    }

    /// Newest first
    pub fn events(&self, q: &EventsQuery) -> Result<Vec<Event>, Error> {
        let mut sql = String::from(
            "SELECT id, at, kind, port, pid, process, project_id, text, actor FROM events WHERE 1=1",
        );
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(after) = q.after_id {
            sql.push_str(" AND id > ?");
            args.push(after.into());
        }
        if let Some(port) = q.port {
            sql.push_str(" AND port = ?");
            args.push(i64::from(port).into());
        }
        if let Some(project) = &q.project_id {
            sql.push_str(" AND project_id = ?");
            args.push(project.clone().into());
        }
        if !q.kinds.is_empty() {
            sql.push_str(" AND kind IN (");
            sql.push_str(&vec!["?"; q.kinds.len()].join(","));
            sql.push(')');
            args.extend(q.kinds.iter().map(|k| kind_str(*k).to_string().into()));
        }
        sql.push_str(" ORDER BY id DESC LIMIT ?");
        args.push(i64::from(q.limit.unwrap_or(200)).into());

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            let kind: String = r.get(2)?;
            let actor: String = r.get(8)?;
            Ok(Event {
                id: r.get(0)?,
                at: r.get::<_, i64>(1)? as u64,
                kind: parse_kind(&kind),
                port: r.get(3)?,
                pid: r.get(4)?,
                process: r.get(5)?,
                project_id: r.get(6)?,
                text: r.get(7)?,
                actor: serde_json::from_str(&actor).unwrap_or(Actor::System),
            })
        })?;
        rows.collect()
    }

    // ---- routes -----------------------------------------------------------

    pub fn save_route(&self, route: &SavedRoute) -> Result<(), Error> {
        self.conn.execute(
            "INSERT OR REPLACE INTO routes (id, spec, started_at, expires_at, pid)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                route.id,
                serde_json::to_string(&route.spec).unwrap_or_default(),
                route.started_at as i64,
                route.expires_at.map(|t| t as i64),
                route.pid,
            ],
        )?;
        Ok(())
    }

    pub fn set_route_pid(&self, id: &str, pid: Option<u32>) -> Result<(), Error> {
        self.conn
            .execute("UPDATE routes SET pid = ?2 WHERE id = ?1", params![id, pid])?;
        Ok(())
    }

    pub fn delete_route(&self, id: &str) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM routes WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Oldest first; rows whose spec no longer parses are skipped
    pub fn saved_routes(&self) -> Result<Vec<SavedRoute>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, spec, started_at, expires_at, pid FROM routes ORDER BY started_at",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as u64,
                r.get::<_, Option<i64>>(3)?.map(|t| t as u64),
                r.get::<_, Option<u32>>(4)?,
            ))
        })?;
        let mut routes = Vec::new();
        for row in rows {
            let (id, spec, started_at, expires_at, pid) = row?;
            if let Ok(spec) = serde_json::from_str(&spec) {
                routes.push(SavedRoute {
                    id,
                    spec,
                    started_at,
                    expires_at,
                    pid,
                });
            }
        }
        Ok(routes)
    }

    // ---- samples ----------------------------------------------------------

    pub fn insert_samples(&mut self, samples: &[Sample]) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO samples (at, port, pid, cpu, rss, conns, bytes_in, bytes_out)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for s in samples {
                stmt.execute(params![
                    s.at as i64,
                    s.port,
                    s.pid,
                    f64::from(s.cpu_percent),
                    s.rss_bytes as i64,
                    s.connections,
                    s.bytes_in as i64,
                    s.bytes_out as i64
                ])?;
            }
        }
        tx.commit()
    }

    /// Raw samples for a port in `[since, until]`, oldest first
    pub fn samples(&self, port: u16, since: u64, until: u64) -> Result<Vec<Sample>, Error> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT at, port, pid, cpu, rss, conns, bytes_in, bytes_out FROM samples
             WHERE port = ?1 AND at BETWEEN ?2 AND ?3 ORDER BY at",
        )?;
        let rows = stmt.query_map(params![port, since as i64, until as i64], read_sample)?;
        rows.collect()
    }

    /// Samples averaged into fixed-width buckets, for charts over long ranges;
    /// bytes are summed, so a bucket holds everything that went through it
    pub fn history(
        &self,
        port: u16,
        since: u64,
        until: u64,
        bucket_ms: u64,
    ) -> Result<Vec<Sample>, Error> {
        let bucket = bucket_ms.max(1) as i64;
        let mut stmt = self.conn.prepare_cached(
            "SELECT (at / ?4) * ?4 AS b, port, MAX(pid), AVG(cpu), CAST(AVG(rss) AS INTEGER),
                    CAST(ROUND(AVG(conns)) AS INTEGER), SUM(bytes_in), SUM(bytes_out)
             FROM samples WHERE port = ?1 AND at BETWEEN ?2 AND ?3
             GROUP BY b ORDER BY b",
        )?;
        let rows = stmt.query_map(
            params![port, since as i64, until as i64, bucket],
            read_sample,
        )?;
        rows.collect()
    }

    /// When a port was first seen in the retained history
    pub fn first_seen(&self, port: u16) -> Result<Option<u64>, Error> {
        self.conn
            .query_row("SELECT MIN(at) FROM samples WHERE port = ?1", [port], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .optional()
            .map(|v| v.flatten().map(|at| at as u64))
    }

    /// Drop samples and events older than `before` (unix ms)
    pub fn prune(&self, before: u64) -> Result<usize, Error> {
        let a = self
            .conn
            .execute("DELETE FROM samples WHERE at < ?1", [before as i64])?;
        let b = self
            .conn
            .execute("DELETE FROM events WHERE at < ?1", [before as i64])?;
        Ok(a + b)
    }
}

fn read_sample(r: &rusqlite::Row<'_>) -> rusqlite::Result<Sample> {
    Ok(Sample {
        at: r.get::<_, i64>(0)? as u64,
        port: r.get(1)?,
        pid: r.get(2)?,
        cpu_percent: r.get::<_, f64>(3)? as f32,
        rss_bytes: r.get::<_, i64>(4)? as u64,
        connections: r.get(5)?,
        bytes_in: r.get::<_, i64>(6)? as u64,
        bytes_out: r.get::<_, i64>(7)? as u64,
    })
}

fn kind_str(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Opened => "opened",
        EventKind::Closed => "closed",
        EventKind::Killed => "killed",
        EventKind::Clash => "clash",
        EventKind::Rule => "rule",
        EventKind::Route => "route",
    }
}

fn parse_kind(s: &str) -> EventKind {
    match s {
        "opened" => EventKind::Opened,
        "closed" => EventKind::Closed,
        "killed" => EventKind::Killed,
        "clash" => EventKind::Clash,
        "rule" => EventKind::Rule,
        _ => EventKind::Route,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: u64, port: u16, cpu: f32) -> Sample {
        Sample {
            at,
            port,
            pid: Some(42),
            cpu_percent: cpu,
            rss_bytes: 1_000,
            connections: 3,
            bytes_in: 100,
            bytes_out: 400,
        }
    }

    #[test]
    fn events_round_trip_newest_first_with_filters() {
        let store = Store::in_memory().unwrap();
        let mut a = Event::new(EventKind::Opened, ":3000 node started", Actor::System).port(3000);
        let mut b = Event::new(
            EventKind::Killed,
            ":3000 node stopped",
            Actor::User("cli".into()),
        )
        .port(3000);
        let mut c = Event::new(EventKind::Opened, ":5173 vite started", Actor::System).port(5173);
        for e in [&mut a, &mut b, &mut c] {
            store.insert_event(e).unwrap();
        }

        let all = store.events(&EventsQuery::default()).unwrap();
        assert_eq!(
            all.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![c.id, b.id, a.id]
        );
        assert_eq!(all[1].actor, Actor::User("cli".into()));

        let q = EventsQuery {
            port: Some(3000),
            kinds: vec![EventKind::Killed],
            ..Default::default()
        };
        assert_eq!(store.events(&q).unwrap(), vec![b.clone()]);

        let q = EventsQuery {
            after_id: Some(b.id),
            ..Default::default()
        };
        assert_eq!(store.events(&q).unwrap(), vec![c]);
    }

    #[test]
    fn routes_round_trip() {
        use portkiller_proto::RouteKind;
        let store = Store::in_memory().unwrap();
        let mut route = SavedRoute {
            id: "route-2".into(),
            spec: RouteSpec {
                kind: RouteKind::Kubectl {
                    context: None,
                    namespace: "pay".into(),
                    resource: "svc/payments".into(),
                    remote_port: 443,
                },
                local_port: 3000,
                expires_in_ms: None,
            },
            started_at: 1_000,
            expires_at: Some(9_000),
            pid: None,
        };
        store.save_route(&route).unwrap();
        store.set_route_pid("route-2", Some(77)).unwrap();
        route.pid = Some(77);
        assert_eq!(store.saved_routes().unwrap(), vec![route]);
        store.delete_route("route-2").unwrap();
        assert!(store.saved_routes().unwrap().is_empty());
    }

    #[test]
    fn samples_bucket_and_prune() {
        let mut store = Store::in_memory().unwrap();
        store
            .insert_samples(&[
                sample(1_000, 3000, 10.0),
                sample(1_500, 3000, 20.0),
                sample(2_000, 3000, 30.0),
                sample(1_000, 8080, 99.0),
            ])
            .unwrap();

        assert_eq!(store.samples(3000, 0, 5_000).unwrap().len(), 3);
        let buckets = store.history(3000, 0, 5_000, 1_000).unwrap();
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].at, 1_000);
        assert_eq!(buckets[0].cpu_percent, 15.0);
        // Bytes add up across a bucket instead of averaging
        assert_eq!((buckets[0].bytes_in, buckets[0].bytes_out), (200, 800));
        assert_eq!(store.first_seen(3000).unwrap(), Some(1_000));

        assert_eq!(store.prune(1_600).unwrap(), 3);
        assert_eq!(store.samples(3000, 0, 5_000).unwrap().len(), 1);
    }
}

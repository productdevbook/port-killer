//! Shared daemon state

use crate::routes::RouteManager;
use portkiller_core::{Event, Inventory, ProjectDetector, ScanOptions, Scanner, Snapshot};
use portkiller_proto::{Config, Notification, methods::notify};
use portkiller_store::Store;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{Notify, RwLock, broadcast};

pub struct Paths {
    pub endpoint: String,
    pub database: PathBuf,
    pub config: PathBuf,
}

/// Scanner state lives behind a blocking mutex: scans run on the blocking pool
pub struct ScanState {
    pub scanner: Scanner,
    pub projects: ProjectDetector,
    pub traffic: portkiller_core::traffic::Meter,
    #[cfg(target_os = "linux")]
    pub clashes: crate::clash::Seen,
}

pub struct Daemon {
    pub paths: Paths,
    pub started_at: u64,
    pub config: RwLock<Config>,
    pub snapshot: RwLock<Snapshot>,
    pub inventory: RwLock<Inventory>,
    pub scan: Mutex<ScanState>,
    pub store: Mutex<Store>,
    pub routes: RouteManager,
    /// Live inventories of machines that run their own pkd
    pub machines: crate::machines::Links,

    /// Fan-out to subscribed clients
    pub bus: broadcast::Sender<Notification>,
    /// Ask the scan loop to run now
    pub wake: Notify,
    /// Ports sampled every second until the given time (compare)
    pub watched: Mutex<HashMap<u16, u64>>,
    /// PIDs we are stopping, with when we started: their `closed` event is
    /// redundant with the `killed` one we record
    pub killing: Mutex<HashMap<u32, u64>>,
    /// Route processes we spawned (cloudflared, kubectl): pid → (the port
    /// they serve, when they exited or `u64::MAX` while running). Their own
    /// side ports (metrics) are plumbing, not activity.
    pub helpers: Mutex<HashMap<u32, (u16, u64)>>,
    /// Holds back `opened` events for throwaway ephemeral ports
    pub debounce: Mutex<portkiller_core::Debouncer>,

    pub interval_ms: AtomicU64,
    pub clients: AtomicUsize,
    pub shutdown: Notify,
}

impl Daemon {
    pub fn new(paths: Paths, config: Config, store: Store) -> anyhow::Result<Arc<Self>> {
        let options = ScanOptions {
            tcp: true,
            udp: config.scan.udp,
        };
        let (bus, _) = broadcast::channel(1024);
        let interval = config.scan.min_interval_ms;
        Ok(Arc::new_cyclic(|weak| Self {
            paths,
            started_at: portkiller_core::now_ms(),
            config: RwLock::new(config),
            snapshot: RwLock::new(Snapshot::default()),
            inventory: RwLock::new(Inventory::default()),
            scan: Mutex::new(ScanState {
                scanner: Scanner::new(options).expect("process table"),
                projects: ProjectDetector::new(),
                traffic: Default::default(),
                #[cfg(target_os = "linux")]
                clashes: Default::default(),
            }),
            store: Mutex::new(store),
            routes: RouteManager::new(weak.clone()),
            machines: Default::default(),
            bus,
            wake: Notify::new(),
            watched: Mutex::new(HashMap::new()),
            killing: Mutex::new(HashMap::new()),
            helpers: Mutex::new(HashMap::new()),
            debounce: Mutex::default(),
            interval_ms: AtomicU64::new(interval),
            clients: AtomicUsize::new(0),
            shutdown: Notify::new(),
        }))
    }

    pub fn publish<T: Serialize>(&self, method: &str, params: &T) {
        if let Ok(value) = serde_json::to_value(params) {
            // No receivers is fine: nobody is subscribed
            let _ = self.bus.send(Notification::new(method, value));
        }
    }

    /// Persist an event and push it to subscribers
    pub fn record(&self, mut event: Event) -> Event {
        if let Err(e) = self.store.lock().unwrap().insert_event(&mut event) {
            tracing::warn!(error = %e, "failed to store event");
        }
        self.publish(notify::EVENT, &event);
        event
    }

    pub fn interval_ms(&self) -> u64 {
        self.interval_ms.load(Ordering::Relaxed)
    }
}

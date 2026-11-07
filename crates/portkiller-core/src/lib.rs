//! PortKiller Core
//!
//! Everything the daemon (`pkd`) and the CLI (`pk`) need to know about this
//! machine, with no I/O policy of its own:
//!
//! - [`scan`]: listening sockets and their processes, straight from the OS
//! - [`project`]: which repo or package a process belongs to
//! - [`docker`]: published container ports and compose projects
//! - [`inventory`]: services grouped by project ("services, not ports")
//! - [`events`]: what changed between two scans
//! - [`kill`]: graceful, force and tree kills
//! - [`traffic`]: bytes in and out per listening port
//! - [`hosts`]: hosts-file names for listening addresses (kubefwd)

pub mod docker;
pub mod events;
pub mod hosts;
pub mod inventory;
pub mod kill;
pub mod models;
pub mod project;
pub mod scan;
pub mod traffic;

pub use events::{Actor, Debouncer, Event, EventKind};
pub use inventory::Inventory;
pub use kill::{KillError, KillMode, KillOptions};
pub use models::{
    Listener, ProcessInfo, ProcessType, Project, ProjectKind, Protocol, Runtime, Service,
    ServiceSource,
};
pub use project::ProjectDetector;
pub use scan::{ScanError, ScanOptions, Scanner, Snapshot, now_ms};

/// Library version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

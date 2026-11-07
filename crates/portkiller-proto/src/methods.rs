//! Method and notification names
//!
//! | method            | params              | result            |
//! |-------------------|---------------------|-------------------|
//! | `daemon.status`   | –                   | [`Status`]        |
//! | `daemon.shutdown` | –                   | `true`            |
//! | `scan.now`        | –                   | [`Inventory`]     |
//! | `ports.list`      | [`ListPorts`]       | `[PortRow]`       |
//! | `services.list`   | –                   | [`Inventory`]     |
//! | `kill`            | [`KillParams`]      | [`KillOutcome`]   |
//! | `events.list`     | [`EventsQuery`]     | `[Event]`         |
//! | `history.get`     | [`HistoryQuery`]    | `[Sample]`        |
//! | `compare.watch`   | [`CompareWatch`]    | [`CompareReport`] |
//! | `compare.report`  | [`CompareQuery`]    | [`CompareReport`] |
//! | `subscribe`       | [`Subscribe`]       | `true`            |
//! | `rules.list`      | –                   | `[Rule]`          |
//! | `rules.set`       | `[Rule]`            | `[Rule]`          |
//! | `routes.list`     | –                   | `[Route]`         |
//! | `routes.start`    | [`RouteSpec`]       | [`Route`]         |
//! | `routes.stop`     | [`RouteId`]         | [`Route`]         |
//! | `machines.list`   | –                   | `[MachineStatus]` |
//! | `config.get`      | –                   | [`Config`]        |
//! | `config.set`      | [`Config`]          | [`Config`]        |
//!
//! [`Status`]: crate::Status
//! [`Inventory`]: portkiller_core::Inventory
//! [`ListPorts`]: crate::ListPorts
//! [`KillParams`]: crate::KillParams
//! [`KillOutcome`]: crate::KillOutcome
//! [`EventsQuery`]: crate::EventsQuery
//! [`HistoryQuery`]: crate::HistoryQuery
//! [`CompareWatch`]: crate::CompareWatch
//! [`CompareQuery`]: crate::CompareQuery
//! [`CompareReport`]: crate::CompareReport
//! [`Subscribe`]: crate::Subscribe
//! [`RouteSpec`]: crate::RouteSpec
//! [`RouteId`]: crate::RouteId
//! [`Route`]: crate::Route
//! [`Config`]: crate::Config

pub const DAEMON_STATUS: &str = "daemon.status";
pub const DAEMON_SHUTDOWN: &str = "daemon.shutdown";
pub const SCAN_NOW: &str = "scan.now";
pub const PORTS_LIST: &str = "ports.list";
pub const SERVICES_LIST: &str = "services.list";
pub const KILL: &str = "kill";
pub const EVENTS_LIST: &str = "events.list";
pub const HISTORY_GET: &str = "history.get";
pub const COMPARE_WATCH: &str = "compare.watch";
pub const COMPARE_REPORT: &str = "compare.report";
pub const SUBSCRIBE: &str = "subscribe";
pub const RULES_LIST: &str = "rules.list";
pub const RULES_SET: &str = "rules.set";
pub const ROUTES_LIST: &str = "routes.list";
pub const ROUTES_START: &str = "routes.start";
pub const ROUTES_STOP: &str = "routes.stop";
pub const MACHINES_LIST: &str = "machines.list";
pub const CONFIG_GET: &str = "config.get";
pub const CONFIG_SET: &str = "config.set";

/// Notifications pushed after `subscribe`
pub mod notify {
    /// params: [`Event`](portkiller_core::Event)
    pub const EVENT: &str = "event";
    /// params: [`Inventory`](portkiller_core::Inventory), sent when it changes
    pub const INVENTORY: &str = "inventory";
    /// params: [`Route`](crate::Route)
    pub const ROUTE: &str = "route";
    /// params: [`Alert`](crate::Alert), for the shell to show as an OS notification
    pub const ALERT: &str = "alert";
    /// params: [`MachineStatus`](crate::MachineStatus), when a linked
    /// machine's inventory changes
    pub const MACHINE: &str = "machine";
}

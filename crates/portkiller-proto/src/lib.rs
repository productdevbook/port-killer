//! The `pkd` wire protocol
//!
//! Newline-delimited JSON-RPC 2.0 over a local socket: a Unix domain socket
//! in the user's runtime directory, or a named pipe on Windows. Every client
//! (menu bar shells, `pk`, editor extensions) speaks exactly this.
//!
//! Requests are `{"jsonrpc":"2.0","id":1,"method":"services.list"}`. After
//! `subscribe`, the daemon also pushes notifications (no `id`) on the same
//! connection: `event` with an [`Event`](portkiller_core::Event) and
//! `inventory` with an [`Inventory`](portkiller_core::Inventory).

pub mod card;
pub mod endpoint;
pub mod methods;
pub mod remote;
pub mod rpc;
pub mod types;

#[cfg(feature = "client")]
pub mod client;

pub use rpc::{Message, Notification, Request, Response, RpcError};
pub use types::*;

/// Bumped on any breaking change to methods or types
pub const PROTOCOL_VERSION: u32 = 1;

//! The local socket server
//!
//! One task per connection. Each request runs in its own task, so a long
//! `compare.watch` does not block other calls on the same connection;
//! responses and pushed notifications share one writer.

use crate::daemon::Daemon;
use crate::handlers;
use anyhow::{Context, Result, bail};
use interprocess::local_socket::ListenerOptions;
use interprocess::local_socket::tokio::{Listener, Stream, prelude::*};
use portkiller_proto::endpoint::Endpoint;
use portkiller_proto::{Request, Response, RpcError, Subscribe, Topic, methods as m};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc};

/// Whether another daemon already answers on the endpoint
pub async fn answering(endpoint: &Endpoint) -> bool {
    match endpoint.name() {
        Ok(name) => Stream::connect(name).await.is_ok(),
        Err(_) => false,
    }
}

pub async fn bind(endpoint: &Endpoint) -> Result<Listener> {
    if let Endpoint::Path(path) = endpoint {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if path.exists() {
            // A live daemon answers; a stale file from a crash does not
            if answering(endpoint).await {
                bail!("pkd is already running at {}", path.display());
            }
            std::fs::remove_file(path)?;
        }
    }
    let listener = ListenerOptions::new()
        .name(endpoint.name()?)
        .create_tokio()
        .with_context(|| format!("cannot listen on {}", endpoint.display()))?;

    #[cfg(unix)]
    if let Endpoint::Path(path) = endpoint {
        use std::os::unix::fs::PermissionsExt;
        // Only this user may talk to the daemon: it can kill their processes
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(listener)
}

pub async fn serve(daemon: Arc<Daemon>, listener: Listener) {
    loop {
        tokio::select! {
            conn = listener.accept() => match conn {
                Ok(stream) => {
                    tokio::spawn(connection(daemon.clone(), stream));
                }
                Err(e) => tracing::warn!(error = %e, "accept failed"),
            },
            _ = daemon.shutdown.notified() => return,
        }
    }
}

async fn connection(daemon: Arc<Daemon>, stream: Stream) {
    daemon.clients.fetch_add(1, Ordering::Relaxed);
    let (reader, mut writer) = tokio::io::split(stream);
    let (tx, mut rx) = mpsc::channel::<String>(256);

    let write_task = tokio::spawn(async move {
        while let Some(mut line) = rx.recv().await {
            line.push('\n');
            if writer.write_all(line.as_bytes()).await.is_err() {
                break;
            }
        }
    });

    let mut lines = BufReader::new(reader).lines();
    let mut subscribed = false;
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let err = RpcError::new(RpcError::PARSE_ERROR, e.to_string());
                let _ = tx.send(encode(&Response::err(Value::Null, err))).await;
                continue;
            }
        };

        if request.method == m::SUBSCRIBE {
            let response = match serde_json::from_value::<Subscribe>(request.params) {
                Ok(sub) if !subscribed => {
                    subscribed = true;
                    let topics: HashSet<Topic> = sub.topics.into_iter().collect();
                    tokio::spawn(forward(daemon.bus.subscribe(), topics, tx.clone()));
                    Response::ok(request.id, Value::Bool(true))
                }
                Ok(_) => Response::err(
                    request.id,
                    RpcError::new(RpcError::INVALID_REQUEST, "already subscribed"),
                ),
                Err(e) => Response::err(request.id, RpcError::invalid_params(e)),
            };
            let _ = tx.send(encode(&response)).await;
            continue;
        }

        let daemon = daemon.clone();
        let tx = tx.clone();
        tokio::spawn(async move {
            let response = match handlers::dispatch(&daemon, &request.method, request.params).await
            {
                Ok(result) => Response::ok(request.id, result),
                Err(err) => Response::err(request.id, err),
            };
            let _ = tx.send(encode(&response)).await;
        });
    }

    drop(tx);
    let _ = write_task.await;
    daemon.clients.fetch_sub(1, Ordering::Relaxed);
}

/// Push bus notifications for the topics this client asked for
async fn forward(
    mut bus: broadcast::Receiver<portkiller_proto::Notification>,
    topics: HashSet<Topic>,
    tx: mpsc::Sender<String>,
) {
    use portkiller_proto::methods::notify;
    loop {
        let n = match bus.recv().await {
            Ok(n) => n,
            // A slow client misses some updates rather than stalling the daemon
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let topic = match n.method.as_str() {
            notify::EVENT => Topic::Events,
            notify::INVENTORY => Topic::Inventory,
            notify::ROUTE => Topic::Routes,
            notify::ALERT => Topic::Alerts,
            notify::MACHINE => Topic::Machines,
            _ => continue,
        };
        if topics.contains(&topic) && tx.send(encode(&n)).await.is_err() {
            return;
        }
    }
}

fn encode<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

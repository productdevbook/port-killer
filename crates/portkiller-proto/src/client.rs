//! Async client for `pkd`, used by `pk` and by shells written in Rust

use crate::endpoint::Endpoint;
use crate::rpc::{Message, Notification, Request, RpcError};
use interprocess::local_socket::tokio::{Stream, prelude::*};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::VecDeque;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

type Reader = BufReader<Box<dyn AsyncRead + Send + Unpin>>;
type Writer = Box<dyn AsyncWrite + Send + Unpin>;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("pkd is not running at {0}")]
    NotRunning(String),

    #[error("connection to pkd failed: {0}")]
    Io(#[from] std::io::Error),

    #[error("pkd closed the connection")]
    Closed,

    #[error("bad message from pkd: {0}")]
    Decode(#[from] serde_json::Error),

    #[error(transparent)]
    Rpc(#[from] RpcError),
}

pub struct Client {
    reader: Reader,
    writer: Writer,
    next_id: u64,
    /// Notifications that arrived while waiting for a response
    backlog: VecDeque<Notification>,
}

/// Relay a byte stream to the local daemon and back until either side
/// closes: `pk bridge`, which another machine reaches over ssh. Once
/// `input` ends, replies still in flight get a moment to come back.
pub async fn relay(
    endpoint: &Endpoint,
    mut input: impl AsyncRead + Unpin,
    mut output: impl AsyncWrite + Unpin,
) -> Result<(), ClientError> {
    // Both directions through `&Stream`: with `tokio::io::split` halves the
    // relay on Windows never noticed the daemon going away
    let stream = Client::connect_raw(endpoint).await?;
    let (mut from_pkd, mut to_pkd) = (&stream, &stream);
    let up = async {
        tokio::io::copy(&mut input, &mut to_pkd).await?;
        let _ = to_pkd.flush().await;
        Ok::<_, std::io::Error>(())
    };
    let down = async {
        tokio::io::copy(&mut from_pkd, &mut output).await?;
        output.flush().await
    };
    tokio::pin!(up, down);
    tokio::select! {
        r = &mut down => r?,
        r = &mut up => {
            r?;
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), &mut down).await;
        }
    }
    Ok(())
}

impl Client {
    pub async fn connect(endpoint: &Endpoint) -> Result<Self, ClientError> {
        let stream = Self::connect_raw(endpoint).await?;
        let (reader, writer) = tokio::io::split(stream);
        Ok(Self::over(reader, writer))
    }

    /// Speak the protocol over any byte stream, e.g. the stdio of
    /// `ssh host pk bridge` to reach another machine's daemon
    pub fn over(
        reader: impl AsyncRead + Send + Unpin + 'static,
        writer: impl AsyncWrite + Send + Unpin + 'static,
    ) -> Self {
        Self {
            reader: BufReader::new(Box::new(reader)),
            writer: Box::new(writer),
            next_id: 1,
            backlog: VecDeque::new(),
        }
    }

    /// The raw local connection, for relaying it elsewhere (`pk bridge`)
    pub async fn connect_raw(endpoint: &Endpoint) -> Result<Stream, ClientError> {
        Stream::connect(endpoint.name()?).await.map_err(|e| {
            use std::io::ErrorKind::*;
            match e.kind() {
                NotFound | ConnectionRefused | AddrNotAvailable => {
                    ClientError::NotRunning(endpoint.display())
                }
                _ => ClientError::Io(e),
            }
        })
    }

    pub async fn connect_default() -> Result<Self, ClientError> {
        Self::connect(&Endpoint::default_for_user()).await
    }

    /// Call a method and decode its result
    pub async fn call<P: Serialize, R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: P,
    ) -> Result<R, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let request = Request::new(id, method, serde_json::to_value(params)?);
        let mut line = serde_json::to_vec(&request)?;
        line.push(b'\n');
        self.writer.write_all(&line).await?;

        loop {
            match self.read_message().await? {
                Message::Response(r) if r.id == id => {
                    if let Some(err) = r.error {
                        return Err(err.into());
                    }
                    return Ok(serde_json::from_value(r.result.unwrap_or(Value::Null))?);
                }
                Message::Response(_) => continue,
                Message::Notification(n) => self.backlog.push_back(n),
            }
        }
    }

    /// Wait for the next pushed notification (after `subscribe`)
    pub async fn next_notification(&mut self) -> Result<Notification, ClientError> {
        if let Some(n) = self.backlog.pop_front() {
            return Ok(n);
        }
        loop {
            if let Message::Notification(n) = self.read_message().await? {
                return Ok(n);
            }
        }
    }

    async fn read_message(&mut self) -> Result<Message, ClientError> {
        let mut line = String::new();
        loop {
            line.clear();
            if self.reader.read_line(&mut line).await? == 0 {
                return Err(ClientError::Closed);
            }
            if !line.trim().is_empty() {
                return Ok(serde_json::from_str(&line)?);
            }
        }
    }
}

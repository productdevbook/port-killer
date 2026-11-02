//! Async client for `pkd`, used by `pk` and by shells written in Rust

use crate::endpoint::Endpoint;
use crate::rpc::{Message, Notification, Request, RpcError};
use interprocess::local_socket::tokio::{Stream, prelude::*};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::VecDeque;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};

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
    reader: BufReader<ReadHalf<Stream>>,
    writer: WriteHalf<Stream>,
    next_id: u64,
    /// Notifications that arrived while waiting for a response
    backlog: VecDeque<Notification>,
}

impl Client {
    pub async fn connect(endpoint: &Endpoint) -> Result<Self, ClientError> {
        let stream = Stream::connect(endpoint.name()?).await.map_err(|e| {
            use std::io::ErrorKind::*;
            match e.kind() {
                NotFound | ConnectionRefused | AddrNotAvailable => {
                    ClientError::NotRunning(endpoint.display())
                }
                _ => ClientError::Io(e),
            }
        })?;
        let (reader, writer) = tokio::io::split(stream);
        Ok(Self {
            reader: BufReader::new(reader),
            writer,
            next_id: 1,
            backlog: VecDeque::new(),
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

//! Messages to an allocation's task and the handle that sends them.

use super::AllocationId;
use crate::error::TurnError;
use bytes::Bytes;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

type Reply<T> = oneshot::Sender<T>;

#[derive(Debug)]
pub(super) enum Command {
    Refresh(u32, Reply<u32>),
    CreatePermission(IpAddr, Reply<Result<(), TurnError>>),
    BindChannel(u16, SocketAddr, Reply<Result<(), TurnError>>),
    SendToPeer(SocketAddr, Bytes),
    SendOnChannel(u16, Bytes),
    Shutdown,
}

/// The allocation's queue is full or its task has ended.
#[derive(Debug)]
pub struct NotDelivered;

#[derive(Debug, Clone)]
pub struct AllocationHandle {
    pub id: AllocationId,
    /// Owner of the allocation (the `user_id` part of the credentials).
    pub user_id: Arc<str>,
    pub(super) tx: mpsc::Sender<Command>,
}

impl AllocationHandle {
    /// Extends the lifetime (0 deletes the allocation) and returns the granted seconds.
    pub async fn refresh(&self, lifetime_secs: u32) -> Result<u32, TurnError> {
        self.request(|reply| Command::Refresh(lifetime_secs, reply))
            .await
    }

    pub async fn create_permission(&self, peer: IpAddr) -> Result<(), TurnError> {
        self.request(|reply| Command::CreatePermission(peer, reply))
            .await?
    }

    pub async fn bind_channel(&self, channel: u16, peer: SocketAddr) -> Result<(), TurnError> {
        self.request(|reply| Command::BindChannel(channel, peer, reply))
            .await?
    }

    /// Data path: never blocks.
    pub fn send_to_peer(&self, peer: SocketAddr, payload: Bytes) -> Result<(), NotDelivered> {
        self.try_send(Command::SendToPeer(peer, payload))
    }

    /// Data path: never blocks.
    pub fn send_on_channel(&self, channel: u16, payload: Bytes) -> Result<(), NotDelivered> {
        self.try_send(Command::SendOnChannel(channel, payload))
    }

    pub async fn shutdown(&self) {
        let _ = self.tx.send(Command::Shutdown).await;
    }

    fn try_send(&self, command: Command) -> Result<(), NotDelivered> {
        self.tx.try_send(command).map_err(|_| NotDelivered)
    }

    /// Sends a command and waits for the answer. A closed queue means the allocation is gone.
    async fn request<T>(&self, command: impl FnOnce(Reply<T>) -> Command) -> Result<T, TurnError> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(command(reply))
            .await
            .map_err(|_| TurnError::AllocationMismatch)?;
        answer.await.map_err(|_| TurnError::AllocationMismatch)
    }
}

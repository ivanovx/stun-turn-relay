//! The task behind one allocation.

use super::bandwidth::Bandwidth;
use super::channels::Channels;
use super::handle::Command;
use super::permissions::Permissions;
use super::{AllocationHandle, AllocationId};
use crate::config::MAX_LIFETIME_SECS;
use crate::error::TurnError;
use crate::protocol::stun::TransactionId;
use crate::protocol::turn::{data_indication, encode_channel_data};
use crate::rate_limit::Rate;
use crate::telemetry::Metrics;
use crate::udp::MAX_DATAGRAM;
use bytes::Bytes;
use std::net::SocketAddr;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tracing::debug;

pub struct AllocationParams {
    pub id: AllocationId,
    pub user_id: Arc<str>,
    pub client_addr: SocketAddr,
    pub relayed: UdpSocket,
    /// The main listening socket: traffic back to the client goes out through it.
    pub main_socket: Arc<UdpSocket>,
    pub lifetime_secs: u32,
    pub queue_capacity: usize,
    /// Bytes per second in each direction.
    pub bandwidth: Option<Rate>,
    pub closed: mpsc::Sender<AllocationClosed>,
    pub metrics: Arc<Metrics>,
}

/// Reported to the registry when the task ends; the relay port is free by then.
#[derive(Debug)]
pub struct AllocationClosed {
    pub id: AllocationId,
    pub bytes_relayed: u64,
}

/// Starts the task. It runs until the lifetime expires, `shutdown`, or a refresh to 0.
pub fn spawn(params: AllocationParams) -> AllocationHandle {
    let (tx, commands) = mpsc::channel(params.queue_capacity);
    let handle = AllocationHandle {
        id: params.id,
        user_id: params.user_id,
        tx,
    };
    let actor = Actor {
        id: params.id,
        client_addr: params.client_addr,
        relayed: params.relayed,
        main_socket: params.main_socket,
        commands,
        metrics: params.metrics,
        expires_at: expiry(params.lifetime_secs),
        permissions: Permissions::default(),
        channels: Channels::default(),
        to_peers: Bandwidth::new(params.bandwidth),
        to_client: Bandwidth::new(params.bandwidth),
        bytes_relayed: 0,
        indications_sent: 0,
    };
    let closed = params.closed;
    tokio::spawn(async move {
        let id = actor.id;
        let bytes_relayed = actor.run().await;
        // The registry may already be gone during shutdown.
        let _ = closed.send(AllocationClosed { id, bytes_relayed }).await;
    });
    handle
}

fn expiry(lifetime_secs: u32) -> Instant {
    Instant::now() + Duration::from_secs(lifetime_secs.into())
}

struct Actor {
    id: AllocationId,
    client_addr: SocketAddr,
    relayed: UdpSocket,
    main_socket: Arc<UdpSocket>,
    commands: mpsc::Receiver<Command>,
    metrics: Arc<Metrics>,
    expires_at: Instant,
    permissions: Permissions,
    channels: Channels,
    to_peers: Bandwidth,
    to_client: Bandwidth,
    bytes_relayed: u64,
    indications_sent: u32,
}

impl Actor {
    /// Consumes the actor, so the relayed socket is closed when this returns the byte count.
    async fn run(mut self) -> u64 {
        // +1 byte to detect oversized datagrams instead of silently truncating.
        let mut buf = vec![0u8; MAX_DATAGRAM + 1];
        loop {
            tokio::select! {
                _ = sleep_until(self.expires_at) => {
                    debug!(id = self.id.0, "allocation lifetime expired");
                    break;
                }
                command = self.commands.recv() => {
                    let Some(command) = command else { break };
                    if self.handle(command).await.is_break() {
                        break;
                    }
                }
                received = self.relayed.recv_from(&mut buf) => match received {
                    Ok((n, peer)) if n <= MAX_DATAGRAM => self.relay_to_client(peer, &buf[..n]).await,
                    Ok(_) => self.metrics.dropped_packets.inc(),
                    Err(e) => debug!(id = self.id.0, error = %e, "relayed recv_from failed"),
                },
            }
        }
        self.bytes_relayed
    }

    /// `Break` ends the allocation.
    async fn handle(&mut self, command: Command) -> ControlFlow<()> {
        match command {
            Command::Shutdown => return ControlFlow::Break(()),
            Command::Refresh(0, reply) => {
                // RFC 5766 §7.2: lifetime 0 deletes the allocation.
                let _ = reply.send(0);
                return ControlFlow::Break(());
            }
            Command::Refresh(lifetime_secs, reply) => {
                let granted = lifetime_secs.min(MAX_LIFETIME_SECS);
                self.expires_at = expiry(granted);
                let _ = reply.send(granted);
            }
            Command::CreatePermission(ip, reply) => {
                let _ = reply.send(self.permissions.grant(ip));
            }
            Command::BindChannel(channel, peer, reply) => {
                let _ = reply.send(self.bind_channel(channel, peer));
            }
            Command::SendToPeer(peer, payload) => self.relay_to_peer(peer, &payload).await,
            Command::SendOnChannel(channel, payload) => {
                self.relay_on_channel(channel, payload).await
            }
        }
        ControlFlow::Continue(())
    }

    /// A successful bind also installs / refreshes the permission for the peer IP.
    fn bind_channel(&mut self, channel: u16, peer: SocketAddr) -> Result<(), TurnError> {
        self.channels.check_bind(channel, peer)?;
        self.permissions.grant(peer.ip())?;
        self.channels.bind(channel, peer);
        Ok(())
    }

    async fn relay_on_channel(&mut self, channel: u16, payload: Bytes) {
        match self.channels.peer(channel) {
            Some(peer) => self.relay_to_peer(peer, &payload).await,
            None => self.metrics.dropped_packets.inc(),
        }
    }

    async fn relay_to_peer(&mut self, peer: SocketAddr, payload: &[u8]) {
        if !self.permissions.allows(peer.ip()) {
            self.metrics.packet_dropped(&self.metrics.permission_drops);
            return;
        }
        if !self.to_peers.allows(payload.len()) {
            self.metrics.packet_dropped(&self.metrics.bandwidth_drops);
            return;
        }
        let sent = self.relayed.send_to(payload, peer).await;
        self.account(sent.map(|_| payload.len()));
    }

    /// ChannelData if the peer has a live channel binding, otherwise a Data indication.
    async fn relay_to_client(&mut self, peer: SocketAddr, data: &[u8]) {
        if !self.permissions.allows(peer.ip()) {
            self.metrics.packet_dropped(&self.metrics.permission_drops);
            return;
        }
        if !self.to_client.allows(data.len()) {
            self.metrics.packet_dropped(&self.metrics.bandwidth_drops);
            return;
        }
        let frame = match self.channels.channel(peer) {
            Some(channel) => encode_channel_data(channel, data),
            None => data_indication(peer, self.next_transaction_id(), data),
        };
        let sent = self.main_socket.send_to(&frame, self.client_addr).await;
        self.account(sent.map(|_| data.len()));
    }

    fn account(&mut self, sent: std::io::Result<usize>) {
        match sent {
            Ok(payload_len) => {
                self.bytes_relayed += payload_len as u64;
                self.metrics.relayed_bytes.add(payload_len);
                self.metrics.packet_sent(payload_len);
            }
            Err(e) => {
                debug!(id = self.id.0, error = %e, "relaying a packet failed");
                self.metrics.dropped_packets.inc();
            }
        }
    }

    /// Nobody answers indications, so allocation id + sequence number is distinct enough
    /// and needs no RNG.
    fn next_transaction_id(&mut self) -> TransactionId {
        let mut id = TransactionId::default();
        id[..8].copy_from_slice(&self.id.0.to_be_bytes());
        id[8..].copy_from_slice(&self.indications_sent.to_be_bytes());
        self.indications_sent = self.indications_sent.wrapping_add(1);
        id
    }
}

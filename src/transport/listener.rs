//! Receive loop of the main socket. Several workers may share one listener.

use super::classify::{Datagram, classify};
use crate::control::{self, ControlContext};
use crate::protocol::stun::{StunMessage, decode_xor_address};
use crate::protocol::turn::attr;
use crate::telemetry::Metrics;
use crate::udp::MAX_DATAGRAM;
use bytes::Bytes;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::{Semaphore, watch};
use tracing::{debug, warn};

#[derive(Clone)]
pub struct Listener {
    socket: Arc<UdpSocket>,
    ctx: Arc<ControlContext>,
    /// Bounds the number of control requests in flight.
    control_slots: Arc<Semaphore>,
}

impl Listener {
    pub fn new(socket: Arc<UdpSocket>, ctx: ControlContext, control_pool: usize) -> Self {
        Listener {
            socket,
            ctx: Arc::new(ctx),
            control_slots: Arc::new(Semaphore::new(control_pool)),
        }
    }

    /// Runs one worker until `shutdown` changes.
    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        // +1 byte so oversized datagrams can be detected instead of silently truncated.
        let mut buf = vec![0u8; MAX_DATAGRAM + 1];
        loop {
            tokio::select! {
                _ = shutdown.changed() => break,
                received = self.socket.recv_from(&mut buf) => match received {
                    Ok((n, src)) => self.on_datagram(&buf[..n], src).await,
                    Err(e) if is_connection_reset(&e) => {
                        debug!(error = %e, "UDP peer reset the socket");
                    }
                    Err(e) => warn!(error = %e, "recv_from failed"),
                },
            }
        }
    }

    async fn on_datagram(&self, data: &[u8], src: SocketAddr) {
        if data.len() > MAX_DATAGRAM {
            debug!(%src, "dropping oversized datagram");
            self.metrics()
                .packet_dropped(&self.metrics().oversize_drops);
            return;
        }
        self.metrics().packet_received(data.len());

        match classify(Bytes::copy_from_slice(data), src) {
            Datagram::Reply(response) => {
                if self.ctx.may_answer_unauthenticated(src) {
                    self.reply(&response, src).await;
                }
            }
            Datagram::Request(msg, raw) => self.spawn_request(msg, raw, src),
            Datagram::SendIndication(msg) => self.on_send_indication(&msg, src),
            Datagram::ChannelData { channel, payload } => {
                self.on_channel_data(channel, payload, src);
            }
            Datagram::Drop => {}
        }
    }

    async fn reply(&self, response: &[u8], src: SocketAddr) {
        match self.socket.send_to(response, src).await {
            Ok(_) => self.metrics().packet_sent(response.len()),
            Err(e) => {
                warn!(error = %e, "send_to failed");
                self.metrics().dropped_packets.inc();
            }
        }
    }

    /// Control requests may wait for other tasks, so they never block the receive loop.
    fn spawn_request(&self, msg: StunMessage, raw: Bytes, src: SocketAddr) {
        let Ok(slot) = self.control_slots.clone().try_acquire_owned() else {
            self.metrics()
                .packet_dropped(&self.metrics().control_pool_drops);
            return;
        };
        let listener = self.clone();
        tokio::spawn(async move {
            let response = control::handle_request(&listener.ctx, &msg, &raw, src).await;
            if let Some(response) = response {
                listener.reply(&response, src).await;
            }
            drop(slot);
        });
    }

    /// Invalid indications are silently dropped, as the RFC requires. No peer check here:
    /// a permission can only exist for a peer that passed the policy.
    fn on_send_indication(&self, msg: &StunMessage, src: SocketAddr) {
        let Some(allocation) = self.ctx.registry.lookup(src) else {
            self.no_allocation();
            return;
        };
        let (Some(peer), Some(data)) = (
            msg.attribute(attr::XOR_PEER_ADDRESS),
            msg.attribute(attr::DATA),
        ) else {
            return;
        };
        let Ok(peer) = decode_xor_address(&peer.value, &msg.transaction_id) else {
            return;
        };
        if allocation.send_to_peer(peer, data.value.clone()).is_err() {
            self.queue_full();
        }
    }

    /// The hottest path: one lookup, one non-blocking send, no copy.
    fn on_channel_data(&self, channel: u16, payload: Bytes, src: SocketAddr) {
        self.metrics().channel_data_packets.inc();
        let Some(allocation) = self.ctx.registry.lookup(src) else {
            self.no_allocation();
            return;
        };
        if allocation.send_on_channel(channel, payload).is_err() {
            self.queue_full();
        }
    }

    fn no_allocation(&self) {
        self.metrics()
            .packet_dropped(&self.metrics().no_allocation_drops);
    }

    fn queue_full(&self) {
        self.metrics()
            .packet_dropped(&self.metrics().queue_full_drops);
    }

    fn metrics(&self) -> &Metrics {
        self.ctx.telemetry.metrics()
    }
}

/// Windows reports WSAECONNRESET when a UDP peer closed its socket.
fn is_connection_reset(error: &io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(10054)
}

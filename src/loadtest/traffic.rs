//! ChannelData at a constant rate. Every payload carries its sequence number and send time.

use super::Params;
use super::client::CHANNEL;
use crate::protocol::turn;
use crate::udp::MAX_DATAGRAM;
use bytes::Bytes;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::{Instant, MissedTickBehavior, interval, timeout_at};

/// Sequence number (8 bytes) + send time in microseconds (8 bytes).
pub(super) const MIN_PAYLOAD: usize = 16;
/// How long to wait for late echoes after the last packet.
const DRAIN: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct TrafficStats {
    pub sent: u64,
    /// Round trip times of the echoed packets, in microseconds and arrival order.
    pub rtts_us: Vec<u32>,
}

pub(super) async fn measure(socket: Arc<UdpSocket>, params: &Params) -> Option<TrafficStats> {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(params.seconds.into()) + DRAIN;
    let receiver = tokio::spawn(receive(socket.clone(), start, deadline));
    let sent = send(&socket, start, params).await;
    let rtts_us = receiver.await.ok()?;
    Some(TrafficStats { sent, rtts_us })
}

async fn send(socket: &UdpSocket, start: Instant, params: &Params) -> u64 {
    let mut tick = interval(Duration::from_secs(1) / params.pps);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut payload = vec![0u8; params.payload.max(MIN_PAYLOAD)];
    let mut sent = 0;
    for sequence in 0..u64::from(params.seconds) * u64::from(params.pps) {
        tick.tick().await;
        payload[..8].copy_from_slice(&sequence.to_be_bytes());
        payload[8..16].copy_from_slice(&micros_since(start).to_be_bytes());
        let frame = turn::encode_channel_data(CHANNEL, &payload);
        if socket.send(&frame).await.is_ok() {
            sent += 1;
        }
    }
    sent
}

async fn receive(socket: Arc<UdpSocket>, start: Instant, deadline: Instant) -> Vec<u32> {
    let mut rtts_us = Vec::new();
    let mut buf = vec![0u8; MAX_DATAGRAM];
    while let Ok(Ok(n)) = timeout_at(deadline, socket.recv(&mut buf)).await {
        if let Some(sent_at) = send_time(&buf[..n]) {
            let rtt = micros_since(start).saturating_sub(sent_at);
            rtts_us.push(u32::try_from(rtt).unwrap_or(u32::MAX));
        }
    }
    rtts_us
}

fn send_time(datagram: &[u8]) -> Option<u64> {
    if !turn::is_channel_data(datagram) {
        return None;
    }
    let (_, payload) = turn::parse_channel_data(&Bytes::copy_from_slice(datagram)).ok()?;
    let timestamp = payload.get(8..16)?.try_into().ok()?;
    Some(u64::from_be_bytes(timestamp))
}

fn micros_since(start: Instant) -> u64 {
    start.elapsed().as_micros() as u64
}

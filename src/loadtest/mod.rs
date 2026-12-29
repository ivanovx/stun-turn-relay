//! Load generator: simulates N clients doing Allocate -> ChannelBind -> ChannelData against a
//! running relay. An in-process "peer" echoes every packet, so each client measures the full
//! client -> relay -> peer -> relay -> client round trip.
//! Run it from another machine for realistic numbers.

mod client;
mod report;
mod traffic;

pub use report::Report;

use crate::auth::HmacAlgo;
use crate::udp::MAX_DATAGRAM;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use tokio::net::UdpSocket;

#[derive(Clone)]
pub struct Params {
    pub server: SocketAddr,
    pub secret: String,
    pub realm: String,
    /// Password algorithm the server expects.
    pub algo: HmacAlgo,
    /// IP the relay will send to (must be reachable from the relay and allowed by its policy).
    pub peer_ip: IpAddr,
    pub clients: u32,
    pub seconds: u32,
    /// Packets per second and client.
    pub pps: u32,
    pub payload: usize,
}

pub async fn run(params: &Params) -> Report {
    let mut report = Report::default();
    let Ok(echo) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await else {
        report.clients_failed = params.clients;
        return report;
    };
    let port = echo.local_addr().map_or(0, |addr| addr.port());
    let peer = SocketAddr::new(params.peer_ip, port);
    let echo_task = tokio::spawn(echo_packets(echo));

    let shared = Arc::new(params.clone());
    let clients: Vec<_> = (0..params.clients)
        .map(|index| tokio::spawn(client::run(index, shared.clone(), peer)))
        .collect();
    for client in clients {
        match client.await {
            Ok(Some(stats)) => report.add(stats),
            _ => report.clients_failed += 1,
        }
    }
    echo_task.abort();
    report
}

async fn echo_packets(socket: UdpSocket) {
    let mut buf = vec![0u8; MAX_DATAGRAM];
    while let Ok((n, from)) = socket.recv_from(&mut buf).await {
        let _ = socket.send_to(&buf[..n], from).await;
    }
}

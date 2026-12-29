//! Health = the relay really answers: a STUN Binding round trip through its own socket.

use crate::protocol::stun::{Class, StunMessage, TransactionId, method};
use bytes::Bytes;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
const PROBE_ID: TransactionId = *b"health-probe";

pub(super) async fn is_healthy(relay: SocketAddr) -> bool {
    matches!(timeout(PROBE_TIMEOUT, probe(relay)).await, Ok(Ok(true)))
}

async fn probe(relay: SocketAddr) -> io::Result<bool> {
    let target = reachable(relay);
    let any_ip: IpAddr = match target {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let socket = UdpSocket::bind((any_ip, 0)).await?;
    socket.connect(target).await?;

    let request = StunMessage {
        class: Class::Request,
        method: method::BINDING,
        transaction_id: PROBE_ID,
        attributes: vec![],
    };
    socket.send(&request.encode(false)).await?;
    let mut buf = [0u8; 256];
    let n = socket.recv(&mut buf).await?;
    let response = StunMessage::parse(&Bytes::copy_from_slice(&buf[..n]));
    Ok(response.is_ok_and(|r| r.class == Class::SuccessResponse && r.transaction_id == PROBE_ID))
}

/// A wildcard listen address is reached through loopback.
fn reachable(listen: SocketAddr) -> SocketAddr {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    SocketAddr::new(ip, listen.port())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_is_probed_through_loopback() {
        let probed = |listen: &str| reachable(listen.parse().unwrap()).to_string();
        assert_eq!(probed("0.0.0.0:3478"), "127.0.0.1:3478");
        assert_eq!(probed("[::]:3478"), "[::1]:3478");
        assert_eq!(probed("192.0.2.1:3478"), "192.0.2.1:3478");
    }
}

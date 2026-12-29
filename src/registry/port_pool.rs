use crate::udp::bind_udp;
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::ops::RangeInclusive;
use tokio::net::UdpSocket;
use tracing::warn;

/// Relay ports, handed out round-robin so a released port is not reused right away.
pub(super) struct PortPool {
    bind_ip: IpAddr,
    range: RangeInclusive<u16>,
    next: u16,
    in_use: HashSet<u16>,
}

impl PortPool {
    pub fn new(bind_ip: IpAddr, range: RangeInclusive<u16>) -> Self {
        PortPool {
            bind_ip,
            next: *range.start(),
            range,
            in_use: HashSet::new(),
        }
    }

    /// Binds a socket to the next free port; ports taken by other processes are skipped.
    pub fn bind(&mut self) -> Option<(UdpSocket, u16)> {
        for _ in 0..self.range.len() {
            let port = self.advance();
            if self.in_use.contains(&port) {
                continue;
            }
            if let Ok(socket) = bind_udp(SocketAddr::new(self.bind_ip, port)) {
                self.in_use.insert(port);
                return Some((socket, port));
            }
        }
        warn!("relay port range exhausted");
        None
    }

    pub fn release(&mut self, port: u16) {
        self.in_use.remove(&port);
    }

    fn advance(&mut self) -> u16 {
        let port = self.next;
        self.next = if port == *self.range.end() {
            *self.range.start()
        } else {
            port + 1
        };
        port
    }
}

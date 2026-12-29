//! UDP socket basics shared by the listener and the relay ports.

use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::io;
use std::net::SocketAddr;
use tokio::net::UdpSocket;

/// Max accepted UDP datagram size.
pub const MAX_DATAGRAM: usize = 2048;

/// Requested size; the OS may silently cap it (Linux: net.core.rmem_max / wmem_max).
pub const BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Binds exclusively: SO_REUSEADDR / SO_REUSEPORT would let Linux hand one UDP port to two
/// sockets, and the newer one silently takes over the traffic.
pub fn bind_udp(addr: SocketAddr) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_recv_buffer_size(BUFFER_BYTES)?;
    socket.set_send_buffer_size(BUFFER_BYTES)?;
    socket.set_nonblocking(true)?;
    socket.bind(&addr.into())?;
    UdpSocket::from_std(socket.into())
}

/// Receive buffer the OS really granted.
pub fn receive_buffer(socket: &UdpSocket) -> io::Result<usize> {
    let reported = SockRef::from(socket).recv_buffer_size()?;
    // Linux reports twice the usable size, to account for its own bookkeeping.
    Ok(if cfg!(target_os = "linux") {
        reported / 2
    } else {
        reported
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn udp_ports_are_bound_exclusively() {
        let first = bind_udp("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = first.local_addr().unwrap();
        assert!(bind_udp(addr).is_err());
        drop(first);
        assert!(bind_udp(addr).is_ok());
    }
}

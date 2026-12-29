//! A client socket talking to one test server, plus accessors for responses.

use super::server::TestServer;
use crate::protocol::stun::{Class, StunMessage, decode_xor_address};
use crate::protocol::turn::{attr, decode_error_code, decode_lifetime};
use bytes::Bytes;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::timeout;

pub struct Client {
    pub socket: UdpSocket,
    server: SocketAddr,
}

impl Client {
    pub async fn new(server: &TestServer) -> Client {
        Client {
            socket: loopback_socket().await,
            server: server.addr,
        }
    }

    pub async fn send(&self, datagram: Bytes) {
        self.socket.send_to(&datagram, self.server).await.unwrap();
    }

    /// Sends a request and returns the raw response.
    pub async fn call_raw(&self, request: Bytes) -> Bytes {
        self.send(request).await;
        receive(&self.socket).await.0
    }

    pub async fn call(&self, request: Bytes) -> StunMessage {
        parse(&self.call_raw(request).await)
    }

    pub async fn expect_success(&self, request: Bytes) -> StunMessage {
        let response = self.call(request).await;
        assert_eq!(response.class, Class::SuccessResponse, "got {response:?}");
        response
    }

    pub async fn expect_error(&self, request: Bytes, code: u16) -> StunMessage {
        let response = self.call(request).await;
        assert_eq!(response.class, Class::ErrorResponse, "got {response:?}");
        let value = &response.attribute(attr::ERROR_CODE).unwrap().value;
        assert_eq!(decode_error_code(value), Some(code));
        response
    }

    pub async fn expect_silence(&self) {
        let received = timeout(Duration::from_millis(200), receive(&self.socket)).await;
        assert!(received.is_err(), "unexpected datagram");
    }
}

pub async fn loopback_socket() -> UdpSocket {
    UdpSocket::bind("127.0.0.1:0").await.unwrap()
}

pub async fn receive(socket: &UdpSocket) -> (Bytes, SocketAddr) {
    let mut buf = [0u8; 2048];
    let (n, from) = timeout(Duration::from_secs(2), socket.recv_from(&mut buf))
        .await
        .expect("timeout waiting for datagram")
        .unwrap();
    (Bytes::copy_from_slice(&buf[..n]), from)
}

pub fn parse(raw: &Bytes) -> StunMessage {
    StunMessage::parse(raw).unwrap()
}

/// Decodes an XOR-*-ADDRESS attribute.
pub fn address(msg: &StunMessage, kind: u16) -> SocketAddr {
    decode_xor_address(&msg.attribute(kind).unwrap().value, &msg.transaction_id).unwrap()
}

pub fn lifetime(msg: &StunMessage) -> u32 {
    decode_lifetime(&msg.attribute(attr::LIFETIME).unwrap().value).unwrap()
}

pub fn text(msg: &StunMessage, kind: u16) -> String {
    String::from_utf8(msg.attribute(kind).unwrap().value.to_vec()).unwrap()
}

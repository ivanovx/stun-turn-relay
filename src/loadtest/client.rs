//! One simulated TURN client: signaling first, then traffic.

use super::Params;
use super::traffic::{self, TrafficStats};
use crate::auth::{ClientCredentials, CredentialIssuer};
use crate::clock::unix_now;
use crate::protocol::stun::{Attribute, Class, StunMessage, TransactionId, encode_xor_address};
use crate::protocol::turn::{self, attr, method};
use crate::udp::MAX_DATAGRAM;
use bytes::Bytes;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::timeout;

pub(super) const CHANNEL: u16 = 0x4000;
const CREDENTIAL_TTL_SECS: u64 = 3600;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);

/// `None` if the relay could not be set up for this client.
pub(super) async fn run(index: u32, params: Arc<Params>, peer: SocketAddr) -> Option<TrafficStats> {
    let client = Client::connect(index, &params).await?;
    client.allocate().await?;
    client.bind_channel(peer).await?;
    let stats = traffic::measure(client.socket.clone(), &params).await;
    client.release().await;
    stats
}

struct Client {
    index: u32,
    socket: Arc<UdpSocket>,
    credentials: ClientCredentials,
}

impl Client {
    /// Opens a socket and gets a NONCE from the 401 to an unauthenticated request.
    async fn connect(index: u32, params: &Params) -> Option<Self> {
        let any_addr: SocketAddr = if params.server.is_ipv4() {
            (Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let socket = UdpSocket::bind(any_addr).await.ok()?;
        socket.connect(params.server).await.ok()?;

        let unauthenticated = StunMessage {
            class: Class::Request,
            method: method::REFRESH,
            transaction_id: transaction_id(index, method::REFRESH),
            attributes: vec![],
        };
        let challenge = rpc(&socket, unauthenticated.encode(false)).await?;
        let nonce = challenge.attribute(attr::NONCE)?;
        let issued = CredentialIssuer::new(&params.secret).issue(
            &format!("loadtest-{index}"),
            unix_now() + CREDENTIAL_TTL_SECS,
            params.algo,
        );
        Some(Client {
            index,
            socket: Arc::new(socket),
            credentials: ClientCredentials::new(
                issued,
                &params.realm,
                std::str::from_utf8(&nonce.value).ok()?,
            ),
        })
    }

    async fn allocate(&self) -> Option<()> {
        self.request(method::ALLOCATE, vec![turn::requested_transport_udp()])
            .await
    }

    /// Also installs the permission for the peer.
    async fn bind_channel(&self, peer: SocketAddr) -> Option<()> {
        let id = transaction_id(self.index, method::CHANNEL_BIND);
        let attributes = vec![
            Attribute::new(attr::CHANNEL_NUMBER, turn::encode_channel_number(CHANNEL)),
            Attribute::new(attr::XOR_PEER_ADDRESS, encode_xor_address(peer, &id)),
        ];
        self.request(method::CHANNEL_BIND, attributes).await
    }

    /// Best effort: lifetime 0 frees the allocation immediately.
    async fn release(&self) {
        let lifetime = Attribute::new(attr::LIFETIME, turn::encode_lifetime(0));
        let _ = self.request(method::REFRESH, vec![lifetime]).await;
    }

    async fn request(&self, method: u16, attributes: Vec<Attribute>) -> Option<()> {
        let id = transaction_id(self.index, method);
        let request = self.credentials.sign_request(method, id, attributes);
        let response = rpc(&self.socket, request).await?;
        (response.class == Class::SuccessResponse).then_some(())
    }
}

async fn rpc(socket: &UdpSocket, request: Bytes) -> Option<StunMessage> {
    socket.send(&request).await.ok()?;
    let mut buf = vec![0u8; MAX_DATAGRAM];
    let received = timeout(RESPONSE_TIMEOUT, socket.recv(&mut buf)).await;
    let n = received.ok()?.ok()?;
    StunMessage::parse(&Bytes::copy_from_slice(&buf[..n])).ok()
}

/// Distinct per client and method, which is all a load test needs.
fn transaction_id(index: u32, method: u16) -> TransactionId {
    let mut id = TransactionId::default();
    id[..4].copy_from_slice(&index.to_be_bytes());
    id[4..6].copy_from_slice(&method.to_be_bytes());
    id
}

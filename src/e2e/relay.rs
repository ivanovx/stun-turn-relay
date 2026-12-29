//! The happy path: STUN, allocation, both relay directions, refresh and release.

use super::client::{Client, address, lifetime, loopback_socket, parse, receive, text};
use super::server::{REALM, start};
use super::session::{Session, SessionOptions, peer_attribute, unsigned};
use crate::protocol::stun::{self, Attribute, Class, verify_integrity};
use crate::protocol::turn::{self, attr, method};
use bytes::Bytes;
use std::time::Duration;
use tokio::time::sleep;

#[tokio::test]
async fn binding_returns_reflexive_address() {
    let server = start((53200, 53250), &[]).await;
    let client = Client::new(&server).await;
    let request = unsigned(Class::Request, stun::method::BINDING, 1, vec![]);
    let response = client.expect_success(request).await;
    assert_eq!(
        address(&response, stun::attr::XOR_MAPPED_ADDRESS),
        client.socket.local_addr().unwrap()
    );
}

#[tokio::test]
async fn full_relay_flow() {
    let server = start((52000, 52050), &[]).await;
    let client = Client::new(&server).await;
    let peer = loopback_socket().await;
    let peer_addr = peer.local_addr().unwrap();

    // First Allocate without credentials -> 401 with REALM + NONCE.
    let transport = vec![turn::requested_transport_udp()];
    let request = unsigned(Class::Request, method::ALLOCATE, 2, transport);
    let challenge = client.expect_error(request, 401).await;
    assert_eq!(text(&challenge, attr::REALM), REALM);
    let nonce = text(&challenge, attr::NONCE);
    let options = SessionOptions {
        nonce,
        ..Default::default()
    };
    let alice = Session::with("alice", options);

    // Authenticated Allocate: default lifetime, response signed with MESSAGE-INTEGRITY.
    let raw = client.call_raw(alice.allocate(3)).await;
    let allocated = parse(&raw);
    assert_eq!(allocated.class, Class::SuccessResponse);
    assert_eq!(lifetime(&allocated), 300);
    assert!(verify_integrity(&alice.credentials.key, &raw));
    let relayed = address(&allocated, attr::XOR_RELAYED_ADDRESS);

    // A second Allocate from the same 5-tuple -> 437.
    client.expect_error(alice.allocate(4), 437).await;

    // Peer traffic without a permission is dropped.
    peer.send_to(b"early", relayed).await.unwrap();
    client.expect_silence().await;

    // CreatePermission, then client -> peer via Send indication.
    let permission = alice.create_permission(5, &[peer_addr]);
    client.expect_success(permission).await;
    let data = Attribute::new(attr::DATA, "hello");
    let send = vec![peer_attribute(peer_addr, 6), data];
    client
        .send(unsigned(Class::Indication, method::SEND, 6, send))
        .await;
    assert_eq!(receive(&peer).await, (Bytes::from("hello"), relayed));

    // peer -> client arrives as a Data indication (no channel bound yet).
    peer.send_to(b"world", relayed).await.unwrap();
    let indication = parse(&receive(&client.socket).await.0);
    assert_eq!(indication.class, Class::Indication);
    assert_eq!(indication.method, method::DATA);
    assert_eq!(address(&indication, attr::XOR_PEER_ADDRESS), peer_addr);
    assert_eq!(text(&indication, attr::DATA), "world");

    // ChannelBind 0x4000 -> peer. Conflicts: same peer on another channel, or the channel on
    // another peer -> 400. Binding the same pair again is a refresh.
    let other = "127.0.0.1:9".parse().unwrap();
    let bind = |id, channel, peer| alice.channel_bind(id, channel, peer);
    client.expect_success(bind(7, 0x4000, peer_addr)).await;
    client.expect_error(bind(8, 0x4001, peer_addr), 400).await;
    client.expect_error(bind(9, 0x4000, other), 400).await;
    client.expect_success(bind(10, 0x4000, peer_addr)).await;

    // ChannelData in both directions.
    client
        .send(turn::encode_channel_data(0x4000, b"chan"))
        .await;
    assert_eq!(receive(&peer).await, (Bytes::from("chan"), relayed));
    peer.send_to(b"back", relayed).await.unwrap();
    let frame = receive(&client.socket).await.0;
    assert!(turn::is_channel_data(&frame));
    let expected = (0x4000, Bytes::from("back"));
    assert_eq!(turn::parse_channel_data(&frame).unwrap(), expected);

    // Refresh is capped at 600 s; lifetime 0 deletes the allocation.
    let refreshed = client.expect_success(alice.refresh(11, 1000)).await;
    assert_eq!(lifetime(&refreshed), 600);
    let deleted = client.expect_success(alice.refresh(12, 0)).await;
    assert_eq!(lifetime(&deleted), 0);

    // The 5-tuple and the port are free again.
    sleep(Duration::from_millis(200)).await;
    client.expect_success(alice.allocate(13)).await;
}

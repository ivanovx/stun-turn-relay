//! Peer IP policy as seen by a client.

use super::client::Client;
use super::server::start;
use super::session::Session;
use std::net::SocketAddr;

fn peer(addr: &str) -> SocketAddr {
    addr.parse().unwrap()
}

#[tokio::test]
async fn forbidden_peers_are_rejected() {
    let server = start((52300, 52350), &[("ALLOW_PRIVATE_PEERS", "false")]).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    client.expect_success(alice.allocate(1)).await;

    let public = peer("8.8.8.8:3478");
    let private = peer("10.0.0.1:5000");
    let metadata = peer("169.254.169.254:80");
    // One forbidden peer is enough to refuse the whole CreatePermission.
    for request in [
        alice.create_permission(2, &[peer("127.0.0.1:5000")]),
        alice.create_permission(3, &[public, private]),
        alice.channel_bind(4, 0x4000, metadata),
    ] {
        client.expect_error(request, 403).await;
    }

    client
        .expect_success(alice.create_permission(5, &[public]))
        .await;
    client
        .expect_success(alice.channel_bind(6, 0x4000, public))
        .await;
}

#[tokio::test]
async fn configurable_peer_ranges() {
    let policy = [
        ("ALLOW_PRIVATE_PEERS", "false"),
        ("ALLOWED_PEER_IPS", "10.1.2.0/24"),
        ("DENIED_PEER_IPS", "8.8.8.0-8.8.8.255, 203.0.113.7"),
    ];
    let server = start((52900, 52950), &policy).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    client.expect_success(alice.allocate(1)).await;
    let permission = |id, addr| alice.create_permission(id, &[peer(addr)]);

    // Explicit exception beats the built-in "private" rule; the rest of 10/8 stays blocked.
    client.expect_success(permission(2, "10.1.2.3:5000")).await;
    client
        .expect_error(permission(3, "10.9.9.9:5000"), 403)
        .await;
    // Configured denials (range and single address).
    client
        .expect_error(permission(4, "8.8.8.8:5000"), 403)
        .await;
    let denied = alice.channel_bind(5, 0x4000, peer("203.0.113.7:1"));
    client.expect_error(denied, 403).await;
    // Everything else public is fine.
    client.expect_success(permission(6, "1.1.1.1:3478")).await;
}

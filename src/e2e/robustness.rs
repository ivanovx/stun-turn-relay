//! Lossy networks and tampering on the network path.

use super::client::{Client, address, lifetime};
use super::server::start;
use super::session::Session;
use crate::protocol::stun::{HEADER_LEN, encode_xor_address};
use crate::protocol::turn::attr;

#[tokio::test]
async fn retransmitted_allocate_gets_the_same_answer() {
    let server = start((53000, 53050), &[("MAX_ALLOCATIONS_PER_USER", "1")]).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    let request = alice.allocate(1);

    let original = client.expect_success(request.clone()).await;
    let replay = client.expect_success(request).await;
    assert_eq!(
        address(&replay, attr::XOR_RELAYED_ADDRESS),
        address(&original, attr::XOR_RELAYED_ADDRESS)
    );
    assert!((299..=300).contains(&lifetime(&replay)));

    // A new transaction, or another user reusing the transaction id, is still a mismatch.
    client.expect_error(alice.allocate(2), 437).await;
    let bob = Session::valid("bob");
    client.expect_error(bob.allocate(1), 437).await;
}

#[tokio::test]
async fn unsigned_peer_address_is_not_trusted() {
    let server = start((53100, 53150), &[]).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    client.expect_success(alice.allocate(1)).await;

    // Appended behind MESSAGE-INTEGRITY, as somebody on the network path could do.
    let mut raw = alice.create_permission(2, &[]).to_vec();
    let peer = encode_xor_address("9.9.9.9:9".parse().unwrap(), &[2; 12]);
    raw.extend_from_slice(&attr::XOR_PEER_ADDRESS.to_be_bytes());
    raw.extend_from_slice(&(peer.len() as u16).to_be_bytes());
    raw.extend_from_slice(&peer);
    let len = (raw.len() - HEADER_LEN) as u16;
    raw[2..4].copy_from_slice(&len.to_be_bytes());
    client.expect_error(raw.into(), 400).await;
}

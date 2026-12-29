use super::client::{Client, address, loopback_socket, receive};
use super::server::start;
use super::session::{Session, unsigned};
use crate::protocol::stun::{self, Attribute, Class};
use crate::protocol::turn::{self, attr, method};

#[tokio::test]
async fn quotas() {
    let limits = [("MAX_ALLOCATIONS", "2"), ("MAX_ALLOCATIONS_PER_USER", "1")];
    let server = start((52100, 52150), &limits).await;
    let c1 = Client::new(&server).await;
    let c2 = Client::new(&server).await;
    let c3 = Client::new(&server).await;

    c1.expect_success(Session::valid("bob").allocate(1)).await;
    // Same user_id (even with fresh credentials), second allocation -> 486.
    c2.expect_error(Session::valid("bob").allocate(2), 486)
        .await;
    // Another user fits; a third one exceeds the global limit -> 508.
    c2.expect_success(Session::valid("carol").allocate(3)).await;
    c3.expect_error(Session::valid("dave").allocate(4), 508)
        .await;
}

#[tokio::test]
async fn requests_without_allocation_are_a_mismatch() {
    let server = start((53300, 53350), &[]).await;
    let client = Client::new(&server).await;
    let dave = Session::valid("dave");
    let peer = "127.0.0.1:4000".parse().unwrap();
    for request in [
        dave.refresh(5, 100),
        dave.create_permission(6, &[peer]),
        dave.channel_bind(7, 0x4000, peer),
    ] {
        client.expect_error(request, 437).await;
    }
}

#[tokio::test]
async fn only_udp_transport_is_offered() {
    let server = start((53400, 53450), &[]).await;
    let client = Client::new(&server).await;
    let tcp = Attribute::new(attr::REQUESTED_TRANSPORT, vec![6, 0, 0, 0]);
    let request = Session::valid("erin").request(method::ALLOCATE, 8, vec![tcp]);
    client.expect_error(request, 400).await;
}

#[tokio::test]
async fn unauthenticated_requests_are_rate_limited_but_users_are_not() {
    // One response per second, with a burst of five.
    let server = start((53600, 53650), &[("UNAUTH_RATE_PER_IP", "1")]).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    client.expect_success(alice.allocate(1)).await;

    let binding = || unsigned(Class::Request, stun::method::BINDING, 2, vec![]);
    for _ in 0..4 {
        client.expect_success(binding()).await;
    }
    client
        .expect_error(unsigned(Class::Request, method::REFRESH, 3, vec![]), 401)
        .await;
    client.send(binding()).await;
    client
        .send(unsigned(Class::Request, method::REFRESH, 4, vec![]))
        .await;
    client.expect_silence().await;
    assert_eq!(server.metrics.unauth_rate_drops.get(), 2);

    client.expect_success(alice.refresh(5, 300)).await;
}

#[tokio::test]
async fn bandwidth_is_limited_in_both_directions() {
    // 32 kbit/s = 4000 bytes per second, which is also the burst.
    let server = start((53700, 53750), &[("MAX_BITRATE_KBPS", "32")]).await;
    let client = Client::new(&server).await;
    let peer = loopback_socket().await;
    let alice = Session::valid("alice");
    let allocated = client.expect_success(alice.allocate(1)).await;
    let relayed = address(&allocated, attr::XOR_RELAYED_ADDRESS);
    let bind = alice.channel_bind(2, 0x4000, peer.local_addr().unwrap());
    client.expect_success(bind).await;

    let payload = [0u8; 1500];
    for _ in 0..3 {
        client
            .send(turn::encode_channel_data(0x4000, &payload))
            .await;
        peer.send_to(&payload, relayed).await.unwrap();
    }
    for _ in 0..2 {
        assert_eq!(receive(&peer).await.0.len(), payload.len());
        assert_eq!(receive(&client.socket).await.0.len(), payload.len() + 4);
    }
    client.expect_silence().await;
    assert_eq!(server.metrics.bandwidth_drops.get(), 2);
}

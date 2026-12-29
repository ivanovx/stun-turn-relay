use super::client::Client;
use super::server::start;
use super::session::Session;
use crate::protocol::stun::Attribute;
use crate::protocol::turn::{attr, method};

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

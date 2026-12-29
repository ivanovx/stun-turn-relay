//! Requests for things this relay does not offer get the error code clients can react to.

use super::client::{Client, loopback_socket, receive};
use super::server::start;
use super::session::{Session, peer_attribute, unsigned};
use crate::protocol::stun::{self, Attribute, Class};
use crate::protocol::turn::{self, attr, method};

const DONT_FRAGMENT: u16 = 0x001A;
const PEER: &str = "192.0.2.7:4000";
const IPV6_PEER: &str = "[2001:db8::7]:4000";

fn family(value: u8) -> Attribute {
    Attribute::new(attr::REQUESTED_ADDRESS_FAMILY, vec![value, 0, 0, 0])
}

#[tokio::test]
async fn unknown_required_attributes_are_refused() {
    let server = start((53800, 53850), &[]).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    let with = |id, kind| {
        let extra = Attribute::new(kind, vec![]);
        alice.request(
            method::ALLOCATE,
            id,
            vec![turn::requested_transport_udp(), extra],
        )
    };

    let refused = client.expect_error(with(1, DONT_FRAGMENT), 420).await;
    let listed = refused.attribute(attr::UNKNOWN_ATTRIBUTES).unwrap();
    assert_eq!(listed.value[..], DONT_FRAGMENT.to_be_bytes());

    let binding = vec![Attribute::new(0x7001, vec![])];
    let binding = unsigned(Class::Request, stun::method::BINDING, 2, binding);
    client.expect_error(binding, 420).await;

    // Credentials are checked first.
    let anonymous = vec![Attribute::new(DONT_FRAGMENT, vec![])];
    let anonymous = unsigned(Class::Request, method::ALLOCATE, 3, anonymous);
    client.expect_error(anonymous, 401).await;

    // Optional ones (0x8000 and above) are ignored.
    client.expect_success(with(4, 0xC057)).await;
}

#[tokio::test]
async fn send_indication_with_unknown_attribute_is_dropped() {
    let server = start((53900, 53950), &[]).await;
    let client = Client::new(&server).await;
    let peer = loopback_socket().await;
    let peer_addr = peer.local_addr().unwrap();
    let alice = Session::valid("alice");
    client.expect_success(alice.allocate(1)).await;
    client
        .expect_success(alice.create_permission(2, &[peer_addr]))
        .await;

    let send = |data: &'static [u8], extra: Option<Attribute>| {
        let mut attributes = vec![
            peer_attribute(peer_addr, 3),
            Attribute::new(attr::DATA, data),
        ];
        attributes.extend(extra);
        unsigned(Class::Indication, method::SEND, 3, attributes)
    };
    let unknown = Attribute::new(DONT_FRAGMENT, vec![]);
    client.send(send(b"refused", Some(unknown))).await;
    client.send(send(b"relayed", None)).await;
    let (first, _) = receive(&peer).await;
    assert_eq!(&first[..], b"relayed");
}

#[tokio::test]
async fn other_address_family_is_refused() {
    let server = start((54000, 54050), &[]).await;
    let client = Client::new(&server).await;
    let alice = Session::valid("alice");
    let allocate = |id, value| {
        let attributes = vec![turn::requested_transport_udp(), family(value)];
        alice.request(method::ALLOCATE, id, attributes)
    };

    client.expect_error(allocate(1, 0x02), 440).await;
    client.expect_error(allocate(2, 0x07), 440).await;
    client.expect_success(allocate(3, 0x01)).await;

    let (peer, ipv6_peer) = (PEER.parse().unwrap(), IPV6_PEER.parse().unwrap());
    client
        .expect_error(alice.create_permission(4, &[peer, ipv6_peer]), 443)
        .await;
    client
        .expect_error(alice.channel_bind(5, 0x4000, ipv6_peer), 443)
        .await;

    // Deleting "the IPv6 allocation" must not delete the IPv4 one.
    let delete = |id, value| {
        let lifetime = Attribute::new(attr::LIFETIME, turn::encode_lifetime(0));
        alice.request(method::REFRESH, id, vec![lifetime, family(value)])
    };
    client.expect_error(delete(6, 0x02), 443).await;
    client.expect_success(alice.refresh(7, 300)).await;
    client.expect_success(delete(8, 0x01)).await;
}

//! Builds requests: signed ones for a user, and unsigned ones.

use super::server::{REALM, SECRET, nonce};
use crate::auth::{ClientCredentials, CredentialIssuer, HmacAlgo};
use crate::clock::unix_now;
use crate::protocol::stun::{Attribute, Class, StunMessage, TransactionId, encode_xor_address};
use crate::protocol::turn::{self, attr, method};
use bytes::Bytes;
use std::net::SocketAddr;

/// Credentials the messenger backend would hand to the app. Requests take a number that
/// stands for the transaction id.
pub struct Session {
    pub credentials: ClientCredentials,
}

/// Deviations from valid credentials, for the authentication tests.
pub struct SessionOptions {
    pub secret: &'static str,
    pub expiry: u64,
    pub nonce: String,
    pub algo: HmacAlgo,
}

impl Default for SessionOptions {
    fn default() -> Self {
        SessionOptions {
            secret: SECRET,
            expiry: unix_now() + 3600,
            nonce: nonce(unix_now()),
            algo: HmacAlgo::Sha256,
        }
    }
}

impl Session {
    pub fn valid(user_id: &str) -> Session {
        Session::with(user_id, SessionOptions::default())
    }

    pub fn with(user_id: &str, options: SessionOptions) -> Session {
        let issued =
            CredentialIssuer::new(options.secret).issue(user_id, options.expiry, options.algo);
        Session {
            credentials: ClientCredentials::new(issued, REALM, &options.nonce),
        }
    }

    pub fn request(&self, method: u16, id: u8, attributes: Vec<Attribute>) -> Bytes {
        self.credentials
            .sign_request(method, transaction(id), attributes)
    }

    pub fn allocate(&self, id: u8) -> Bytes {
        self.request(method::ALLOCATE, id, vec![turn::requested_transport_udp()])
    }

    pub fn refresh(&self, id: u8, lifetime_secs: u32) -> Bytes {
        let lifetime = Attribute::new(attr::LIFETIME, turn::encode_lifetime(lifetime_secs));
        self.request(method::REFRESH, id, vec![lifetime])
    }

    pub fn create_permission(&self, id: u8, peers: &[SocketAddr]) -> Bytes {
        let peers = peers.iter().map(|p| peer_attribute(*p, id)).collect();
        self.request(method::CREATE_PERMISSION, id, peers)
    }

    pub fn channel_bind(&self, id: u8, channel: u16, peer: SocketAddr) -> Bytes {
        let channel = Attribute::new(attr::CHANNEL_NUMBER, turn::encode_channel_number(channel));
        self.request(
            method::CHANNEL_BIND,
            id,
            vec![channel, peer_attribute(peer, id)],
        )
    }
}

pub fn unsigned(class: Class, method: u16, id: u8, attributes: Vec<Attribute>) -> Bytes {
    StunMessage {
        class,
        method,
        transaction_id: transaction(id),
        attributes,
    }
    .encode(false)
}

pub fn peer_attribute(peer: SocketAddr, id: u8) -> Attribute {
    Attribute::new(
        attr::XOR_PEER_ADDRESS,
        encode_xor_address(peer, &transaction(id)),
    )
}

fn transaction(id: u8) -> TransactionId {
    [id; 12]
}

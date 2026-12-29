//! Client side of the long-term credential mechanism (load test and end-to-end tests).

use super::credentials::{LongTermKey, long_term_key};
use crate::protocol::stun::{Attribute, Class, StunMessage, TransactionId};
use crate::protocol::turn::attr;
use bytes::Bytes;

pub struct ClientCredentials {
    username: String,
    realm: String,
    nonce: String,
    pub key: LongTermKey,
}

impl ClientCredentials {
    pub fn new((username, password): (String, String), realm: &str, nonce: &str) -> Self {
        ClientCredentials {
            key: long_term_key(&username, realm, &password),
            username,
            realm: realm.to_string(),
            nonce: nonce.to_string(),
        }
    }

    /// Authenticated request: USERNAME + REALM + NONCE + MESSAGE-INTEGRITY.
    pub fn sign_request(
        &self,
        method: u16,
        transaction_id: TransactionId,
        mut attributes: Vec<Attribute>,
    ) -> Bytes {
        attributes.extend([
            Attribute::new(attr::USERNAME, self.username.clone()),
            Attribute::new(attr::REALM, self.realm.clone()),
            Attribute::new(attr::NONCE, self.nonce.clone()),
        ]);
        StunMessage {
            class: Class::Request,
            method,
            transaction_id,
            attributes,
        }
        .encode_with_integrity(&self.key, false)
    }
}

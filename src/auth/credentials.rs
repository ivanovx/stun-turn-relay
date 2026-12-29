//! Temporary usernames and passwords, and the long-term key derived from them.

use super::HmacAlgo;
use base64::{Engine, engine::general_purpose::STANDARD};
use md5::{Digest, Md5};

/// Long-term key; signs requests and success responses (MESSAGE-INTEGRITY).
pub type LongTermKey = [u8; 16];

/// Derives passwords from the shared secret, exactly as the messenger backend does.
#[derive(Clone)]
pub struct CredentialIssuer {
    secret: Vec<u8>,
}

impl CredentialIssuer {
    pub fn new(secret: &str) -> Self {
        CredentialIssuer {
            secret: secret.as_bytes().to_vec(),
        }
    }

    /// `(username, password)` valid until `expiry_unix`.
    pub fn issue(&self, user_id: &str, expiry_unix: u64, algo: HmacAlgo) -> (String, String) {
        let username = format!("{expiry_unix}:{user_id}");
        let password = self.password_for(&username, algo);
        (username, password)
    }

    pub fn password_for(&self, username: &str, algo: HmacAlgo) -> String {
        STANDARD.encode(algo.tag(&self.secret, username.as_bytes()))
    }
}

/// key = MD5(username ":" realm ":" password)  (RFC 5389 §15.4, no SASLprep).
pub fn long_term_key(username: &str, realm: &str, password: &str) -> LongTermKey {
    Md5::digest(format!("{username}:{realm}:{password}").as_bytes()).into()
}

/// Splits a username into `(expiry_unix, user_id)`. For a bare "<expiry>" (coturn allows
/// the timestamp alone) the whole username is the identity.
pub(super) fn parse_username(username: &str) -> Option<(u64, &str)> {
    let (expiry, user_id) = match username.split_once(':') {
        Some((expiry, user_id)) if !user_id.is_empty() => (expiry, user_id),
        Some((expiry, _)) => (expiry, username),
        None => (username, username),
    };
    Some((expiry.parse().ok()?, user_id))
}

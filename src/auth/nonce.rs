//! Stateless nonces: "<unix_ts_hex>.<hmac16hex>" (always HMAC-SHA256).

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub(super) const LIFETIME_SECS: u64 = 600;
const FUTURE_SKEW_SECS: u64 = 60;
const MAC_LEN: usize = 8;

#[derive(Clone)]
pub struct NonceIssuer {
    secret: Vec<u8>,
}

impl NonceIssuer {
    pub fn new(secret: &str) -> Self {
        NonceIssuer {
            secret: secret.as_bytes().to_vec(),
        }
    }

    pub fn issue(&self, now_unix: u64) -> String {
        let timestamp = format!("{now_unix:x}");
        let tag = self.mac(&timestamp).finalize().into_bytes();
        format!("{timestamp}.{}", hex_encode(&tag[..MAC_LEN]))
    }

    pub fn is_valid(&self, nonce: &str, now_unix: u64) -> bool {
        self.issued_at(nonce).is_some_and(|issued| {
            issued <= now_unix.saturating_add(FUTURE_SKEW_SECS)
                && now_unix.saturating_sub(issued) <= LIFETIME_SECS
        })
    }

    /// Timestamp of a nonce minted by this server, `None` for anything else.
    fn issued_at(&self, nonce: &str) -> Option<u64> {
        let (timestamp, tag) = nonce.split_once('.')?;
        let tag = hex_decode(tag).filter(|tag| tag.len() == MAC_LEN)?;
        self.mac(timestamp).verify_truncated_left(&tag).ok()?;
        u64::from_str_radix(timestamp, 16).ok()
    }

    fn mac(&self, timestamp: &str) -> Hmac<Sha256> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC accepts any key length");
        mac.update(b"nonce:");
        mac.update(timestamp.as_bytes());
        mac
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

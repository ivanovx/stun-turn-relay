//! Server side: verifies signed TURN requests.

use super::HmacAlgo;
use super::credentials::{CredentialIssuer, LongTermKey, long_term_key, parse_username};
use super::nonce::NonceIssuer;
use crate::error::TurnError;
use crate::protocol::stun::{self, Attribute, StunMessage, verify_integrity};
use crate::protocol::turn::attr;

/// Result of a successful authentication.
#[derive(Debug)]
pub struct Authenticated {
    /// Identity used for per-user quotas and allocation ownership.
    pub user_id: String,
    pub key: LongTermKey,
}

pub struct Authenticator {
    issuer: CredentialIssuer,
    nonces: NonceIssuer,
    realm: String,
    /// Accepted password algorithms.
    algos: Vec<HmacAlgo>,
    /// Requests on an existing allocation may use credentials that expired up to this long ago.
    grace_secs: u64,
}

impl Authenticator {
    pub fn new(secret: &str, realm: &str, algos: Vec<HmacAlgo>, grace_secs: u64) -> Self {
        Authenticator {
            issuer: CredentialIssuer::new(secret),
            nonces: NonceIssuer::new(secret),
            realm: realm.to_string(),
            algos,
            grace_secs,
        }
    }

    /// REALM + fresh NONCE attributes for 401 / 438 responses.
    pub fn challenge(&self, now_unix: u64) -> Vec<Attribute> {
        vec![
            Attribute::new(attr::REALM, self.realm.clone()),
            Attribute::new(attr::NONCE, self.nonces.issue(now_unix)),
        ]
    }

    /// Strict verification (used for Allocate): the credentials must not be expired.
    /// `Unauthorized` -> 401, `StaleNonce` -> 438 (both get a fresh challenge).
    pub fn authenticate(
        &self,
        msg: &StunMessage,
        raw: &[u8],
        now_unix: u64,
    ) -> Result<Authenticated, TurnError> {
        self.verify(msg, raw, now_unix, 0)
    }

    /// Verification for requests on an EXISTING allocation: the credentials must belong to its
    /// owner and may have expired up to `grace_secs` ago, so long calls survive a short
    /// credential TTL. Expired credentials can never create a new allocation.
    pub fn authenticate_owner(
        &self,
        msg: &StunMessage,
        raw: &[u8],
        now_unix: u64,
        owner: &str,
    ) -> Result<Authenticated, TurnError> {
        let auth = self.verify(msg, raw, now_unix, self.grace_secs)?;
        if auth.user_id != owner {
            return Err(TurnError::Unauthorized);
        }
        Ok(auth)
    }

    fn verify(
        &self,
        msg: &StunMessage,
        raw: &[u8],
        now_unix: u64,
        grace_secs: u64,
    ) -> Result<Authenticated, TurnError> {
        if msg.attribute(stun::attr::MESSAGE_INTEGRITY).is_none() {
            return Err(TurnError::Unauthorized);
        }
        let username = text(msg, attr::USERNAME)?;
        let realm = text(msg, attr::REALM)?;
        let nonce = text(msg, attr::NONCE)?;

        if !self.nonces.is_valid(nonce, now_unix) {
            return Err(TurnError::StaleNonce);
        }
        if realm != self.realm {
            return Err(TurnError::Unauthorized);
        }
        let (expiry, user_id) = parse_username(username).ok_or(TurnError::Unauthorized)?;
        if expiry.saturating_add(grace_secs) <= now_unix {
            return Err(TurnError::Unauthorized);
        }
        let key = self
            .signing_key(username, raw)
            .ok_or(TurnError::Unauthorized)?;
        Ok(Authenticated {
            user_id: user_id.to_string(),
            key,
        })
    }

    /// The key (one candidate per accepted algorithm) that `raw` was signed with.
    fn signing_key(&self, username: &str, raw: &[u8]) -> Option<LongTermKey> {
        self.algos
            .iter()
            .map(|&algo| {
                let password = self.issuer.password_for(username, algo);
                long_term_key(username, &self.realm, &password)
            })
            .find(|key| verify_integrity(key, raw))
    }
}

fn text(msg: &StunMessage, kind: u16) -> Result<&str, TurnError> {
    msg.attribute(kind)
        .and_then(|a| std::str::from_utf8(&a.value).ok())
        .ok_or(TurnError::Unauthorized)
}

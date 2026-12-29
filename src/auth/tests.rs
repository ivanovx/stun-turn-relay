use super::credentials::long_term_key;
use super::nonce::{LIFETIME_SECS, hex_decode};
use super::*;
use crate::error::TurnError;
use crate::protocol::stun::{Attribute, Class, StunMessage, verify_integrity};
use crate::protocol::turn::{attr, method};
use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;

const REALM: &str = "realm.test";
const SECRET: &str = "unit-test-secret-0123456789";
const OTHER_SECRET: &str = "another-secret-0123456789";
const NOW: u64 = 1_800_000_000;

/// The server, with the given accepted algorithms and grace period.
fn server(algos: &[HmacAlgo], grace_secs: u64) -> Authenticator {
    Authenticator::new(SECRET, REALM, algos.to_vec(), grace_secs)
}

fn auth() -> Authenticator {
    server(&[HmacAlgo::Sha256], 0)
}

/// Client side: a signed Allocate for `username`.
struct Request<'a> {
    username: &'a str,
    secret: &'a str,
    algo: HmacAlgo,
    nonce_time: u64,
}

impl Request<'_> {
    fn sign(&self) -> Bytes {
        let password = CredentialIssuer::new(self.secret).password_for(self.username, self.algo);
        let nonce = NonceIssuer::new(SECRET).issue(self.nonce_time);
        ClientCredentials::new((self.username.to_string(), password), REALM, &nonce).sign_request(
            method::ALLOCATE,
            [1; 12],
            vec![],
        )
    }
}

fn request(username: &str) -> Request<'_> {
    Request {
        username,
        secret: SECRET,
        algo: HmacAlgo::Sha256,
        nonce_time: NOW,
    }
}

fn signed(user_id: &str, expiry: u64) -> Bytes {
    request(&format!("{expiry}:{user_id}")).sign()
}

fn check(server: &Authenticator, raw: &Bytes) -> Result<String, TurnError> {
    let msg = StunMessage::parse(raw).unwrap();
    server.authenticate(&msg, raw, NOW).map(|a| a.user_id)
}

fn check_owner(server: &Authenticator, raw: &Bytes, owner: &str) -> Result<String, TurnError> {
    let msg = StunMessage::parse(raw).unwrap();
    server
        .authenticate_owner(&msg, raw, NOW, owner)
        .map(|a| a.user_id)
}

#[test]
fn nonce_roundtrip_expiry_and_tamper() {
    let nonces = NonceIssuer::new(SECRET);
    let nonce = nonces.issue(NOW);
    assert!(nonces.is_valid(&nonce, NOW));
    assert!(nonces.is_valid(&nonce, NOW + LIFETIME_SECS));
    assert!(!nonces.is_valid(&nonce, NOW + LIFETIME_SECS + 1));
    assert!(!nonces.is_valid(&nonces.issue(NOW + 3600), NOW)); // from the future
    assert!(!nonces.is_valid("garbage", NOW));
    assert!(!nonces.is_valid(&format!("{nonce}x"), NOW));
    assert!(!NonceIssuer::new(OTHER_SECRET).is_valid(&nonce, NOW));
}

#[test]
fn password_matches_published_hmac_vectors() {
    // RFC 2202 (HMAC-SHA1, case 2) and RFC 4231 (HMAC-SHA256, case 2):
    // key "Jefe", data "what do ya want for nothing?".
    let issuer = CredentialIssuer::new("Jefe");
    let expect = |algo, digest: &str| {
        let password = issuer.password_for("what do ya want for nothing?", algo);
        assert_eq!(password, STANDARD.encode(hex_decode(digest).unwrap()));
    };
    expect(HmacAlgo::Sha1, "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79");
    expect(
        HmacAlgo::Sha256,
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
    );
}

#[test]
fn algorithm_parsing() {
    assert_eq!("sha1".parse::<HmacAlgo>(), Ok(HmacAlgo::Sha1));
    assert_eq!(" SHA256 ".parse::<HmacAlgo>(), Ok(HmacAlgo::Sha256));
    assert!("md5".parse::<HmacAlgo>().is_err());
}

#[test]
fn valid_request_authenticates() {
    let raw = signed("alice", NOW + 100);
    assert_eq!(check(&auth(), &raw).unwrap(), "alice");
}

#[test]
fn user_id_may_contain_colons() {
    let raw = signed("user:with:colons", NOW + 100);
    assert_eq!(check(&auth(), &raw).unwrap(), "user:with:colons");
}

#[test]
fn bare_timestamp_username_is_accepted() {
    // coturn: "If you don't have a suitable id, the timestamp alone can be used."
    let username = (NOW + 100).to_string();
    assert_eq!(
        check(&auth(), &request(&username).sign()).unwrap(),
        username
    );
    // Not a number at all -> rejected.
    assert_eq!(
        check(&auth(), &request("alice").sign()),
        Err(TurnError::Unauthorized)
    );
}

#[test]
fn sha1_only_sha256_only_and_migration_mode() {
    let username = format!("{}:alice", NOW + 100);
    let accepts = |algos: &[HmacAlgo], algo| {
        let raw = Request {
            algo,
            ..request(&username)
        }
        .sign();
        match check(&server(algos, 0), &raw) {
            Ok(_) => true,
            Err(error) => {
                assert_eq!(error, TurnError::Unauthorized);
                false
            }
        }
    };
    let (sha1, sha256) = (HmacAlgo::Sha1, HmacAlgo::Sha256);
    assert!(accepts(&[sha1], sha1));
    assert!(!accepts(&[sha1], sha256));
    assert!(accepts(&[sha256], sha256));
    assert!(!accepts(&[sha256], sha1));
    assert!(accepts(&[sha1, sha256], sha1));
    assert!(accepts(&[sha1, sha256], sha256));
}

#[test]
fn expired_credentials_are_rejected() {
    let raw = signed("alice", NOW - 1);
    assert_eq!(check(&auth(), &raw), Err(TurnError::Unauthorized));
}

#[test]
fn existing_session_gets_grace_but_only_for_its_owner() {
    let with_grace = server(&[HmacAlgo::Sha256], 60);
    let expired_10s = signed("alice", NOW - 10);
    let expired_100s = signed("alice", NOW - 100);
    let denied = Err(TurnError::Unauthorized);

    // Strict check (new allocation): expired credentials are refused.
    assert_eq!(check(&with_grace, &expired_10s), denied);
    // Existing allocation owned by alice: accepted within the grace window only.
    assert_eq!(
        check_owner(&with_grace, &expired_10s, "alice").unwrap(),
        "alice"
    );
    assert_eq!(check_owner(&with_grace, &expired_100s, "alice"), denied);
    // Somebody else's allocation: refused even with valid credentials.
    let fresh_bob = signed("bob", NOW + 100);
    assert_eq!(check_owner(&with_grace, &fresh_bob, "alice"), denied);
    // Grace 0 disables the feature.
    assert_eq!(check_owner(&auth(), &expired_10s, "alice"), denied);
}

#[test]
fn stale_nonce_is_438() {
    let raw = Request {
        nonce_time: NOW - 10_000,
        ..request(&format!("{}:alice", NOW + 100))
    }
    .sign();
    assert_eq!(check(&auth(), &raw), Err(TurnError::StaleNonce));
}

#[test]
fn wrong_secret_and_tampering_are_rejected() {
    // Signed with a different secret, but the nonce is valid.
    let forged = Request {
        secret: OTHER_SECRET,
        ..request(&format!("{}:alice", NOW + 100))
    }
    .sign();
    assert_eq!(check(&auth(), &forged), Err(TurnError::Unauthorized));

    // Flip a header byte (transaction id): MESSAGE-INTEGRITY covers it.
    let mut tampered = signed("alice", NOW + 100).to_vec();
    tampered[10] ^= 0xFF;
    assert_eq!(
        check(&auth(), &tampered.into()),
        Err(TurnError::Unauthorized)
    );
}

#[test]
fn missing_integrity_or_fields_is_401() {
    let unsigned = |attributes| {
        StunMessage {
            class: Class::Request,
            method: method::ALLOCATE,
            transaction_id: [1; 12],
            attributes,
        }
        .encode(false)
    };
    let username = Attribute::new(attr::USERNAME, "1800000100:alice");
    for raw in [unsigned(vec![]), unsigned(vec![username])] {
        assert_eq!(check(&auth(), &raw), Err(TurnError::Unauthorized));
    }
}

#[test]
fn integrity_survives_fingerprint() {
    let key = long_term_key("alice", REALM, "password");
    let msg = StunMessage::binding_success([3; 12], "198.51.100.1:1234".parse().unwrap());
    let raw = msg.encode_with_integrity(&key, true);
    StunMessage::parse(&raw).unwrap(); // fingerprint valid
    assert!(verify_integrity(&key, &raw));
    assert!(!verify_integrity(b"wrong-key", &raw));
}

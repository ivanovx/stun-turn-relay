use super::client::{Client, lifetime, text};
use super::server::{nonce, start};
use super::session::{Session, SessionOptions, unsigned};
use crate::auth::HmacAlgo;
use crate::clock::unix_now;
use crate::protocol::stun::Class;
use crate::protocol::turn::{attr, method};
use std::time::Duration;
use tokio::time::sleep;

#[tokio::test]
async fn authentication_failures() {
    let server = start((52200, 52250), &[]).await;
    let client = Client::new(&server).await;
    let alice = |options| Session::with("alice", options);

    // Credentials minted with a different secret -> 401 (+ fresh challenge).
    let forged = alice(SessionOptions {
        secret: "other-secret-0123456789abcdef",
        ..Default::default()
    });
    let response = client.expect_error(forged.allocate(1), 401).await;
    assert!(response.attribute(attr::REALM).is_some());
    assert!(response.attribute(attr::NONCE).is_some());

    let expired = alice(SessionOptions {
        expiry: unix_now() - 10,
        ..Default::default()
    });
    client.expect_error(expired.allocate(2), 401).await;

    // Stale nonce -> 438.
    let stale = alice(SessionOptions {
        nonce: nonce(unix_now() - 10_000),
        ..Default::default()
    });
    client.expect_error(stale.allocate(3), 438).await;

    // Garbage nonce -> 438 with a fresh nonce, and retrying with that one works.
    let garbage = alice(SessionOptions {
        nonce: "garbage".to_string(),
        ..Default::default()
    });
    let response = client.expect_error(garbage.allocate(4), 438).await;
    let retried = alice(SessionOptions {
        nonce: text(&response, attr::NONCE),
        ..Default::default()
    });
    client.expect_success(retried.allocate(5)).await;
}

#[tokio::test]
async fn hmac_algorithm_compatibility() {
    let sha1_only = start((52500, 52550), &[("AUTH_HMAC_ALGO", "sha1")]).await;
    let migration = start((52600, 52650), &[("AUTH_HMAC_ALGO", "sha1,sha256")]).await;
    let session = |user, algo| {
        let options = SessionOptions {
            algo,
            ..Default::default()
        };
        Session::with(user, options)
    };
    // A coturn-style backend signs with HMAC-SHA1.
    let coturn_style = session("alice", HmacAlgo::Sha1).allocate(1);
    let sha256 = session("bob", HmacAlgo::Sha256).allocate(2);

    let new_client = Client::new;
    let (c1, c2) = (new_client(&sha1_only).await, new_client(&sha1_only).await);
    c1.expect_success(coturn_style.clone()).await;
    c2.expect_error(sha256.clone(), 401).await;

    // Migration mode accepts both at the same time.
    let (c3, c4) = (new_client(&migration).await, new_client(&migration).await);
    c3.expect_success(coturn_style).await;
    c4.expect_success(sha256).await;
}

#[tokio::test]
async fn expired_credentials_session_grace_and_ownership() {
    let with_grace = start((52700, 52750), &[("CREDENTIAL_GRACE_SECS", "3600")]).await;
    let no_grace = start((52800, 52850), &[("CREDENTIAL_GRACE_SECS", "0")]).await;
    let lenient = Client::new(&with_grace).await;
    let strict = Client::new(&no_grace).await;

    let options = SessionOptions {
        expiry: unix_now() + 2,
        ..Default::default()
    };
    let alice = Session::with("alice", options);
    lenient.expect_success(alice.allocate(1)).await;
    strict.expect_success(alice.allocate(1)).await;
    sleep(Duration::from_millis(3200)).await; // the credentials are expired now

    // With a grace period the call keeps working...
    let refreshed = lenient.expect_success(alice.refresh(2, 300)).await;
    assert_eq!(lifetime(&refreshed), 300);
    // ...but expired credentials can never create a NEW allocation.
    let newcomer = Client::new(&with_grace).await;
    newcomer.expect_error(alice.allocate(3), 401).await;
    // Another user cannot touch alice's allocation, even with fresh credentials.
    let mallory = Session::valid("mallory");
    lenient.expect_error(mallory.refresh(4, 300), 401).await;
    // Without a grace period the same Refresh is rejected.
    strict.expect_error(alice.refresh(2, 300), 401).await;
}

#[tokio::test]
async fn normal_handshake_is_not_an_auth_failure() {
    let server = start((53500, 53550), &[]).await;
    let client = Client::new(&server).await;
    let first = unsigned(Class::Request, method::ALLOCATE, 1, vec![]);
    client.expect_error(first, 401).await;
    let stale = Session::with(
        "alice",
        SessionOptions {
            nonce: nonce(unix_now() - 10_000),
            ..Default::default()
        },
    );
    client.expect_error(stale.allocate(2), 438).await;
    assert_eq!(server.metrics.auth_challenges.get(), 2);
    assert_eq!(server.metrics.auth_failures.get(), 0);

    let forged = Session::with(
        "alice",
        SessionOptions {
            secret: "other-secret-0123456789abcdef",
            ..Default::default()
        },
    );
    client.expect_error(forged.allocate(3), 401).await;
    assert_eq!(server.metrics.auth_failures.get(), 1);
}

//! Authentication: time-limited HMAC credentials (coturn `use-auth-secret` / TURN REST API
//! scheme) verified through the standard TURN long-term credential mechanism.
//!
//!   username = "<expiry_unix>:<user_id>"      (a bare "<expiry_unix>" is accepted too)
//!   password = base64(HMAC-<algo>(AUTH_SECRET, username))
//!
//! The server derives the password itself, so it needs no user database.

mod algorithm;
mod authenticator;
mod client;
mod credentials;
mod nonce;
#[cfg(test)]
mod tests;

pub use algorithm::HmacAlgo;
pub use authenticator::{Authenticated, Authenticator};
pub use client::ClientCredentials;
pub use credentials::CredentialIssuer;
#[cfg(test)]
pub use nonce::NonceIssuer;

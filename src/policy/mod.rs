//! Peer IP policy: the relay must never be usable to reach internal hosts.
//!
//! On top of the built-in rules the operator can configure (coturn-style):
//!   ALLOWED_PEER_IPS  exceptions that override every deny rule
//!   DENIED_PEER_IPS   extra ranges to refuse
//! Evaluation order: allowed -> built-in rules (unless ALLOW_PRIVATE_PEERS) -> denied.

mod ip_range;
mod special_ranges;
#[cfg(test)]
mod tests;

pub use ip_range::IpRange;

use special_ranges::{embedded_ipv4, forbidden_reason};
use std::net::IpAddr;

/// The complete peer policy used by CreatePermission / ChannelBind.
#[derive(Debug, Clone, Default)]
pub struct PeerPolicy {
    /// DEV ONLY: disables the built-in deny rules.
    pub allow_private: bool,
    pub allowed: Vec<IpRange>,
    pub denied: Vec<IpRange>,
}

impl PeerPolicy {
    /// `Some(reason)` if the peer must be refused.
    pub fn check(&self, ip: IpAddr) -> Option<&'static str> {
        let ip = ip.to_canonical(); // ::ffff:a.b.c.d is plain IPv4
        if self.allowed.iter().any(|r| r.contains(ip)) {
            return None;
        }
        if !self.allow_private
            && let Some(reason) = forbidden_reason(ip)
        {
            return Some(reason);
        }
        let embedded = embedded_ipv4(ip).map(IpAddr::V4);
        let denied = |ip: IpAddr| self.denied.iter().any(|r| r.contains(ip));
        (denied(ip) || embedded.is_some_and(denied)).then_some("denied-by-config")
    }
}

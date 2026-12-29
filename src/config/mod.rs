//! Environment-based configuration.

mod parse;
mod secret;
#[cfg(test)]
mod tests;
mod validate;

pub use secret::Secret;

use crate::auth::HmacAlgo;
use crate::error::ConfigError;
use crate::policy::IpRange;
use parse::Env;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use validate::MAX_UDP_WORKERS;

/// Longest lifetime a client may request for an allocation.
pub const MAX_LIFETIME_SECS: u32 = 600;

#[derive(Debug, Clone)]
pub struct Config {
    pub listen_addr: SocketAddr,
    /// Advertised in XOR-RELAYED-ADDRESS; defaults to the IP of `listen_addr`.
    pub external_ip: Option<IpAddr>,
    pub relay_min_port: u16,
    pub relay_max_port: u16,
    pub max_allocations: usize,
    pub max_allocations_per_user: usize,
    pub allocation_lifetime_secs: u32,
    /// Shared secret for the HMAC time-limited credentials (required).
    pub auth_secret: Secret,
    /// Accepted password algorithms (first = used by `mint-credentials`).
    pub auth_algos: Vec<HmacAlgo>,
    /// How long after expiry the credentials still work for an EXISTING allocation.
    pub credential_grace_secs: u64,
    /// TURN realm advertised in 401/438 challenges.
    pub realm: String,
    /// DEV ONLY: disable the built-in peer deny rules (loopback/private/link-local...).
    pub allow_private_peers: bool,
    /// Exceptions that override every deny rule (like coturn `allowed-peer-ip`).
    pub allowed_peer_ips: Vec<IpRange>,
    /// Extra denied ranges (like coturn `denied-peer-ip`).
    pub denied_peer_ips: Vec<IpRange>,
    /// Payload limit per allocation and direction, in kbit/s (0 = no limit).
    pub max_bitrate_kbps: u32,
    /// Responses per second to unauthenticated requests from one IP (0 = no limit).
    pub unauth_rate_per_ip: u32,
    /// Capacity of each allocation's command queue.
    pub channel_cap: usize,
    /// Maximum number of control requests handled at the same time.
    pub control_pool: usize,
    pub udp_workers: usize,
    pub metrics_addr: Option<SocketAddr>,
    /// Write user ids and IP addresses to the log.
    pub log_identities: bool,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Testable constructor: `get` replaces `std::env::var`.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let env = Env::new(get);
        let cfg = Config {
            listen_addr: env.or("LISTEN_ADDR", (Ipv4Addr::UNSPECIFIED, 3478).into())?,
            external_ip: env.optional("EXTERNAL_IP")?,
            relay_min_port: env.or("RELAY_MIN_PORT", 49152)?,
            relay_max_port: env.or("RELAY_MAX_PORT", 49352)?,
            max_allocations: env.or("MAX_ALLOCATIONS", 2000)?,
            max_allocations_per_user: env.or("MAX_ALLOCATIONS_PER_USER", 16)?,
            allocation_lifetime_secs: env.or("ALLOCATION_LIFETIME_SECS", 300)?,
            auth_secret: Secret::new(env.text("AUTH_SECRET").unwrap_or_default()),
            auth_algos: env.algorithms("AUTH_HMAC_ALGO")?,
            credential_grace_secs: env.or("CREDENTIAL_GRACE_SECS", 3600)?,
            realm: env.text("REALM").unwrap_or_else(|| "relay".to_string()),
            allow_private_peers: env.or("ALLOW_PRIVATE_PEERS", false)?,
            allowed_peer_ips: env.list("ALLOWED_PEER_IPS")?,
            denied_peer_ips: env.list("DENIED_PEER_IPS")?,
            max_bitrate_kbps: env.or("MAX_BITRATE_KBPS", 5000)?,
            unauth_rate_per_ip: env.or("UNAUTH_RATE_PER_IP", 100)?,
            channel_cap: env.or("CHANNEL_CAP", 2048)?,
            control_pool: env.or("CONTROL_POOL", 4096)?,
            udp_workers: env.or("UDP_WORKERS", default_udp_workers())?,
            metrics_addr: env.optional("METRICS_ADDR")?,
            log_identities: env.or("LOG_IDENTITIES", false)?,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Every allocation needs its own relay port, so the port range caps the real capacity.
    pub fn effective_max_allocations(&self) -> usize {
        self.max_allocations
            .min((self.relay_min_port..=self.relay_max_port).len())
    }
}

fn default_udp_workers() -> usize {
    std::thread::available_parallelism().map_or(1, |count| count.get().min(MAX_UDP_WORKERS))
}

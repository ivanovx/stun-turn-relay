//! Limits and cross-field rules.

use super::{Config, MAX_LIFETIME_SECS};
use crate::error::ConfigError;

const MIN_SECRET_LEN: usize = 16;
const MAX_CREDENTIAL_GRACE_SECS: u64 = 86_400;
const MAX_REALM_LEN: usize = 255;
/// Below this the burst allowance could not hold a single full-size packet.
const MIN_BITRATE_KBPS: u32 = 32;
const MAX_BITRATE_KBPS: u32 = 10_000_000;
const MAX_CONTROL_POOL: usize = 16_384;
pub(super) const MAX_UDP_WORKERS: usize = 64;

impl Config {
    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        self.validate_auth()?;
        self.validate_ports()?;
        self.validate_limits()
    }

    fn validate_auth(&self) -> Result<(), ConfigError> {
        ensure(
            self.auth_secret.expose().len() >= MIN_SECRET_LEN,
            "AUTH_SECRET",
            "<redacted>",
            "is required and must be at least 16 characters",
        )?;
        ensure(
            self.credential_grace_secs <= MAX_CREDENTIAL_GRACE_SECS,
            "CREDENTIAL_GRACE_SECS",
            self.credential_grace_secs,
            "must be at most 86400",
        )?;
        ensure(
            self.realm.len() <= MAX_REALM_LEN,
            "REALM",
            &self.realm,
            "must be at most 255 bytes",
        )
    }

    fn validate_ports(&self) -> Result<(), ConfigError> {
        let relay_ports = self.relay_min_port..=self.relay_max_port;
        ensure(
            self.relay_min_port >= 1024,
            "RELAY_MIN_PORT",
            self.relay_min_port,
            "must be >= 1024",
        )?;
        ensure(
            !relay_ports.is_empty(),
            "RELAY_MAX_PORT",
            self.relay_max_port,
            "must be >= RELAY_MIN_PORT",
        )?;
        ensure(
            !relay_ports.contains(&self.listen_addr.port()),
            "LISTEN_ADDR",
            self.listen_addr,
            "port must be outside RELAY_MIN_PORT..=RELAY_MAX_PORT",
        )
    }

    fn validate_limits(&self) -> Result<(), ConfigError> {
        ensure(
            self.max_allocations > 0,
            "MAX_ALLOCATIONS",
            self.max_allocations,
            "must be > 0",
        )?;
        ensure(
            (1..=self.max_allocations).contains(&self.max_allocations_per_user),
            "MAX_ALLOCATIONS_PER_USER",
            self.max_allocations_per_user,
            "must be in 1..=MAX_ALLOCATIONS",
        )?;
        ensure(
            (1..=MAX_LIFETIME_SECS).contains(&self.allocation_lifetime_secs),
            "ALLOCATION_LIFETIME_SECS",
            self.allocation_lifetime_secs,
            "must be in 1..=600",
        )?;
        if let Some(external_ip) = self.external_ip {
            ensure(
                external_ip.is_ipv4() == self.listen_addr.is_ipv4(),
                "EXTERNAL_IP",
                external_ip,
                "must be of the same family (IPv4 or IPv6) as LISTEN_ADDR",
            )?;
        }
        ensure(
            self.max_bitrate_kbps <= MAX_BITRATE_KBPS,
            "MAX_BITRATE_KBPS",
            self.max_bitrate_kbps,
            "must be at most 10000000 (0 = no limit)",
        )?;
        ensure(
            self.max_bitrate_kbps == 0 || self.max_bitrate_kbps >= MIN_BITRATE_KBPS,
            "MAX_BITRATE_KBPS",
            self.max_bitrate_kbps,
            "must be at least 32 (0 = no limit)",
        )?;
        ensure(
            self.channel_cap > 0,
            "CHANNEL_CAP",
            self.channel_cap,
            "must be > 0",
        )?;
        ensure(
            (1..=MAX_CONTROL_POOL).contains(&self.control_pool),
            "CONTROL_POOL",
            self.control_pool,
            "must be in 1..=16384",
        )?;
        ensure(
            (1..=MAX_UDP_WORKERS).contains(&self.udp_workers),
            "UDP_WORKERS",
            self.udp_workers,
            "must be in 1..=64",
        )
    }
}

fn ensure(
    valid: bool,
    key: &'static str,
    value: impl ToString,
    reason: &str,
) -> Result<(), ConfigError> {
    if valid {
        return Ok(());
    }
    Err(ConfigError::new(key, value.to_string(), reason))
}

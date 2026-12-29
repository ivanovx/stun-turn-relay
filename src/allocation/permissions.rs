use crate::error::TurnError;
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;
use tokio::time::Instant;

/// Permission lifetime (RFC 5766 §8).
const LIFETIME: Duration = Duration::from_secs(300);
const MAX_PERMISSIONS: usize = 256;

/// Peer IPs the allocation may exchange traffic with, each with its expiry.
#[derive(Default)]
pub(super) struct Permissions {
    by_ip: HashMap<IpAddr, Instant>,
}

impl Permissions {
    /// Installs or refreshes a permission.
    pub fn grant(&mut self, ip: IpAddr) -> Result<(), TurnError> {
        let now = Instant::now();
        self.by_ip.retain(|_, expires_at| *expires_at > now);
        if self.by_ip.len() >= MAX_PERMISSIONS && !self.by_ip.contains_key(&ip) {
            return Err(TurnError::QuotaExceeded);
        }
        self.by_ip.insert(ip, now + LIFETIME);
        Ok(())
    }

    pub fn allows(&self, ip: IpAddr) -> bool {
        self.by_ip
            .get(&ip)
            .is_some_and(|expires_at| *expires_at > Instant::now())
    }
}

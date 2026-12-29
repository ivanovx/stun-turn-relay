use super::{Rate, TokenBucket};
use std::hash::{BuildHasher, RandomState};
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use tokio::time::Instant;

const BUCKETS: usize = 1 << 16;

/// Rate limit per source address in constant memory. Addresses are hashed (with a random key)
/// onto a fixed set of buckets, so a flood from forged addresses cannot exhaust memory. Two
/// addresses rarely share a bucket, and then they only share its rate.
pub struct SourceLimiter {
    rate: Option<Rate>,
    hasher: RandomState,
    buckets: Box<[Mutex<TokenBucket>]>,
}

impl SourceLimiter {
    /// `None` = no limit.
    pub fn new(rate: Option<Rate>) -> Self {
        let now = Instant::now();
        let buckets = rate.map_or_else(Vec::new, |rate| {
            (0..BUCKETS)
                .map(|_| Mutex::new(TokenBucket::full(rate, now)))
                .collect()
        });
        SourceLimiter {
            rate,
            hasher: RandomState::new(),
            buckets: buckets.into(),
        }
    }

    /// Counts one event from `source`; `false` if it exceeds the limit.
    pub fn allows(&self, source: IpAddr) -> bool {
        self.allows_at(source, Instant::now())
    }

    fn allows_at(&self, source: IpAddr, now: Instant) -> bool {
        let Some(rate) = self.rate else {
            return true;
        };
        let index = self.hasher.hash_one(network(source)) as usize % BUCKETS;
        self.buckets[index]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(rate, 1, now)
    }
}

/// An IPv6 client controls a whole /64, so that counts as one source.
fn network(ip: IpAddr) -> u128 {
    match ip.to_canonical() {
        IpAddr::V4(v4) => u32::from(v4).into(),
        IpAddr::V6(v6) => u128::from(v6) >> 64 << 64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn limits_each_source_separately() {
        let limiter = SourceLimiter::new(Rate::new(2, Duration::from_secs(1)));
        let (a, now) = (ip("198.51.100.1"), Instant::now());
        // Skip the unlikely address that hashes onto the bucket of `a`.
        let bucket = |ip| limiter.hasher.hash_one(network(ip)) as usize % BUCKETS;
        let b = (2..=9)
            .map(|n| IpAddr::from([198, 51, 100, n]))
            .find(|b| bucket(*b) != bucket(a))
            .unwrap();
        assert!(limiter.allows_at(a, now) && limiter.allows_at(a, now));
        assert!(!limiter.allows_at(a, now));
        assert!(limiter.allows_at(b, now));
        assert!(limiter.allows_at(a, now + Duration::from_secs(1)));
    }

    #[test]
    fn ipv6_is_grouped_by_network() {
        assert_eq!(network(ip("2001:db8::1")), network(ip("2001:db8::ffff:1")));
        assert_ne!(network(ip("2001:db8::1")), network(ip("2001:db8:0:1::1")));
        assert_eq!(network(ip("::ffff:192.0.2.1")), network(ip("192.0.2.1")));
    }

    #[test]
    fn no_rate_means_no_limit() {
        let limiter = SourceLimiter::new(None);
        assert!((0..1000).all(|_| limiter.allows(ip("192.0.2.1"))));
    }
}

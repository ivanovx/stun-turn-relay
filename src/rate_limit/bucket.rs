use std::time::Duration;
use tokio::time::Instant;

/// Sustained units per second, plus how much may be spent at once after a quiet period.
#[derive(Debug, Clone, Copy)]
pub struct Rate {
    per_second: f64,
    burst: f64,
}

impl Rate {
    /// `burst` is given as the time in which the sustained rate would earn it.
    /// Zero units per second means "no limit".
    pub fn new(per_second: u32, burst: Duration) -> Option<Self> {
        (per_second > 0).then(|| Rate {
            per_second: per_second.into(),
            burst: f64::from(per_second) * burst.as_secs_f64(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct TokenBucket {
    tokens: f64,
    updated: Instant,
}

impl TokenBucket {
    pub fn full(rate: Rate, now: Instant) -> Self {
        TokenBucket {
            tokens: rate.burst,
            updated: now,
        }
    }

    /// Spends `cost` units, or returns `false` and spends nothing if they are not available.
    pub fn take(&mut self, rate: Rate, cost: usize, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.updated).as_secs_f64();
        self.tokens = (self.tokens + elapsed * rate.per_second).min(rate.burst);
        self.updated = now;
        let cost = cost as f64;
        if self.tokens < cost {
            return false;
        }
        self.tokens -= cost;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_burst_then_sustained_rate() {
        let rate = Rate::new(100, Duration::from_secs(2)).unwrap();
        let start = Instant::now();
        let mut bucket = TokenBucket::full(rate, start);
        assert!(bucket.take(rate, 200, start));
        assert!(!bucket.take(rate, 1, start));

        let later = start + Duration::from_millis(500);
        assert!(!bucket.take(rate, 51, later), "a refusal must cost nothing");
        assert!(bucket.take(rate, 50, later));

        // A long pause never earns more than the burst.
        let much_later = later + Duration::from_secs(3600);
        assert!(!bucket.take(rate, 201, much_later));
        assert!(bucket.take(rate, 200, much_later));
    }

    #[test]
    fn zero_means_unlimited() {
        assert!(Rate::new(0, Duration::from_secs(1)).is_none());
    }
}

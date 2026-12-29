use crate::rate_limit::{Rate, TokenBucket};
use tokio::time::Instant;

/// Traffic allowance of one direction of an allocation.
pub(super) struct Bandwidth {
    limit: Option<(Rate, TokenBucket)>,
}

impl Bandwidth {
    /// `None` = no limit. Units are bytes.
    pub fn new(rate: Option<Rate>) -> Self {
        Bandwidth {
            limit: rate.map(|rate| (rate, TokenBucket::full(rate, Instant::now()))),
        }
    }

    pub fn allows(&mut self, bytes: usize) -> bool {
        match &mut self.limit {
            Some((rate, bucket)) => bucket.take(*rate, bytes, Instant::now()),
            None => true,
        }
    }
}

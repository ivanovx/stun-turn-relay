use std::sync::atomic::{AtomicU64, Ordering};

/// Lock-free number for metrics.
#[derive(Debug, Default)]
pub struct Counter(AtomicU64);

impl Counter {
    pub fn inc(&self) {
        self.add(1);
    }

    pub fn dec(&self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn add(&self, n: usize) {
        self.0.fetch_add(n as u64, Ordering::Relaxed);
    }

    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Default)]
pub struct Metrics {
    pub active_allocations: Counter,
    pub allocations_total: Counter,
    pub relayed_bytes: Counter,
    pub received_packets: Counter,
    pub received_bytes: Counter,
    pub sent_packets: Counter,
    pub sent_bytes: Counter,
    pub channel_data_packets: Counter,
    /// Every dropped packet; the `*_drops` counters below break it down by reason.
    pub dropped_packets: Counter,
    pub queue_full_drops: Counter,
    pub control_pool_drops: Counter,
    pub permission_drops: Counter,
    pub oversize_drops: Counter,
    pub dropped_events: Counter,
    pub auth_failures: Counter,
    pub policy_blocked: Counter,
}

impl Metrics {
    pub fn packet_received(&self, bytes: usize) {
        self.received_packets.inc();
        self.received_bytes.add(bytes);
    }

    pub fn packet_sent(&self, bytes: usize) {
        self.sent_packets.inc();
        self.sent_bytes.add(bytes);
    }

    /// Counts a dropped packet under its specific reason and in the total.
    pub fn packet_dropped(&self, reason: &Counter) {
        reason.inc();
        self.dropped_packets.inc();
    }
}

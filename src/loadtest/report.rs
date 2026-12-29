use super::Params;
use super::traffic::{MIN_PAYLOAD, TrafficStats};

/// Totals over all clients.
#[derive(Default)]
pub struct Report {
    pub clients_ok: u32,
    pub clients_failed: u32,
    pub sent: u64,
    pub rtts_us: Vec<u32>,
    jitter_sum_us: u64,
    jitter_samples: u64,
}

impl Report {
    pub(super) fn add(&mut self, stats: TrafficStats) {
        self.clients_ok += 1;
        self.sent += stats.sent;
        for pair in stats.rtts_us.windows(2) {
            self.jitter_sum_us += u64::from(pair[0].abs_diff(pair[1]));
            self.jitter_samples += 1;
        }
        self.rtts_us.extend(stats.rtts_us);
    }

    pub fn received(&self) -> u64 {
        self.rtts_us.len() as u64
    }

    pub fn print(&self, params: &Params) {
        let payload = params.payload.max(MIN_PAYLOAD);
        let bits_per_client = f64::from(params.pps) * payload as f64 * 8.0;
        let mbits = f64::from(self.clients_ok) * bits_per_client / 1e6;
        let lost = self.sent.saturating_sub(self.received());
        let loss = 100.0 * ratio(lost, self.sent);
        let jitter = ratio(self.jitter_sum_us, self.jitter_samples) / 1000.0;
        let mut rtts = self.rtts_us.clone();
        rtts.sort_unstable();

        println!("target:        {}", params.server);
        println!(
            "clients:       {} ok, {} failed (of {})",
            self.clients_ok, self.clients_failed, params.clients
        );
        println!(
            "load:          {} pps x {payload} B per client for {} s (~{mbits:.1} Mbit/s total, one direction)",
            params.pps, params.seconds
        );
        println!(
            "packets:       sent {}, echoed {}, lost {lost} ({loss:.2}%)",
            self.sent,
            self.received()
        );
        println!(
            "rtt (ms):      p50 {:.2}  p95 {:.2}  p99 {:.2}  max {:.2}",
            percentile_ms(&rtts, 0.50),
            percentile_ms(&rtts, 0.95),
            percentile_ms(&rtts, 0.99),
            percentile_ms(&rtts, 1.0)
        );
        println!("jitter (ms):   {jitter:.3} (mean |RTT[i] - RTT[i-1]|)");
        println!("note: watch the relay's memory with `docker stats` while this runs.");
    }
}

/// 0 when there is nothing to divide by.
fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        return 0.0;
    }
    part as f64 / whole as f64
}

fn percentile_ms(sorted_us: &[u32], quantile: f64) -> f64 {
    let last = sorted_us.len().saturating_sub(1);
    let index = (last as f64 * quantile).round() as usize;
    f64::from(sorted_us.get(index).copied().unwrap_or(0)) / 1000.0
}

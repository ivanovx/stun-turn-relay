//! Telemetry: lock-free counters plus a bounded event channel to the log consumer.

mod event;
mod health;
pub mod http;
mod kernel;
mod metrics;
mod prometheus;

pub use event::TelemetryEvent;
pub use metrics::Metrics;

use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::info;

#[derive(Clone)]
pub struct Telemetry {
    tx: mpsc::Sender<TelemetryEvent>,
    metrics: Arc<Metrics>,
}

impl Telemetry {
    /// Spawns the consumer. It exits (after logging a summary) once every
    /// `Telemetry` clone has been dropped.
    pub fn spawn(capacity: usize, log_identities: bool) -> (Self, JoinHandle<()>) {
        let (tx, rx) = mpsc::channel(capacity);
        let metrics = Arc::new(Metrics::default());
        let task = tokio::spawn(consume(rx, metrics.clone(), log_identities));
        (Telemetry { tx, metrics }, task)
    }

    /// Never blocks: events are dropped (and counted) when the consumer lags behind.
    pub fn emit(&self, event: TelemetryEvent) {
        if self.tx.try_send(event).is_err() {
            self.metrics.dropped_events.inc();
        }
    }

    pub fn metrics(&self) -> &Arc<Metrics> {
        &self.metrics
    }
}

async fn consume(
    mut rx: mpsc::Receiver<TelemetryEvent>,
    metrics: Arc<Metrics>,
    log_identities: bool,
) {
    while let Some(event) = rx.recv().await {
        event.log(log_identities);
    }
    info!(
        active = metrics.active_allocations.get(),
        relayed_bytes = metrics.relayed_bytes.get(),
        dropped_packets = metrics.dropped_packets.get(),
        dropped_events = metrics.dropped_events.get(),
        "telemetry flushed"
    );
}

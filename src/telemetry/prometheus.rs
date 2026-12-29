//! Prometheus text exposition format (version 0.0.4).

use super::kernel;
use super::metrics::{Counter, Metrics};
use std::fmt::Write;

impl Metrics {
    pub fn render_prometheus(&self) -> String {
        let mut out = String::new();
        for (name, kind, help, counter) in self.exported() {
            write_metric(&mut out, name, kind, help, counter.get());
        }
        if let Some(drops) = kernel::receive_drops() {
            write_metric(
                &mut out,
                "relay_kernel_receive_drops_total",
                "counter",
                "Datagrams the kernel dropped because a UDP receive buffer was full (network namespace).",
                drops,
            );
        }
        out
    }

    /// `(name, type, help, value)` of every exported metric.
    fn exported(&self) -> [(&'static str, &'static str, &'static str, &Counter); 21] {
        [
            (
                "relay_active_allocations",
                "gauge",
                "Currently active TURN allocations.",
                &self.active_allocations,
            ),
            (
                "relay_allocations_total",
                "counter",
                "Allocations created since start.",
                &self.allocations_total,
            ),
            (
                "relay_relayed_bytes_total",
                "counter",
                "Payload bytes relayed in both directions.",
                &self.relayed_bytes,
            ),
            (
                "relay_dropped_packets_total",
                "counter",
                "Packets dropped (no permission, full queue, send errors, oversize).",
                &self.dropped_packets,
            ),
            (
                "relay_received_packets_total",
                "counter",
                "UDP datagrams received by the relay socket.",
                &self.received_packets,
            ),
            (
                "relay_received_bytes_total",
                "counter",
                "UDP payload bytes received.",
                &self.received_bytes,
            ),
            (
                "relay_sent_packets_total",
                "counter",
                "UDP datagrams successfully sent.",
                &self.sent_packets,
            ),
            (
                "relay_sent_bytes_total",
                "counter",
                "UDP payload bytes successfully sent.",
                &self.sent_bytes,
            ),
            (
                "relay_channel_data_packets_total",
                "counter",
                "ChannelData datagrams dispatched to allocation actors.",
                &self.channel_data_packets,
            ),
            (
                "relay_queue_full_drops_total",
                "counter",
                "Packets dropped because an allocation queue was full.",
                &self.queue_full_drops,
            ),
            (
                "relay_control_pool_drops_total",
                "counter",
                "Control requests dropped because the control pool was full.",
                &self.control_pool_drops,
            ),
            (
                "relay_permission_drops_total",
                "counter",
                "Packets dropped because the peer permission was missing.",
                &self.permission_drops,
            ),
            (
                "relay_oversize_drops_total",
                "counter",
                "UDP datagrams dropped because they exceeded MAX_DATAGRAM.",
                &self.oversize_drops,
            ),
            (
                "relay_no_allocation_drops_total",
                "counter",
                "Data packets dropped because the client has no allocation.",
                &self.no_allocation_drops,
            ),
            (
                "relay_bandwidth_drops_total",
                "counter",
                "Packets dropped because an allocation exceeded MAX_BITRATE_KBPS.",
                &self.bandwidth_drops,
            ),
            (
                "relay_unauth_rate_drops_total",
                "counter",
                "Unauthenticated requests left unanswered because of UNAUTH_RATE_PER_IP.",
                &self.unauth_rate_drops,
            ),
            (
                "relay_receive_buffer_bytes",
                "gauge",
                "Receive buffer the kernel granted to the main socket.",
                &self.receive_buffer_bytes,
            ),
            (
                "relay_dropped_events_total",
                "counter",
                "Telemetry events dropped because the channel was full.",
                &self.dropped_events,
            ),
            (
                "relay_auth_challenges_total",
                "counter",
                "Requests answered with a challenge as part of the normal handshake (401/438).",
                &self.auth_challenges,
            ),
            (
                "relay_auth_failures_total",
                "counter",
                "Requests with invalid or expired credentials (401).",
                &self.auth_failures,
            ),
            (
                "relay_policy_blocked_total",
                "counter",
                "Peer addresses rejected by the IP policy (403).",
                &self.policy_blocked,
            ),
        ]
    }
}

fn write_metric(out: &mut String, name: &str, kind: &str, help: &str, value: u64) {
    let _ = writeln!(
        out,
        "# HELP {name} {help}\n# TYPE {name} {kind}\n{name} {value}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prometheus_output_contains_all_metrics() {
        let m = Metrics::default();
        m.active_allocations.add(3);
        m.relayed_bytes.add(1234);
        let text = m.render_prometheus();
        assert!(
            text.contains("# TYPE relay_active_allocations gauge\nrelay_active_allocations 3\n")
        );
        assert!(text.contains("relay_relayed_bytes_total 1234\n"));
        for name in [
            "relay_allocations_total",
            "relay_dropped_packets_total",
            "relay_received_packets_total",
            "relay_sent_packets_total",
            "relay_channel_data_packets_total",
            "relay_queue_full_drops_total",
            "relay_control_pool_drops_total",
            "relay_permission_drops_total",
            "relay_oversize_drops_total",
            "relay_dropped_events_total",
            "relay_auth_challenges_total",
            "relay_no_allocation_drops_total",
            "relay_bandwidth_drops_total",
            "relay_unauth_rate_drops_total",
            "relay_receive_buffer_bytes",
            "relay_auth_failures_total",
            "relay_policy_blocked_total",
        ] {
            assert!(text.contains(name), "missing {name}");
        }
    }
}

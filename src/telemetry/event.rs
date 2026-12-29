use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
pub enum TelemetryEvent {
    AllocationOpened {
        id: u64,
        client_addr: SocketAddr,
        relayed_addr: SocketAddr,
        user_id: Arc<str>,
    },
    AllocationClosed {
        id: u64,
        user_id: Arc<str>,
        bytes_relayed: u64,
    },
    PolicyBlocked {
        client_addr: SocketAddr,
        target_ip: IpAddr,
        reason: &'static str,
    },
}

impl TelemetryEvent {
    /// Who talks to whom is personal data, so user ids and IP addresses are left out
    /// unless the operator asked for them (LOG_IDENTITIES).
    pub(super) fn log(&self, with_identities: bool) {
        if with_identities {
            self.log_full();
        } else {
            self.log_anonymous();
        }
    }

    fn log_anonymous(&self) {
        match self {
            Self::AllocationOpened {
                id, relayed_addr, ..
            } => {
                info!(id, relay_port = relayed_addr.port(), "allocation opened");
            }
            Self::AllocationClosed {
                id, bytes_relayed, ..
            } => info!(id, bytes_relayed, "allocation closed"),
            // Routine: ICE clients offer their private addresses. Counted in the metrics.
            Self::PolicyBlocked { reason, .. } => debug!(reason, "policy blocked"),
        }
    }

    fn log_full(&self) {
        match self {
            Self::AllocationOpened {
                id,
                client_addr,
                relayed_addr,
                user_id,
            } => {
                info!(id, %client_addr, %relayed_addr, username = %user_id, "allocation opened");
            }
            Self::AllocationClosed {
                id,
                user_id,
                bytes_relayed,
            } => {
                info!(id, username = %user_id, bytes_relayed, "allocation closed");
            }
            Self::PolicyBlocked {
                client_addr,
                target_ip,
                reason,
            } => {
                warn!(%client_addr, %target_ip, reason, "policy blocked");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Write};
    use std::sync::Mutex;
    use tracing::Level;

    #[derive(Clone, Default)]
    struct Output(Arc<Mutex<Vec<u8>>>);

    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn logged(with_identities: bool) -> String {
        let output = Output::default();
        let writer = output.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(Level::TRACE)
            .with_writer(move || writer.clone())
            .finish();
        let user_id: Arc<str> = "alice".into();
        tracing::subscriber::with_default(subscriber, || {
            for event in [
                TelemetryEvent::AllocationOpened {
                    id: 1,
                    client_addr: "198.51.100.7:4000".parse().unwrap(),
                    relayed_addr: "203.0.113.1:49152".parse().unwrap(),
                    user_id: user_id.clone(),
                },
                TelemetryEvent::AllocationClosed {
                    id: 1,
                    user_id,
                    bytes_relayed: 42,
                },
                TelemetryEvent::PolicyBlocked {
                    client_addr: "198.51.100.7:4000".parse().unwrap(),
                    target_ip: "192.168.7.7".parse().unwrap(),
                    reason: "private",
                },
            ] {
                event.log(with_identities);
            }
        });
        let bytes = output.0.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn identities_are_logged_only_on_request() {
        let identities = ["alice", "198.51.100.7", "192.168.7.7"];
        let anonymous = logged(false);
        assert_eq!(anonymous.lines().count(), 3);
        let full = logged(true);
        for identity in identities {
            assert!(!anonymous.contains(identity), "{identity} leaked");
            assert!(full.contains(identity));
        }
    }
}

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tracing::{info, warn};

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
    pub(super) fn log(self) {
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

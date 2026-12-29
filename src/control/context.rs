use crate::auth::Authenticator;
use crate::config::Config;
use crate::error::TurnError;
use crate::policy::PeerPolicy;
use crate::protocol::turn::AddressFamily;
use crate::rate_limit::{Rate, SourceLimiter};
use crate::registry::RegistryHandle;
use crate::telemetry::{Telemetry, TelemetryEvent};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

/// Many clients may share one address (carrier NAT) and start at the same moment.
const UNAUTH_BURST: Duration = Duration::from_secs(5);

/// Everything the request handlers share.
pub struct ControlContext {
    pub registry: RegistryHandle,
    pub telemetry: Telemetry,
    pub(super) auth: Authenticator,
    pub(super) default_lifetime_secs: u32,
    /// Family of all relayed addresses.
    pub(super) relay_family: AddressFamily,
    peer_policy: PeerPolicy,
    unauthenticated: SourceLimiter,
}

impl ControlContext {
    pub fn new(cfg: &Config, registry: RegistryHandle, telemetry: Telemetry) -> Self {
        ControlContext {
            registry,
            telemetry,
            auth: Authenticator::new(
                cfg.auth_secret.expose(),
                &cfg.realm,
                cfg.auth_algos.clone(),
                cfg.credential_grace_secs,
            ),
            default_lifetime_secs: cfg.allocation_lifetime_secs,
            relay_family: AddressFamily::of(cfg.listen_addr.ip()),
            peer_policy: PeerPolicy {
                allow_private: cfg.allow_private_peers,
                allowed: cfg.allowed_peer_ips.clone(),
                denied: cfg.denied_peer_ips.clone(),
            },
            unauthenticated: SourceLimiter::new(Rate::new(cfg.unauth_rate_per_ip, UNAUTH_BURST)),
        }
    }

    /// Whether an unauthenticated request may be answered. Its source address can be forged,
    /// so unlimited answers would let attackers flood a third party through the relay.
    pub fn may_answer_unauthenticated(&self, src: SocketAddr) -> bool {
        let allowed = self.unauthenticated.allows(src.ip());
        if !allowed {
            let metrics = self.telemetry.metrics();
            metrics.packet_dropped(&metrics.unauth_rate_drops);
        }
        allowed
    }

    /// Refuses peers the policy does not allow (SSRF protection, reported) and peers the
    /// relay socket cannot reach.
    pub(super) fn check_peer(
        &self,
        client_addr: SocketAddr,
        target_ip: IpAddr,
    ) -> Result<(), TurnError> {
        let Some(reason) = self.peer_policy.check(target_ip) else {
            return if AddressFamily::of(target_ip) == self.relay_family {
                Ok(())
            } else {
                Err(TurnError::AddressFamilyMismatch)
            };
        };
        self.telemetry.metrics().policy_blocked.inc();
        self.telemetry.emit(TelemetryEvent::PolicyBlocked {
            client_addr,
            target_ip,
            reason,
        });
        Err(TurnError::ForbiddenPeer)
    }
}

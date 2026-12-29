use crate::auth::Authenticator;
use crate::config::Config;
use crate::error::TurnError;
use crate::policy::PeerPolicy;
use crate::registry::RegistryHandle;
use crate::telemetry::{Telemetry, TelemetryEvent};
use std::net::{IpAddr, SocketAddr};

/// Everything the request handlers share.
pub struct ControlContext {
    pub registry: RegistryHandle,
    pub telemetry: Telemetry,
    pub(super) auth: Authenticator,
    pub(super) default_lifetime_secs: u32,
    peer_policy: PeerPolicy,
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
            peer_policy: PeerPolicy {
                allow_private: cfg.allow_private_peers,
                allowed: cfg.allowed_peer_ips.clone(),
                denied: cfg.denied_peer_ips.clone(),
            },
        }
    }

    /// SSRF protection: refuses peers the policy does not allow and reports the attempt.
    pub(super) fn check_peer(
        &self,
        client_addr: SocketAddr,
        target_ip: IpAddr,
    ) -> Result<(), TurnError> {
        let Some(reason) = self.peer_policy.check(target_ip) else {
            return Ok(());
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

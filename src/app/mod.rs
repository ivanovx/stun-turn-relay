//! Server lifecycle: configuration -> startup -> wait for a signal -> graceful shutdown.

mod server;
mod signal;

use crate::config::Config;
use server::Server;
use std::process::ExitCode;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

pub async fn run() -> ExitCode {
    init_logging();
    let cfg = match Config::from_env() {
        Ok(cfg) => cfg,
        Err(error) => {
            error!("{error}");
            return ExitCode::from(2);
        }
    };
    info!(?cfg, "starting stun-turn-relay");
    log_warnings(&cfg);

    let mut server = match Server::start(&cfg).await {
        Ok(server) => server,
        Err(error) => {
            error!("{error}");
            return ExitCode::FAILURE;
        }
    };
    tokio::select! {
        _ = signal::shutdown_requested() => {
            info!("shutdown signal received");
            server.stop().await
        }
        // Exit instead of limping on, so that the supervisor (Docker) restarts the relay.
        _ = server.failed() => {
            let _ = server.stop().await;
            ExitCode::FAILURE
        }
    }
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

/// Settings that are valid but probably not what a production deployment wants.
fn log_warnings(cfg: &Config) {
    if cfg.external_ip.is_none() && cfg.listen_addr.ip().is_unspecified() {
        warn!(
            "EXTERNAL_IP is not set and LISTEN_ADDR is unspecified: XOR-RELAYED-ADDRESS will be unusable for clients"
        );
    }
    let usable = cfg.effective_max_allocations();
    if usable < cfg.max_allocations {
        warn!(
            max_allocations = cfg.max_allocations,
            relay_ports = usable,
            "the relay port range allows only {usable} concurrent allocations; widen RELAY_MIN_PORT..RELAY_MAX_PORT"
        );
    }
    if cfg.allow_private_peers {
        warn!(
            "ALLOW_PRIVATE_PEERS=true: relaying to loopback/private networks is allowed. Development only!"
        );
    }
}

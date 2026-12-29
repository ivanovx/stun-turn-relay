use crate::auth::NonceIssuer;
use crate::config::Config;
use crate::control::ControlContext;
use crate::registry;
use crate::telemetry::{Metrics, Telemetry};
use crate::transport::Listener;
use crate::udp::bind_udp;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::watch;

pub const SECRET: &str = "test-secret-0123456789abcdef";
pub const REALM: &str = "relay.test";

pub struct TestServer {
    pub addr: SocketAddr,
    pub metrics: Arc<Metrics>,
    _shutdown: watch::Sender<bool>, // must stay alive: dropping it stops the listener
}

/// Starts a full server on loopback. Loopback peers are allowed unless `extra` overrides it.
pub async fn start(relay_ports: (u16, u16), extra: &[(&str, &str)]) -> TestServer {
    let (min_port, max_port) = (relay_ports.0.to_string(), relay_ports.1.to_string());
    let mut env = HashMap::from([
        ("LISTEN_ADDR", "127.0.0.1:0"),
        ("EXTERNAL_IP", "127.0.0.1"),
        ("RELAY_MIN_PORT", &min_port),
        ("RELAY_MAX_PORT", &max_port),
        ("AUTH_SECRET", SECRET),
        ("REALM", REALM),
        ("ALLOW_PRIVATE_PEERS", "true"),
    ]);
    env.extend(extra.iter().copied());
    let cfg = Config::from_lookup(|key| env.get(key).map(|v| v.to_string())).unwrap();

    let socket = Arc::new(bind_udp(cfg.listen_addr).unwrap());
    let addr = socket.local_addr().unwrap();
    let (telemetry, _) = Telemetry::spawn(64, false);
    let (registry, registry_task) = registry::create(&cfg, socket.clone(), telemetry.clone());
    tokio::spawn(registry_task);
    let metrics = telemetry.metrics().clone();
    let ctx = ControlContext::new(&cfg, registry, telemetry);
    let (shutdown, shutdown_rx) = watch::channel(false);
    tokio::spawn(Listener::new(socket, ctx, cfg.control_pool).run(shutdown_rx));
    TestServer {
        addr,
        metrics,
        _shutdown: shutdown,
    }
}

/// A nonce the test servers accept if `issued_at` is recent.
pub fn nonce(issued_at: u64) -> String {
    NonceIssuer::new(SECRET).issue(issued_at)
}

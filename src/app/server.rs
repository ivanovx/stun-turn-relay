//! Wires the components together and owns their tasks.

use crate::config::Config;
use crate::control::ControlContext;
use crate::registry::{self, RegistryHandle};
use crate::telemetry::{self, Telemetry};
use crate::transport::Listener;
use crate::udp::{BUFFER_BYTES, bind_udp, receive_buffer};
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;
use tracing::{error, info, warn};

const TELEMETRY_QUEUE: usize = 1024;

pub struct Server {
    registry: RegistryHandle,
    shutdown: watch::Sender<bool>,
    /// Receive workers and the registry: the relay is useless without any of them.
    critical: JoinSet<()>,
    metrics_task: Option<JoinHandle<()>>,
    telemetry_task: JoinHandle<()>,
}

impl Server {
    pub async fn start(cfg: &Config) -> Result<Self, String> {
        let socket = bind_udp(cfg.listen_addr)
            .map(Arc::new)
            .map_err(|e| format!("failed to bind UDP socket {}: {e}", cfg.listen_addr))?;
        info!(addr = %cfg.listen_addr, "listening (STUN + TURN over UDP)");
        let metrics_listener = match cfg.metrics_addr {
            Some(addr) => Some(bind_metrics(addr).await?),
            None => None,
        };

        let (shutdown, shutdown_rx) = watch::channel(false);
        let (telemetry, telemetry_task) = Telemetry::spawn(TELEMETRY_QUEUE, cfg.log_identities);
        telemetry
            .metrics()
            .receive_buffer_bytes
            .add(check_receive_buffer(&socket));
        let metrics_task = metrics_listener.map(|listener| {
            tokio::spawn(telemetry::http::serve(
                listener,
                cfg.listen_addr,
                telemetry.metrics().clone(),
                shutdown_rx.clone(),
            ))
        });

        let mut critical = JoinSet::new();
        let (registry, registry_task) = registry::create(cfg, socket.clone(), telemetry.clone());
        critical.spawn(registry_task);
        let ctx = ControlContext::new(cfg, registry.clone(), telemetry);
        let listener = Listener::new(socket, ctx, cfg.control_pool);
        for _ in 0..cfg.udp_workers {
            critical.spawn(listener.clone().run(shutdown_rx.clone()));
        }
        info!(workers = cfg.udp_workers, "UDP receive workers started");

        Ok(Server {
            registry,
            shutdown,
            critical,
            metrics_task,
            telemetry_task,
        })
    }

    /// Resolves if a critical task ends although nobody asked for a shutdown.
    pub async fn failed(&mut self) {
        if let Some(Err(error)) = self.critical.join_next().await {
            error!(%error, "critical task failed");
        }
    }

    /// Stops accepting traffic, closes every allocation and flushes telemetry.
    pub async fn stop(mut self) -> ExitCode {
        let _ = self.shutdown.send(true);
        self.registry.shutdown_all().await;
        drop(self.registry);
        let mut exit = ExitCode::SUCCESS;
        while let Some(ended) = self.critical.join_next().await {
            if let Err(error) = ended {
                error!(%error, "critical task failed");
                exit = ExitCode::FAILURE;
            }
        }
        if let Some(task) = self.metrics_task {
            let _ = timeout(Duration::from_secs(1), task).await;
        }
        let _ = timeout(Duration::from_secs(2), self.telemetry_task).await;
        exit
    }
}

/// Warns if the OS capped the buffer: traffic bursts would be lost before the relay sees them.
fn check_receive_buffer(socket: &UdpSocket) -> usize {
    let granted = receive_buffer(socket).unwrap_or(0);
    if granted < BUFFER_BYTES {
        warn!(
            granted,
            wanted = BUFFER_BYTES,
            "the OS limits UDP buffers; on Linux raise net.core.rmem_max and net.core.wmem_max on the host"
        );
    }
    granted
}

async fn bind_metrics(addr: SocketAddr) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("failed to bind metrics listener {addr}: {e}"))?;
    info!(%addr, "metrics endpoint enabled (/metrics, /healthz)");
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn server() -> Server {
        let cfg = Config::from_lookup(|key| {
            let value = match key {
                "AUTH_SECRET" => "test-secret-0123456789",
                "LISTEN_ADDR" => "127.0.0.1:0",
                "UDP_WORKERS" => "2",
                _ => return None,
            };
            Some(value.to_string())
        });
        Server::start(&cfg.unwrap()).await.unwrap()
    }

    #[tokio::test]
    async fn notices_a_dead_critical_task() {
        let mut server = server().await;
        let running = timeout(Duration::from_millis(100), server.failed()).await;
        assert!(running.is_err(), "nothing failed yet");
        server.critical.abort_all();
        timeout(Duration::from_secs(1), server.failed())
            .await
            .expect("the failure must be noticed");
    }

    #[tokio::test]
    async fn stops_cleanly() {
        let stopped = timeout(Duration::from_secs(1), server().await.stop()).await;
        assert_eq!(stopped.unwrap(), ExitCode::SUCCESS);
    }
}

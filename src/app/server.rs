//! Wires the components together and owns their tasks.

use crate::config::Config;
use crate::control::ControlContext;
use crate::registry::{self, RegistryHandle};
use crate::telemetry::{self, Telemetry};
use crate::transport::Listener;
use crate::udp::bind_udp;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tracing::{error, info};

const TELEMETRY_QUEUE: usize = 1024;

pub struct Server {
    registry: RegistryHandle,
    shutdown: watch::Sender<bool>,
    workers: Vec<JoinHandle<()>>,
    registry_task: JoinHandle<()>,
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
        let (telemetry, telemetry_task) = Telemetry::spawn(TELEMETRY_QUEUE);
        let (registry, registry_task) = registry::spawn(cfg, socket.clone(), telemetry.clone());
        let metrics_task = metrics_listener.map(|listener| {
            let metrics = telemetry.metrics().clone();
            tokio::spawn(telemetry::http::serve(
                listener,
                metrics,
                shutdown_rx.clone(),
            ))
        });
        let ctx = ControlContext::new(cfg, registry.clone(), telemetry);
        let listener = Listener::new(socket, ctx, cfg.control_pool);
        let workers = (0..cfg.udp_workers)
            .map(|_| tokio::spawn(listener.clone().run(shutdown_rx.clone())))
            .collect();
        info!(workers = cfg.udp_workers, "UDP receive workers started");

        Ok(Server {
            registry,
            shutdown,
            workers,
            registry_task,
            metrics_task,
            telemetry_task,
        })
    }

    /// Stops accepting traffic, closes every allocation and flushes telemetry.
    pub async fn stop(self) -> ExitCode {
        let _ = self.shutdown.send(true);
        let mut exit = ExitCode::SUCCESS;
        for worker in self.workers {
            if let Err(error) = worker.await {
                error!(%error, "transport worker failed");
                exit = ExitCode::FAILURE;
            }
        }
        self.registry.shutdown_all().await;
        drop(self.registry);
        let _ = self.registry_task.await;
        if let Some(task) = self.metrics_task {
            let _ = timeout(Duration::from_secs(1), task).await;
        }
        let _ = timeout(Duration::from_secs(2), self.telemetry_task).await;
        exit
    }
}

async fn bind_metrics(addr: SocketAddr) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("failed to bind metrics listener {addr}: {e}"))?;
    info!(%addr, "metrics endpoint enabled (/metrics, /healthz)");
    Ok(listener)
}

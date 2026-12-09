use crate::transport::control::ControlCtx;
use crate::transport::socket::bind_udp;
use crate::transport::udp::Transport;
use crate::{config, registry, telemetry};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

pub async fn run() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = match config::Config::from_env() {
        Ok(cfg) => cfg,
        Err(error) => {
            error!("{error}");
            return ExitCode::from(2);
        }
    };
    log_startup_warnings(&cfg);

    let sockets = match bind_udp_sockets(&cfg) {
        Ok(sockets) => sockets,
        Err(error) => {
            error!(addr = %cfg.listen_addr, error = %error, "failed to bind UDP socket");
            return ExitCode::FAILURE;
        }
    };
    let socket = sockets[0].clone();
    info!(addr = %cfg.listen_addr, "listening (STUN + TURN over UDP)");

    let metrics_listener = match bind_metrics(&cfg).await {
        Ok(listener) => listener,
        Err(error) => {
            error!(error = %error, "failed to bind metrics listener");
            return ExitCode::FAILURE;
        }
    };

    let (telemetry, telemetry_task) = telemetry::Telemetry::spawn(1024);
    let (registry, registry_task) = registry::spawn(&cfg, socket.clone(), telemetry.clone());
    let ctx = Arc::new(ControlCtx::new(
        &cfg,
        socket,
        registry.clone(),
        telemetry.clone(),
    ));
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let metrics_task = metrics_listener.map(|listener| {
        tokio::spawn(telemetry::http::serve(
            listener,
            telemetry.metrics(),
            shutdown_rx.clone(),
        ))
    });
    let mut server_tasks = Vec::with_capacity(cfg.udp_workers);
    for (worker, socket) in sockets.iter().enumerate() {
        let transport = Transport::new(ctx.clone(), socket.clone());
        server_tasks.push(tokio::spawn(transport.run(shutdown_rx.clone())));
        info!(
            worker = worker + 1,
            workers = cfg.udp_workers,
            "UDP receive worker started"
        );
    }

    fn bind_udp_sockets(cfg: &config::Config) -> Result<Vec<Arc<UdpSocket>>, std::io::Error> {
        let socket = Arc::new(bind_udp(cfg.listen_addr, false)?);
        Ok((0..cfg.udp_workers).map(|_| socket.clone()).collect())
    }

    shutdown_signal().await;
    info!("shutdown signal received");
    let _ = shutdown_tx.send(true);
    let exit = await_servers(server_tasks).await;

    registry.shutdown_all().await;
    drop(registry);
    drop(telemetry);
    let _ = registry_task.await;
    if let Some(task) = metrics_task {
        let _ = tokio::time::timeout(Duration::from_secs(1), task).await;
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), telemetry_task).await;
    exit
}

fn log_startup_warnings(cfg: &config::Config) {
    info!(?cfg, "starting stun-turn-relay");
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

async fn bind_metrics(cfg: &config::Config) -> Result<Option<TcpListener>, std::io::Error> {
    let Some(addr) = cfg.metrics_addr else {
        return Ok(None);
    };
    match TcpListener::bind(addr).await {
        Ok(listener) => {
            info!(%addr, "metrics endpoint enabled (/metrics, /healthz)");
            Ok(Some(listener))
        }
        Err(error) => Err(error),
    }
}

async fn await_servers(tasks: Vec<tokio::task::JoinHandle<std::io::Result<()>>>) -> ExitCode {
    let mut exit = ExitCode::SUCCESS;
    for task in tasks {
        match task.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                error!(error = %error, "transport worker error");
                exit = ExitCode::FAILURE;
            }
            Err(error) => {
                error!(error = %error, "transport worker task panicked");
                exit = ExitCode::FAILURE;
            }
        }
    }
    exit
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

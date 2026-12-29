//! The registry task: owns all bookkeeping, so admission decisions are never racy.

use super::port_pool::PortPool;
use super::quotas::Quotas;
use super::record::Record;
use super::{AllocateRequest, AllocationInfo, Command, Routes};
use crate::allocation::{self, AllocationClosed, AllocationId, AllocationParams};
use crate::config::{Config, MAX_LIFETIME_SECS};
use crate::error::TurnError;
use crate::rate_limit::Rate;
use crate::telemetry::{Telemetry, TelemetryEvent};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};
use tracing::debug;

const CLOSED_QUEUE: usize = 1024;
const BYTES_PER_KBIT: u32 = 1000 / 8;
/// Room for video key frames, which are far above the average bitrate.
const BANDWIDTH_BURST: Duration = Duration::from_secs(1);

pub(super) struct RegistryActor {
    advertised_ip: IpAddr,
    default_lifetime_secs: u32,
    queue_capacity: usize,
    bandwidth: Option<Rate>,
    main_socket: Arc<UdpSocket>,
    telemetry: Telemetry,
    routes: Routes,
    ports: PortPool,
    quotas: Quotas,
    allocations: HashMap<AllocationId, Record>,
    next_id: u64,
    closed_tx: mpsc::Sender<AllocationClosed>,
    closed_rx: mpsc::Receiver<AllocationClosed>,
}

impl RegistryActor {
    pub fn new(
        cfg: &Config,
        main_socket: Arc<UdpSocket>,
        telemetry: Telemetry,
        routes: Routes,
    ) -> Self {
        let bind_ip = cfg.listen_addr.ip();
        let (closed_tx, closed_rx) = mpsc::channel(CLOSED_QUEUE);
        RegistryActor {
            advertised_ip: cfg.external_ip.unwrap_or(bind_ip),
            default_lifetime_secs: cfg.allocation_lifetime_secs,
            queue_capacity: cfg.channel_cap,
            bandwidth: Rate::new(cfg.max_bitrate_kbps * BYTES_PER_KBIT, BANDWIDTH_BURST),
            main_socket,
            telemetry,
            routes,
            ports: PortPool::new(bind_ip, cfg.relay_min_port..=cfg.relay_max_port),
            quotas: Quotas::new(cfg.max_allocations, cfg.max_allocations_per_user),
            allocations: HashMap::new(),
            next_id: 1,
            closed_tx,
            closed_rx,
        }
    }

    pub async fn run(mut self, mut commands: mpsc::Receiver<Command>) {
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(Command::Allocate { request, reply }) => {
                        let _ = reply.send(self.allocate(request));
                    }
                    Some(Command::ShutdownAll { reply }) => {
                        self.shutdown_all().await;
                        let _ = reply.send(());
                        break;
                    }
                    None => {
                        self.shutdown_all().await;
                        break;
                    }
                },
                Some(closed) = self.closed_rx.recv() => self.on_closed(closed),
            }
        }
    }

    fn allocate(&mut self, request: AllocateRequest) -> Result<AllocationInfo, TurnError> {
        if let Some(existing) = self.existing(request.client_addr) {
            return existing.replay(&request);
        }
        self.quotas.check(&request.user_id)?;
        let (relayed, port) = self.ports.bind().ok_or(TurnError::InsufficientCapacity)?;
        Ok(self.open(request, relayed, port))
    }

    fn existing(&self, client_addr: SocketAddr) -> Option<&Record> {
        let id = self.routes.get(&client_addr)?.id;
        self.allocations.get(&id)
    }

    /// Starts an admitted allocation and records it everywhere.
    fn open(&mut self, request: AllocateRequest, relayed: UdpSocket, port: u16) -> AllocationInfo {
        let id = AllocationId(self.next_id);
        self.next_id += 1;
        let client_addr = request.client_addr;
        let user_id: Arc<str> = request.user_id.into();
        let relayed_addr = SocketAddr::new(self.advertised_ip, port);
        let lifetime_secs = match request.lifetime_secs {
            0 => self.default_lifetime_secs,
            requested => requested.min(MAX_LIFETIME_SECS),
        };

        let handle = allocation::spawn(AllocationParams {
            id,
            user_id: user_id.clone(),
            client_addr,
            relayed,
            main_socket: self.main_socket.clone(),
            lifetime_secs,
            queue_capacity: self.queue_capacity,
            bandwidth: self.bandwidth,
            closed: self.closed_tx.clone(),
            metrics: self.telemetry.metrics().clone(),
        });
        self.routes.insert(client_addr, handle.clone());
        self.quotas.opened(user_id.clone());
        self.allocations.insert(
            id,
            Record {
                handle,
                client_addr,
                relayed_addr,
                transaction_id: request.transaction_id,
                expires_at: Instant::now() + Duration::from_secs(lifetime_secs.into()),
            },
        );

        self.telemetry.metrics().active_allocations.inc();
        self.telemetry.metrics().allocations_total.inc();
        self.telemetry.emit(TelemetryEvent::AllocationOpened {
            id: id.0,
            client_addr,
            relayed_addr,
            user_id,
        });
        AllocationInfo {
            relayed_addr,
            lifetime_secs,
        }
    }

    /// Undoes everything `open` recorded.
    fn on_closed(&mut self, closed: AllocationClosed) {
        let AllocationClosed { id, bytes_relayed } = closed;
        let Some(record) = self.allocations.remove(&id) else {
            return;
        };
        self.routes.remove(&record.client_addr);
        self.ports.release(record.relayed_addr.port());
        self.quotas.closed(&record.handle.user_id);

        self.telemetry.metrics().active_allocations.dec();
        self.telemetry.emit(TelemetryEvent::AllocationClosed {
            id: id.0,
            user_id: record.handle.user_id,
            bytes_relayed,
        });
    }

    /// Tells every allocation to stop and waits (bounded) until they report back.
    async fn shutdown_all(&mut self) {
        debug!(count = self.allocations.len(), "shutting down allocations");
        for record in self.allocations.values() {
            let _ = timeout(Duration::from_secs(1), record.handle.shutdown()).await;
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while !self.allocations.is_empty() {
            match timeout_at(deadline, self.closed_rx.recv()).await {
                Ok(Some(closed)) => self.on_closed(closed),
                _ => break,
            }
        }
    }
}

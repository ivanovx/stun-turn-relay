//! Registry of live allocations. A single task handles admission (quotas, relay ports) and
//! cleanup; the data path only reads the shared routing table and never waits for that task.

mod actor;
mod port_pool;
mod quotas;
mod record;

use crate::allocation::AllocationHandle;
use crate::config::Config;
use crate::error::TurnError;
use crate::protocol::stun::TransactionId;
use crate::telemetry::Telemetry;
use actor::RegistryActor;
use dashmap::DashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};

const COMMAND_QUEUE: usize = 256;

/// Client address -> allocation.
type Routes = Arc<DashMap<SocketAddr, AllocationHandle>>;

#[derive(Debug, Clone)]
pub struct AllocateRequest {
    pub client_addr: SocketAddr,
    pub user_id: String,
    /// Identifies retransmissions of the same request.
    pub transaction_id: TransactionId,
    /// 0 = use the configured default.
    pub lifetime_secs: u32,
}

#[derive(Debug, Clone)]
pub struct AllocationInfo {
    pub relayed_addr: SocketAddr,
    pub lifetime_secs: u32,
}

enum Command {
    Allocate {
        request: AllocateRequest,
        reply: oneshot::Sender<Result<AllocationInfo, TurnError>>,
    },
    ShutdownAll {
        reply: oneshot::Sender<()>,
    },
}

/// Cheap, cloneable front-end to the registry.
#[derive(Clone)]
pub struct RegistryHandle {
    tx: mpsc::Sender<Command>,
    routes: Routes,
}

impl RegistryHandle {
    pub fn lookup(&self, client_addr: SocketAddr) -> Option<AllocationHandle> {
        self.routes.get(&client_addr).map(|r| r.value().clone())
    }

    pub async fn allocate(&self, request: AllocateRequest) -> Result<AllocationInfo, TurnError> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Command::Allocate { request, reply })
            .await
            .map_err(|_| TurnError::InternalError)?;
        answer.await.map_err(|_| TurnError::InternalError)?
    }

    /// Stops every allocation and the registry itself; resolves once they are closed.
    pub async fn shutdown_all(&self) {
        let (reply, done) = oneshot::channel();
        if self.tx.send(Command::ShutdownAll { reply }).await.is_ok() {
            let _ = done.await;
        }
    }
}

/// Returns the handle and the registry task, which the caller has to run.
pub fn create(
    cfg: &Config,
    main_socket: Arc<UdpSocket>,
    telemetry: Telemetry,
) -> (RegistryHandle, impl Future<Output = ()> + Send + 'static) {
    let routes = Routes::default();
    let (tx, commands) = mpsc::channel(COMMAND_QUEUE);
    let actor = RegistryActor::new(cfg, main_socket, telemetry, routes.clone());
    (RegistryHandle { tx, routes }, actor.run(commands))
}

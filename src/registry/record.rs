use super::{AllocateRequest, AllocationInfo};
use crate::allocation::AllocationHandle;
use crate::error::TurnError;
use crate::protocol::stun::TransactionId;
use std::net::SocketAddr;
use tokio::time::Instant;

/// What the registry remembers about a live allocation.
pub(super) struct Record {
    pub handle: AllocationHandle,
    pub client_addr: SocketAddr,
    pub relayed_addr: SocketAddr,
    /// Transaction that created the allocation.
    pub transaction_id: TransactionId,
    /// Expiry granted by Allocate (later Refreshes are not tracked here).
    pub expires_at: Instant,
}

impl Record {
    /// Answers an Allocate for a 5-tuple that already has an allocation. A repetition of the
    /// original request is a retransmission after a lost response and gets the same answer;
    /// anything else is a 437 (RFC 8656 §7.2).
    pub fn replay(&self, request: &AllocateRequest) -> Result<AllocationInfo, TurnError> {
        let same_request = self.transaction_id == request.transaction_id
            && *self.handle.user_id == *request.user_id;
        if !same_request {
            return Err(TurnError::AllocationMismatch);
        }
        let remaining = self.expires_at.saturating_duration_since(Instant::now());
        Ok(AllocationInfo {
            relayed_addr: self.relayed_addr,
            // Rounded up; never 0, which would mean "deleted".
            lifetime_secs: (remaining.as_secs_f32().ceil() as u32).max(1),
        })
    }
}

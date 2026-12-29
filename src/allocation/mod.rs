//! TURN allocations: one tokio task per allocation owns the relayed socket and all its
//! state, so no mutexes are needed. Everybody else talks to it through `AllocationHandle`.

mod actor;
mod bandwidth;
mod channels;
mod handle;
mod permissions;

pub use actor::{AllocationClosed, AllocationParams, spawn};
pub use handle::AllocationHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AllocationId(pub u64);

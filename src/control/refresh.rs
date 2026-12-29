use super::{ControlContext, HandlerResult, requested_lifetime};
use crate::allocation::AllocationHandle;
use crate::error::TurnError;
use crate::protocol::stun::{Attribute, StunMessage};
use crate::protocol::turn::{self, AddressFamily, attr};

pub(super) async fn handle(
    ctx: &ControlContext,
    msg: &StunMessage,
    allocation: &AllocationHandle,
) -> HandlerResult {
    if AddressFamily::requested(msg)?.is_some_and(|family| family != ctx.relay_family) {
        return Err(TurnError::AddressFamilyMismatch);
    }
    let granted = allocation.refresh(requested_lifetime(ctx, msg)?).await?;
    Ok(vec![Attribute::new(
        attr::LIFETIME,
        turn::encode_lifetime(granted),
    )])
}

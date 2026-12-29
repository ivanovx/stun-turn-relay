use super::{ControlContext, HandlerResult, requested_lifetime};
use crate::allocation::AllocationHandle;
use crate::protocol::stun::{Attribute, StunMessage};
use crate::protocol::turn::{self, attr};

pub(super) async fn handle(
    ctx: &ControlContext,
    msg: &StunMessage,
    allocation: &AllocationHandle,
) -> HandlerResult {
    let granted = allocation.refresh(requested_lifetime(ctx, msg)?).await?;
    Ok(vec![Attribute::new(
        attr::LIFETIME,
        turn::encode_lifetime(granted),
    )])
}

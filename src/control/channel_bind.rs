use super::{ControlContext, HandlerResult, peer_address};
use crate::allocation::AllocationHandle;
use crate::error::TurnError;
use crate::protocol::stun::StunMessage;
use crate::protocol::turn::{self, attr};
use std::net::SocketAddr;

pub(super) async fn handle(
    ctx: &ControlContext,
    msg: &StunMessage,
    src: SocketAddr,
    allocation: &AllocationHandle,
) -> HandlerResult {
    let required = |kind| msg.attribute(kind).ok_or(TurnError::BadRequest);

    let channel = turn::decode_channel_number(&required(attr::CHANNEL_NUMBER)?.value)
        .map_err(|_| TurnError::BadRequest)?;
    let peer = peer_address(msg, required(attr::XOR_PEER_ADDRESS)?)?;
    if peer.port() == 0 {
        return Err(TurnError::BadRequest);
    }
    ctx.check_peer(src, peer.ip())?;

    allocation.bind_channel(channel, peer).await?;
    Ok(vec![])
}

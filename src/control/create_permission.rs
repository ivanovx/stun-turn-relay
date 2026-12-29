use super::{ControlContext, HandlerResult, peer_address};
use crate::allocation::AllocationHandle;
use crate::error::TurnError;
use crate::protocol::stun::StunMessage;
use crate::protocol::turn::attr;
use std::net::{IpAddr, SocketAddr};

pub(super) async fn handle(
    ctx: &ControlContext,
    msg: &StunMessage,
    src: SocketAddr,
    allocation: &AllocationHandle,
) -> HandlerResult {
    let peers = msg
        .attributes
        .iter()
        .filter(|a| a.kind == attr::XOR_PEER_ADDRESS)
        .map(|a| peer_address(msg, a).map(|peer| peer.ip()))
        .collect::<Result<Vec<IpAddr>, _>>()?;
    if peers.is_empty() {
        return Err(TurnError::BadRequest);
    }

    // All or nothing: check every peer before installing any permission.
    for peer in &peers {
        ctx.check_peer(src, *peer)?;
    }
    for peer in peers {
        allocation.create_permission(peer).await?;
    }
    Ok(vec![])
}

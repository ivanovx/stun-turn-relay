use super::{ControlContext, HandlerResult, requested_lifetime};
use crate::auth::Authenticated;
use crate::error::TurnError;
use crate::protocol::stun::{self, Attribute, StunMessage, encode_xor_address};
use crate::protocol::turn::{self, AddressFamily, attr};
use crate::registry::AllocateRequest;
use std::net::SocketAddr;

pub(super) async fn handle(
    ctx: &ControlContext,
    msg: &StunMessage,
    src: SocketAddr,
    auth: &Authenticated,
) -> HandlerResult {
    let transport = msg
        .attribute(attr::REQUESTED_TRANSPORT)
        .ok_or(TurnError::BadRequest)?;
    if transport.value.first() != Some(&turn::TRANSPORT_UDP) {
        return Err(TurnError::BadRequest);
    }

    // Without the attribute the client takes what the relay has.
    if AddressFamily::requested(msg)?.is_some_and(|family| family != ctx.relay_family) {
        return Err(TurnError::UnsupportedAddressFamily);
    }

    let allocation = ctx
        .registry
        .allocate(AllocateRequest {
            client_addr: src,
            user_id: auth.user_id.clone(),
            transaction_id: msg.transaction_id,
            lifetime_secs: requested_lifetime(ctx, msg)?,
        })
        .await?;

    Ok(vec![
        Attribute::new(
            attr::XOR_RELAYED_ADDRESS,
            encode_xor_address(allocation.relayed_addr, &msg.transaction_id),
        ),
        Attribute::new(
            attr::LIFETIME,
            turn::encode_lifetime(allocation.lifetime_secs),
        ),
        Attribute::new(
            stun::attr::XOR_MAPPED_ADDRESS,
            encode_xor_address(src, &msg.transaction_id),
        ),
    ])
}

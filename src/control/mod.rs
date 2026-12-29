//! TURN control plane: authenticates requests and dispatches them to one handler per method.

mod allocate;
mod channel_bind;
mod context;
mod create_permission;
mod refresh;

pub use context::ControlContext;

use crate::allocation::AllocationHandle;
use crate::auth::Authenticated;
use crate::clock::unix_now;
use crate::error::TurnError;
use crate::protocol::stun::{self, Attribute, Class, StunMessage, decode_xor_address};
use crate::protocol::turn::{self, attr, method};
use bytes::Bytes;
use std::net::SocketAddr;
use tracing::debug;

/// Attributes of the success response, or the error to report.
type HandlerResult = Result<Vec<Attribute>, TurnError>;

/// Handles one request end to end and returns the response datagram, if there is one to send.
pub async fn handle_request(
    ctx: &ControlContext,
    msg: &StunMessage,
    raw: &[u8],
    src: SocketAddr,
) -> Option<Bytes> {
    let allocation = ctx.registry.lookup(src);
    let auth = match authenticate(ctx, msg, raw, allocation.as_ref()) {
        Ok(auth) => auth,
        Err(error) => return challenge(ctx, msg, src, error),
    };

    let unknown = turn::unknown_attributes(msg);
    if !unknown.is_empty() {
        debug!(%src, method = msg.method, ?unknown, "unknown attributes");
        return Some(turn::unknown_attributes_response(msg, &unknown));
    }

    let response = match dispatch(ctx, msg, src, &auth, allocation).await {
        Ok(attributes) => StunMessage {
            class: Class::SuccessResponse,
            method: msg.method,
            transaction_id: msg.transaction_id,
            attributes,
        }
        .encode_with_integrity(&auth.key, true),
        Err(error) => {
            debug!(%src, method = msg.method, %error, "TURN request rejected");
            turn::error_response(msg.method, msg.transaction_id, error)
        }
    };
    Some(response)
}

/// Allocate always needs unexpired credentials. Requests on an existing allocation are
/// checked against its owner and may use recently expired ones (long calls).
fn authenticate(
    ctx: &ControlContext,
    msg: &StunMessage,
    raw: &[u8],
    allocation: Option<&AllocationHandle>,
) -> Result<Authenticated, TurnError> {
    let now = unix_now();
    match allocation {
        Some(a) if msg.method != method::ALLOCATE => {
            ctx.auth.authenticate_owner(msg, raw, now, &a.user_id)
        }
        _ => ctx.auth.authenticate(msg, raw, now),
    }
}

/// 401 / 438 with a fresh REALM + NONCE, unless the source asks too often.
fn challenge(
    ctx: &ControlContext,
    msg: &StunMessage,
    src: SocketAddr,
    error: TurnError,
) -> Option<Bytes> {
    debug!(%src, method = msg.method, %error, "authentication failed");
    let metrics = ctx.telemetry.metrics();
    // Every client starts without a nonce, and nonces expire during long calls.
    let handshake =
        error == TurnError::StaleNonce || msg.attribute(stun::attr::MESSAGE_INTEGRITY).is_none();
    if handshake {
        metrics.auth_challenges.inc();
    } else {
        metrics.auth_failures.inc();
    }
    if !ctx.may_answer_unauthenticated(src) {
        return None;
    }
    let extra = ctx.auth.challenge(unix_now());
    Some(turn::error_response_with(
        msg.method,
        msg.transaction_id,
        error,
        extra,
    ))
}

async fn dispatch(
    ctx: &ControlContext,
    msg: &StunMessage,
    src: SocketAddr,
    auth: &Authenticated,
    allocation: Option<AllocationHandle>,
) -> HandlerResult {
    if msg.method == method::ALLOCATE {
        return allocate::handle(ctx, msg, src, auth).await;
    }
    let allocation = allocation.ok_or(TurnError::AllocationMismatch)?;
    match msg.method {
        method::REFRESH => refresh::handle(ctx, msg, &allocation).await,
        method::CREATE_PERMISSION => create_permission::handle(ctx, msg, src, &allocation).await,
        method::CHANNEL_BIND => channel_bind::handle(ctx, msg, src, &allocation).await,
        _ => Err(TurnError::BadRequest),
    }
}

/// LIFETIME of the request, or the configured default.
fn requested_lifetime(ctx: &ControlContext, msg: &StunMessage) -> Result<u32, TurnError> {
    match msg.attribute(attr::LIFETIME) {
        Some(a) => turn::decode_lifetime(&a.value).map_err(|_| TurnError::BadRequest),
        None => Ok(ctx.default_lifetime_secs),
    }
}

fn peer_address(msg: &StunMessage, attribute: &Attribute) -> Result<SocketAddr, TurnError> {
    decode_xor_address(&attribute.value, &msg.transaction_id).map_err(|_| TurnError::BadRequest)
}

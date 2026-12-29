//! `TurnError` -> STUN/TURN error responses.

use super::attr;
use crate::error::TurnError;
use crate::protocol::stun::{Attribute, Class, StunMessage, TransactionId};
use bytes::{BufMut, Bytes, BytesMut};

pub fn error_response(method: u16, transaction_id: TransactionId, error: TurnError) -> Bytes {
    error_response_with(method, transaction_id, error, Vec::new())
}

/// Error response with extra attributes (e.g. REALM + NONCE for 401 / 438).
pub fn error_response_with(
    method: u16,
    transaction_id: TransactionId,
    error: TurnError,
    extra: Vec<Attribute>,
) -> Bytes {
    let (code, reason) = code_and_reason(error);
    let mut attributes = vec![Attribute::new(
        attr::ERROR_CODE,
        encode_error_code(code, reason),
    )];
    attributes.extend(extra);
    StunMessage {
        class: Class::ErrorResponse,
        method,
        transaction_id,
        attributes,
    }
    .encode(true)
}

fn code_and_reason(error: TurnError) -> (u16, &'static str) {
    match error {
        TurnError::BadRequest => (400, "Bad Request"),
        TurnError::Unauthorized => (401, "Unauthorized"),
        TurnError::ForbiddenPeer => (403, "Forbidden"),
        TurnError::UnknownAttribute => (420, "Unknown Attribute"),
        TurnError::AllocationMismatch => (437, "Allocation Mismatch"),
        TurnError::StaleNonce => (438, "Stale Nonce"),
        TurnError::UnsupportedAddressFamily => (440, "Address Family not Supported"),
        TurnError::AddressFamilyMismatch => (443, "Peer Address Family Mismatch"),
        TurnError::QuotaExceeded => (486, "Allocation Quota Reached"),
        TurnError::InternalError => (500, "Server Error"),
        TurnError::InsufficientCapacity => (508, "Insufficient Capacity"),
    }
}

/// 21 reserved bits, 3 bits of hundreds, 8 bits of the remainder, reason phrase.
pub(super) fn encode_error_code(code: u16, reason: &str) -> Bytes {
    let mut b = BytesMut::with_capacity(4 + reason.len());
    b.put_u16(0);
    b.put_u8((code / 100) as u8);
    b.put_u8((code % 100) as u8);
    b.put_slice(reason.as_bytes());
    b.freeze()
}

#[cfg(test)]
pub fn decode_error_code(value: &[u8]) -> Option<u16> {
    let [_, _, hundreds, rest, ..] = value else {
        return None;
    };
    Some(u16::from(hundreds & 0x07) * 100 + u16::from(*rest))
}

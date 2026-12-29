//! Attributes this server does not understand (RFC 8489 §6.3).

use super::attr;
use super::errors::error_response_with;
use crate::error::TurnError;
use crate::protocol::stun::{self, Attribute, StunMessage};
use bytes::{BufMut, Bytes, BytesMut};

/// Types from here on may be ignored by a receiver that does not know them.
const FIRST_OPTIONAL: u16 = 0x8000;

/// Attributes the sender requires us to understand, but we do not. EVEN-PORT, DONT-FRAGMENT
/// and RESERVATION-TOKEN are among them: RFC 8656 has servers without these features treat
/// them as unknown.
pub fn unknown_attributes(msg: &StunMessage) -> Vec<u16> {
    msg.attributes
        .iter()
        .map(|a| a.kind)
        .filter(|kind| *kind < FIRST_OPTIONAL && !is_known(*kind))
        .collect()
}

/// 420 that lists the attributes the client has to leave out.
pub fn unknown_attributes_response(msg: &StunMessage, unknown: &[u16]) -> Bytes {
    let mut list = BytesMut::with_capacity(unknown.len() * 2);
    for kind in unknown {
        list.put_u16(*kind);
    }
    error_response_with(
        msg.method,
        msg.transaction_id,
        TurnError::UnknownAttribute,
        vec![Attribute::new(attr::UNKNOWN_ATTRIBUTES, list)],
    )
}

/// Includes attributes that make no sense in a request: those are ignored, not refused.
fn is_known(kind: u16) -> bool {
    matches!(
        kind,
        stun::attr::MAPPED_ADDRESS
            | stun::attr::MESSAGE_INTEGRITY
            | stun::attr::XOR_MAPPED_ADDRESS
            | attr::USERNAME
            | attr::ERROR_CODE
            | attr::UNKNOWN_ATTRIBUTES
            | attr::CHANNEL_NUMBER
            | attr::LIFETIME
            | attr::XOR_PEER_ADDRESS
            | attr::DATA
            | attr::REALM
            | attr::NONCE
            | attr::XOR_RELAYED_ADDRESS
            | attr::REQUESTED_ADDRESS_FAMILY
            | attr::REQUESTED_TRANSPORT
    )
}

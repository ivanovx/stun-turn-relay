//! Values of the TURN-specific attributes.

use super::channel_data::is_valid_channel;
use super::{TRANSPORT_UDP, attr, method};
use crate::error::CodecError;
use crate::protocol::stun::{Attribute, Class, StunMessage, TransactionId, encode_xor_address};
use bytes::Bytes;
use std::net::SocketAddr;

pub fn encode_lifetime(secs: u32) -> Bytes {
    Bytes::copy_from_slice(&secs.to_be_bytes())
}

pub fn decode_lifetime(value: &[u8]) -> Result<u32, CodecError> {
    let bytes = value.try_into().map_err(|_| CodecError::BadAttribute)?;
    Ok(u32::from_be_bytes(bytes))
}

/// CHANNEL-NUMBER: 16-bit channel + 16 reserved bits.
pub fn encode_channel_number(channel: u16) -> Bytes {
    let [hi, lo] = channel.to_be_bytes();
    Bytes::copy_from_slice(&[hi, lo, 0, 0])
}

pub fn decode_channel_number(value: &[u8]) -> Result<u16, CodecError> {
    let &[hi, lo, _, _] = value else {
        return Err(CodecError::BadAttribute);
    };
    let channel = u16::from_be_bytes([hi, lo]);
    if !is_valid_channel(channel) {
        return Err(CodecError::BadAttribute);
    }
    Ok(channel)
}

/// REQUESTED-TRANSPORT = UDP, the only transport this relay offers.
pub fn requested_transport_udp() -> Attribute {
    Attribute::new(attr::REQUESTED_TRANSPORT, vec![TRANSPORT_UDP, 0, 0, 0])
}

/// Peer -> client traffic when no channel is bound to the peer.
pub fn data_indication(peer: SocketAddr, transaction_id: TransactionId, data: &[u8]) -> Bytes {
    StunMessage {
        class: Class::Indication,
        method: method::DATA,
        transaction_id,
        attributes: vec![
            Attribute::new(
                attr::XOR_PEER_ADDRESS,
                encode_xor_address(peer, &transaction_id),
            ),
            Attribute::new(attr::DATA, Bytes::copy_from_slice(data)),
        ],
    }
    .encode(false)
}

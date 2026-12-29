//! STUN messages (RFC 5389 / 8489): the message model; parsing, encoding and attribute
//! formats live in the submodules.

mod address;
mod encode;
mod fingerprint;
mod integrity;
mod message_type;
mod parse;
#[cfg(test)]
mod tests;

pub use address::{decode_xor_address, encode_xor_address};
pub use integrity::verify_integrity;
pub use message_type::Class;
pub use parse::looks_like_stun;

use bytes::Bytes;
use std::net::SocketAddr;

pub const MAGIC_COOKIE: u32 = 0x2112_A442;
pub const HEADER_LEN: usize = 20;

pub type TransactionId = [u8; 12];

pub mod method {
    pub const BINDING: u16 = 0x001;
}

pub mod attr {
    pub const MAPPED_ADDRESS: u16 = 0x0001;
    pub const MESSAGE_INTEGRITY: u16 = 0x0008;
    pub const XOR_MAPPED_ADDRESS: u16 = 0x0020;
    pub const FINGERPRINT: u16 = 0x8028;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub kind: u16,
    pub value: Bytes,
}

impl Attribute {
    pub fn new(kind: u16, value: impl Into<Bytes>) -> Self {
        Attribute {
            kind,
            value: value.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StunMessage {
    pub class: Class,
    pub method: u16,
    pub transaction_id: TransactionId,
    pub attributes: Vec<Attribute>,
}

impl StunMessage {
    pub fn binding_success(transaction_id: TransactionId, mapped: SocketAddr) -> Self {
        StunMessage {
            class: Class::SuccessResponse,
            method: method::BINDING,
            transaction_id,
            attributes: vec![Attribute::new(
                attr::XOR_MAPPED_ADDRESS,
                encode_xor_address(mapped, &transaction_id),
            )],
        }
    }

    /// First attribute of the given kind.
    pub fn attribute(&self, kind: u16) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.kind == kind)
    }
}

/// Attribute values are padded to a multiple of four bytes.
fn padded(len: usize) -> usize {
    len.next_multiple_of(4)
}

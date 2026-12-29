//! TURN (RFC 5766 / 8656) on top of STUN: methods, attributes, errors and ChannelData framing.

mod address_family;
mod attributes;
mod channel_data;
mod errors;
#[cfg(test)]
mod tests;
mod unknown;

pub use address_family::AddressFamily;
pub use attributes::{
    data_indication, decode_channel_number, decode_lifetime, encode_channel_number,
    encode_lifetime, requested_transport_udp,
};
pub use channel_data::{encode_channel_data, is_channel_data, parse_channel_data};
#[cfg(test)]
pub use errors::decode_error_code;
pub use errors::{error_response, error_response_with};
pub use unknown::{unknown_attributes, unknown_attributes_response};

/// IANA protocol number for UDP (REQUESTED-TRANSPORT).
pub const TRANSPORT_UDP: u8 = 17;

pub mod method {
    pub const ALLOCATE: u16 = 0x003;
    pub const REFRESH: u16 = 0x004;
    pub const SEND: u16 = 0x006;
    pub const DATA: u16 = 0x007;
    pub const CREATE_PERMISSION: u16 = 0x008;
    pub const CHANNEL_BIND: u16 = 0x009;
}

pub mod attr {
    pub const USERNAME: u16 = 0x0006;
    pub const ERROR_CODE: u16 = 0x0009;
    pub const UNKNOWN_ATTRIBUTES: u16 = 0x000A;
    pub const CHANNEL_NUMBER: u16 = 0x000C;
    pub const LIFETIME: u16 = 0x000D;
    pub const XOR_PEER_ADDRESS: u16 = 0x0012;
    pub const DATA: u16 = 0x0013;
    pub const REALM: u16 = 0x0014;
    pub const NONCE: u16 = 0x0015;
    pub const XOR_RELAYED_ADDRESS: u16 = 0x0016;
    pub const REQUESTED_ADDRESS_FAMILY: u16 = 0x0017;
    pub const REQUESTED_TRANSPORT: u16 = 0x0019;
}

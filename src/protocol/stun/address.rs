//! XOR-MAPPED-ADDRESS / XOR-RELAYED-ADDRESS / XOR-PEER-ADDRESS values (RFC 5389 §15.2).

use super::{MAGIC_COOKIE, TransactionId};
use crate::error::CodecError;
use bytes::{BufMut, Bytes, BytesMut};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const FAMILY_IPV4: u8 = 0x01;
const FAMILY_IPV6: u8 = 0x02;
const PORT_XOR: u16 = (MAGIC_COOKIE >> 16) as u16;

pub fn encode_xor_address(addr: SocketAddr, transaction_id: &TransactionId) -> Bytes {
    let mut b = BytesMut::with_capacity(20);
    b.put_u8(0);
    match addr.ip() {
        IpAddr::V4(ip) => {
            b.put_u8(FAMILY_IPV4);
            b.put_u16(addr.port() ^ PORT_XOR);
            b.put_u32(u32::from(ip) ^ MAGIC_COOKIE);
        }
        IpAddr::V6(ip) => {
            b.put_u8(FAMILY_IPV6);
            b.put_u16(addr.port() ^ PORT_XOR);
            b.put_u128(u128::from(ip) ^ ipv6_mask(transaction_id));
        }
    }
    b.freeze()
}

pub fn decode_xor_address(
    value: &[u8],
    transaction_id: &TransactionId,
) -> Result<SocketAddr, CodecError> {
    let [_, family, port_hi, port_lo, ip @ ..] = value else {
        return Err(CodecError::BadAddress);
    };
    let port = u16::from_be_bytes([*port_hi, *port_lo]) ^ PORT_XOR;
    let ip = match *family {
        FAMILY_IPV4 => {
            let raw = u32::from_be_bytes(fixed(ip)?);
            IpAddr::V4(Ipv4Addr::from(raw ^ MAGIC_COOKIE))
        }
        FAMILY_IPV6 => {
            let raw = u128::from_be_bytes(fixed(ip)?);
            IpAddr::V6(Ipv6Addr::from(raw ^ ipv6_mask(transaction_id)))
        }
        _ => return Err(CodecError::BadAddress),
    };
    Ok(SocketAddr::new(ip, port))
}

fn fixed<const N: usize>(bytes: &[u8]) -> Result<[u8; N], CodecError> {
    bytes.try_into().map_err(|_| CodecError::BadAddress)
}

/// IPv6 addresses are XORed with the magic cookie followed by the transaction id.
fn ipv6_mask(transaction_id: &TransactionId) -> u128 {
    let mut mask = [0u8; 16];
    mask[..4].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    mask[4..].copy_from_slice(transaction_id);
    u128::from_be_bytes(mask)
}

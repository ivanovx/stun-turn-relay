//! Datagram -> `StunMessage`.

use super::fingerprint::fingerprint;
use super::message_type::decode_type;
use super::{Attribute, HEADER_LEN, MAGIC_COOKIE, StunMessage, TransactionId, attr, padded};
use crate::error::CodecError;
use bytes::Bytes;
use std::ops::Range;

/// Cheap pre-check: first two bits zero + magic cookie.
pub fn looks_like_stun(buf: &[u8]) -> bool {
    buf.len() >= HEADER_LEN && buf[0] & 0xC0 == 0 && buf[4..8] == MAGIC_COOKIE.to_be_bytes()
}

impl StunMessage {
    /// Parses a full datagram (one datagram == exactly one STUN message).
    /// Zero-copy: attribute values are slices of `data`.
    pub fn parse(data: &Bytes) -> Result<Self, CodecError> {
        check_header(data)?;
        let (class, method) = decode_type(read_u16(data, 0));
        let mut transaction_id = TransactionId::default();
        transaction_id.copy_from_slice(&data[8..HEADER_LEN]);

        Ok(StunMessage {
            class,
            method,
            transaction_id,
            attributes: parse_attributes(data)?,
        })
    }
}

fn check_header(data: &[u8]) -> Result<(), CodecError> {
    if data.len() < HEADER_LEN {
        return Err(CodecError::TooShort);
    }
    if data[0] & 0xC0 != 0 {
        return Err(CodecError::BadHeader);
    }
    if data[4..8] != MAGIC_COOKIE.to_be_bytes() {
        return Err(CodecError::BadMagicCookie);
    }
    let len = usize::from(read_u16(data, 2));
    if !len.is_multiple_of(4) || HEADER_LEN + len != data.len() {
        return Err(CodecError::BadLength);
    }
    Ok(())
}

fn parse_attributes(data: &Bytes) -> Result<Vec<Attribute>, CodecError> {
    let mut attributes = Vec::new();
    let mut signed_part_ended = false;
    let mut offset = HEADER_LEN;

    while offset < data.len() {
        let raw = RawAttribute::read(data, offset)?;
        if raw.kind == attr::FINGERPRINT {
            check_fingerprint(data, offset, &raw)?;
        }
        // Nothing after MESSAGE-INTEGRITY is signed: only FINGERPRINT may follow, the
        // rest must be ignored (RFC 8489 §14.5).
        if !signed_part_ended || raw.kind == attr::FINGERPRINT {
            attributes.push(Attribute::new(raw.kind, data.slice(raw.value)));
        }
        signed_part_ended |= raw.kind == attr::MESSAGE_INTEGRITY;
        offset = raw.end;
    }
    Ok(attributes)
}

/// FINGERPRINT must be the last attribute and match the CRC of everything before it.
fn check_fingerprint(data: &[u8], offset: usize, raw: &RawAttribute) -> Result<(), CodecError> {
    let expected = fingerprint(&data[..offset]).to_be_bytes();
    if raw.end != data.len() || data[raw.value.clone()] != expected {
        return Err(CodecError::BadFingerprint);
    }
    Ok(())
}

/// Position of one attribute inside a datagram.
pub(super) struct RawAttribute {
    pub kind: u16,
    pub value: Range<usize>,
    /// Offset of the next attribute (after padding).
    pub end: usize,
}

impl RawAttribute {
    pub fn read(data: &[u8], offset: usize) -> Result<Self, CodecError> {
        if data.len() < offset + 4 {
            return Err(CodecError::BadAttribute);
        }
        let len = usize::from(read_u16(data, offset + 2));
        let start = offset + 4;
        let end = start + padded(len);
        if end > data.len() {
            return Err(CodecError::BadAttribute);
        }
        Ok(RawAttribute {
            kind: read_u16(data, offset),
            value: start..start + len,
            end,
        })
    }
}

fn read_u16(data: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([data[offset], data[offset + 1]])
}

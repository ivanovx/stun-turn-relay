//! `StunMessage` -> datagram.

use super::fingerprint::fingerprint;
use super::integrity::{INTEGRITY_ATTR_LEN, message_integrity};
use super::message_type::encode_type;
use super::{HEADER_LEN, MAGIC_COOKIE, StunMessage, attr, padded};
use bytes::{BufMut, Bytes, BytesMut};

const FINGERPRINT_ATTR_LEN: usize = 8;

impl StunMessage {
    /// Serializes the message; optionally appends FINGERPRINT as last attribute.
    pub fn encode(&self, with_fingerprint: bool) -> Bytes {
        self.encode_inner(None, with_fingerprint)
    }

    /// Like `encode`, but appends MESSAGE-INTEGRITY before the optional FINGERPRINT.
    pub fn encode_with_integrity(&self, key: &[u8], with_fingerprint: bool) -> Bytes {
        self.encode_inner(Some(key), with_fingerprint)
    }

    fn encode_inner(&self, key: Option<&[u8]>, with_fingerprint: bool) -> Bytes {
        let attributes_len: usize = self
            .attributes
            .iter()
            .map(|a| 4 + padded(a.value.len()))
            .sum();
        let mut buf = BytesMut::with_capacity(
            HEADER_LEN + attributes_len + INTEGRITY_ATTR_LEN + FINGERPRINT_ATTR_LEN,
        );
        buf.put_u16(encode_type(self.class, self.method));
        buf.put_u16(attributes_len as u16);
        buf.put_u32(MAGIC_COOKIE);
        buf.put_slice(&self.transaction_id);
        for a in &self.attributes {
            put_attribute(&mut buf, a.kind, &a.value);
        }

        // Both trailers are computed with a header length that already covers them.
        if let Some(key) = key {
            grow_length(&mut buf, INTEGRITY_ATTR_LEN);
            let mac = message_integrity(key, &buf);
            put_attribute(&mut buf, attr::MESSAGE_INTEGRITY, &mac);
        }
        if with_fingerprint {
            grow_length(&mut buf, FINGERPRINT_ATTR_LEN);
            let crc = fingerprint(&buf).to_be_bytes();
            put_attribute(&mut buf, attr::FINGERPRINT, &crc);
        }
        buf.freeze()
    }
}

fn put_attribute(buf: &mut BytesMut, kind: u16, value: &[u8]) {
    buf.put_u16(kind);
    buf.put_u16(value.len() as u16);
    buf.put_slice(value);
    buf.put_bytes(0, padded(value.len()) - value.len());
}

fn grow_length(buf: &mut BytesMut, extra: usize) {
    let len = u16::from_be_bytes([buf[2], buf[3]]) + extra as u16;
    buf[2..4].copy_from_slice(&len.to_be_bytes());
}

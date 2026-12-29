//! MESSAGE-INTEGRITY: HMAC-SHA1 over the message (RFC 5389 §15.4).

use super::parse::RawAttribute;
use super::{HEADER_LEN, attr};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

const MAC_LEN: usize = 20;
pub(super) const INTEGRITY_ATTR_LEN: usize = 4 + MAC_LEN;

pub(super) fn message_integrity(key: &[u8], data: &[u8]) -> [u8; MAC_LEN] {
    hmac_over(key, data).finalize().into_bytes().into()
}

/// Constant-time MESSAGE-INTEGRITY check of a raw, already parsed message.
pub fn verify_integrity(key: &[u8], raw: &[u8]) -> bool {
    signed_part(raw).is_some_and(|(data, mac)| hmac_over(key, &data).verify_slice(mac).is_ok())
}

/// `(bytes the MAC covers, the MAC)`. The covered bytes are everything before the attribute,
/// with the header length rewritten to end right after it, so a trailing FINGERPRINT does
/// not affect verification.
fn signed_part(raw: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut offset = HEADER_LEN;
    loop {
        let attribute = RawAttribute::read(raw, offset).ok()?;
        if attribute.kind == attr::MESSAGE_INTEGRITY {
            let mut data = raw[..offset].to_vec();
            let len = (offset - HEADER_LEN + INTEGRITY_ATTR_LEN) as u16;
            data[2..4].copy_from_slice(&len.to_be_bytes());
            return Some((data, &raw[attribute.value]));
        }
        offset = attribute.end;
    }
}

fn hmac_over(key: &[u8], data: &[u8]) -> Hmac<Sha1> {
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac
}

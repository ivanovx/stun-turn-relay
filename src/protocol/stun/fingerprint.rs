//! FINGERPRINT: CRC-32 of the message, XORed with a constant (RFC 8489 §14.7).

const FINGERPRINT_XOR: u32 = 0x5354_554E;

pub(super) fn fingerprint(data: &[u8]) -> u32 {
    crc32(data) ^ FINGERPRINT_XOR
}

/// CRC-32 (IEEE 802.3), bitwise; only runs once per STUN message.
pub(super) fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let carry = crc & 1 != 0;
            crc >>= 1;
            if carry {
                crc ^= 0xEDB8_8320;
            }
        }
    }
    !crc
}

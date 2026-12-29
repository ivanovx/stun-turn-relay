//! ChannelData framing: 2-byte channel number + 2-byte length + payload (RFC 5766 §11.4).

use crate::error::CodecError;
use bytes::{BufMut, Bytes, BytesMut};

const CHANNEL_MIN: u16 = 0x4000;
const CHANNEL_MAX: u16 = 0x7FFF;
const HEADER_LEN: usize = 4;

pub(super) fn is_valid_channel(channel: u16) -> bool {
    (CHANNEL_MIN..=CHANNEL_MAX).contains(&channel)
}

/// ChannelData frames start with `01` in the two top bits (first byte 0x40..=0x7F).
pub fn is_channel_data(buf: &[u8]) -> bool {
    buf.len() >= HEADER_LEN && (0x40..=0x7F).contains(&buf[0])
}

/// Zero-copy parse: the payload is a slice of `data`. Over UDP, trailing padding
/// after the declared length is allowed and ignored.
pub fn parse_channel_data(data: &Bytes) -> Result<(u16, Bytes), CodecError> {
    if data.len() < HEADER_LEN {
        return Err(CodecError::TooShort);
    }
    let channel = u16::from_be_bytes([data[0], data[1]]);
    if !is_valid_channel(channel) {
        return Err(CodecError::BadHeader);
    }
    let end = HEADER_LEN + usize::from(u16::from_be_bytes([data[2], data[3]]));
    if data.len() < end {
        return Err(CodecError::BadLength);
    }
    Ok((channel, data.slice(HEADER_LEN..end)))
}

pub fn encode_channel_data(channel: u16, payload: &[u8]) -> Bytes {
    let mut b = BytesMut::with_capacity(HEADER_LEN + payload.len());
    b.put_u16(channel);
    b.put_u16(payload.len() as u16);
    b.put_slice(payload);
    b.freeze()
}

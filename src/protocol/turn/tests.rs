use super::errors::encode_error_code;
use super::*;
use crate::error::{CodecError, TurnError};
use crate::protocol::stun::{Class, StunMessage};
use bytes::Bytes;

#[test]
fn lifetime_roundtrip() {
    assert_eq!(decode_lifetime(&encode_lifetime(300)).unwrap(), 300);
    assert!(decode_lifetime(&[0, 1]).is_err());
}

#[test]
fn error_code_encoding() {
    let v = encode_error_code(437, "Allocation Mismatch");
    assert_eq!(&v[..4], &[0, 0, 4, 37]);
    assert_eq!(decode_error_code(&v), Some(437));
}

#[test]
fn error_response_is_parseable() {
    let bytes = error_response(method::ALLOCATE, [7; 12], TurnError::QuotaExceeded);
    let msg = StunMessage::parse(&bytes).unwrap();
    assert_eq!(msg.class, Class::ErrorResponse);
    assert_eq!(msg.method, method::ALLOCATE);
    let code = msg.attribute(attr::ERROR_CODE).unwrap();
    assert_eq!(decode_error_code(&code.value), Some(486));
}

#[test]
fn channel_number_validation() {
    assert_eq!(
        decode_channel_number(&encode_channel_number(0x4000)).unwrap(),
        0x4000
    );
    assert_eq!(
        decode_channel_number(&encode_channel_number(0x7FFF)).unwrap(),
        0x7FFF
    );
    assert!(decode_channel_number(&encode_channel_number(0x3FFF)).is_err());
    assert!(decode_channel_number(&encode_channel_number(0x8000)).is_err());
    assert!(decode_channel_number(&[0x40, 0x00]).is_err());
}

#[test]
fn channel_data_roundtrip_and_padding() {
    let framed = encode_channel_data(0x4001, b"media");
    assert!(is_channel_data(&framed));
    let (ch, payload) = parse_channel_data(&framed).unwrap();
    assert_eq!(ch, 0x4001);
    assert_eq!(&payload[..], b"media");

    // Trailing padding is ignored.
    let mut padded = framed.to_vec();
    padded.extend_from_slice(&[0, 0, 0]);
    let (_, payload) = parse_channel_data(&Bytes::from(padded)).unwrap();
    assert_eq!(&payload[..], b"media");
}

#[test]
fn channel_data_rejects_malformed() {
    assert!(!is_channel_data(&[0x00, 0x01, 0x00, 0x00])); // STUN
    assert!(parse_channel_data(&Bytes::from_static(&[0x40, 0x00])).is_err());
    // Declared length larger than the datagram.
    assert_eq!(
        parse_channel_data(&Bytes::from_static(&[0x40, 0x00, 0x00, 0x10, 1, 2])),
        Err(CodecError::BadLength)
    );
    // Channel below the valid range.
    assert!(parse_channel_data(&Bytes::from_static(&[0x7F, 0xFF, 0x00, 0x00])).is_ok());
    assert!(!is_channel_data(&[0x80, 0x00, 0x00, 0x00]));
}
